package telemetry

import (
	"context"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"sync"
	"testing"
	"time"
)

func TestEmitterDisabledWhenEmpty(t *testing.T) {
	e := NewEmitter("", "95018159ac01")
	if e.Enabled() {
		t.Fatalf("expected emitter to be disabled when endpoint is empty")
	}
	e.Emit(SpanRecord{Name: SpanVetTransition})
	e.Close(context.Background())
	if e.Sent() != 0 || e.Dropped() != 0 || e.Failed() != 0 {
		t.Fatalf("unexpected counters for disabled emitter: sent=%d dropped=%d failed=%d", e.Sent(), e.Dropped(), e.Failed())
	}
}

func TestNormalizeTracesEndpoint(t *testing.T) {
	cases := []struct {
		in   string
		want string
	}{
		{"", ""},
		{"   ", ""},
		{"127.0.0.1:4318", "http://127.0.0.1:4318/v1/traces"},
		{"http://127.0.0.1:4318", "http://127.0.0.1:4318/v1/traces"},
		{"http://127.0.0.1:4318/", "http://127.0.0.1:4318/v1/traces"},
		{"http://127.0.0.1:4318/v1/traces", "http://127.0.0.1:4318/v1/traces"},
		{"https://collector.example:4318", "https://collector.example:4318/v1/traces"},
	}
	for _, tc := range cases {
		if got := normalizeTracesEndpoint(tc.in); got != tc.want {
			t.Errorf("normalizeTracesEndpoint(%q) = %q, want %q", tc.in, got, tc.want)
		}
	}
}

func TestEmitterEmitsGemaraAttributesAndRedactsSecrets(t *testing.T) {
	var (
		mu       sync.Mutex
		received []otlpExportTraceServiceRequest
		gotPath  string
		gotCT    string
	)
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		body, err := io.ReadAll(r.Body)
		if err != nil {
			http.Error(w, err.Error(), http.StatusBadRequest)
			return
		}
		var req otlpExportTraceServiceRequest
		if err := json.Unmarshal(body, &req); err != nil {
			http.Error(w, err.Error(), http.StatusBadRequest)
			return
		}
		mu.Lock()
		gotPath = r.URL.Path
		gotCT = r.Header.Get("Content-Type")
		received = append(received, req)
		mu.Unlock()
		w.WriteHeader(http.StatusOK)
	}))
	defer srv.Close()

	e := NewEmitter(srv.URL, "95018159ac01")
	now := time.Now().UTC()
	e.Emit(SpanRecord{
		Name:                    SpanVetTransition,
		StartTime:               now,
		EndTime:                 now.Add(2 * time.Millisecond),
		PolicyID:                "kernel-osps-baseline-policy",
		ControlID:               "OSPS-AC-03",
		AssessmentRequirementID: "OSPS-AC-03.01",
		EvaluationResult:        "passed",
		EnforcementAction:       "allow",
		ExtraAttrs: map[string]string{
			"cue.bridge.fsm": "relay_dispatch",
			"gen_ai.prompt":  "MUST_NOT_LEAK",
			"api_key":        "MUST_NOT_LEAK",
		},
	})

	ctx, cancel := context.WithTimeout(context.Background(), 2*time.Second)
	defer cancel()
	e.Close(ctx)

	if e.Sent() != 1 || e.Failed() != 0 {
		t.Fatalf("unexpected emitter counts: sent=%d failed=%d", e.Sent(), e.Failed())
	}

	mu.Lock()
	defer mu.Unlock()
	if gotPath != "/v1/traces" {
		t.Fatalf("path = %q, want /v1/traces", gotPath)
	}
	if gotCT != "application/json" {
		t.Fatalf("Content-Type = %q, want application/json", gotCT)
	}
	if len(received) != 1 {
		t.Fatalf("received %d requests, want 1", len(received))
	}
	span := received[0].ResourceSpans[0].ScopeSpans[0].Spans[0]
	if span.Name != SpanVetTransition {
		t.Fatalf("span name = %q, want %q", span.Name, SpanVetTransition)
	}
	attrs := map[string]string{}
	for _, kv := range span.Attributes {
		attrs[kv.Key] = kv.Value.StringValue
	}
	wantAttrs := map[string]string{
		AttrGemaraPolicyID:                "kernel-osps-baseline-policy",
		AttrGemaraControlID:               "OSPS-AC-03",
		AttrGemaraAssessmentRequirementID: "OSPS-AC-03.01",
		AttrGemaraEvaluationResult:        "passed",
		AttrGemaraEnforcementAction:       "allow",
		AttrTelemetrySource:               TelemetrySource,
		"cue.bridge.fsm":                  "relay_dispatch",
	}
	for k, want := range wantAttrs {
		if got := attrs[k]; got != want {
			t.Errorf("attr[%q] = %q, want %q", k, got, want)
		}
	}
	if _, leaked := attrs["gen_ai.prompt"]; leaked {
		t.Errorf("gen_ai.prompt leaked onto OTLP span")
	}
	if _, leaked := attrs["api_key"]; leaked {
		t.Errorf("api_key leaked onto OTLP span")
	}
}

func TestEmitterNeverBlocksWhenCollectorStalls(t *testing.T) {
	unblock := make(chan struct{})
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		select {
		case <-unblock:
		case <-r.Context().Done():
		}
		w.WriteHeader(http.StatusOK)
	}))
	defer func() {
		close(unblock)
		srv.Close()
	}()

	e := NewEmitter(srv.URL, "95018159ac01")
	e.client.Timeout = 100 * time.Millisecond

	start := time.Now()
	for i := 0; i < defaultQueueCapacity*3; i++ {
		e.Emit(SpanRecord{
			Name:              SpanVetTransition,
			PolicyID:          "kernel-osps-baseline-policy",
			ControlID:         "OSPS-AC-03",
			EvaluationResult:  "passed",
			EnforcementAction: "allow",
		})
	}
	elapsed := time.Since(start)
	if elapsed > 100*time.Millisecond {
		t.Fatalf("Emit blocked for %v; expected strictly non-blocking", elapsed)
	}
	if e.Dropped() == 0 {
		t.Fatalf("expected excess spans to be dropped non-blockingly when queue saturated")
	}

	ctx, cancel := context.WithTimeout(context.Background(), 50*time.Millisecond)
	defer cancel()
	e.Close(ctx)
}
