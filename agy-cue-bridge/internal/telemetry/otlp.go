package telemetry

import (
	"bytes"
	"context"
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"io"
	"net/http"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"time"
)

const (
	// SemConv attribute keys aligned with semconv/model/gemara_kernel.yaml.
	AttrGemaraPolicyID                = "gemara.policy.id"
	AttrGemaraControlID               = "gemara.control.id"
	AttrGemaraAssessmentRequirementID = "gemara.assessment_requirement.id"
	AttrGemaraEvaluationResult        = "gemara.evaluation.result"
	AttrGemaraEnforcementAction       = "gemara.enforcement.action"
	AttrTelemetrySource               = "telemetry.source"

	SpanVetTransition = "cue.bridge.vet_transition"
	SpanEvalPromotion = "cue.bridge.eval_promotion"

	ServiceName     = "agy-cue-bridge"
	TelemetrySource = "agy.cue.bridge"

	defaultQueueCapacity = 64
	defaultHTTPTimeout   = 1 * time.Second
)

// redactedKeySet enforces the telemetry redaction invariant at the emitter boundary.
var redactedKeySet = map[string]struct{}{
	"gen_ai.prompt":              {},
	"gen_ai.completion":          {},
	"gen_ai.tool.call.arguments": {},
	"auth.token":                 {},
	"authorization":              {},
	"password":                   {},
	"api_key":                    {},
	"pii.raw":                    {},
}

// SpanRecord captures one bridge decision span for non-blocking OTLP HTTP/JSON export.
type SpanRecord struct {
	Name                    string
	StartTime               time.Time
	EndTime                 time.Time
	PolicyID                string
	ControlID               string
	AssessmentRequirementID string
	EvaluationResult        string
	EnforcementAction       string
	ExtraAttrs              map[string]string
}

// Emitter asynchronously exports OTLP HTTP/JSON spans without ever blocking the caller.
type Emitter struct {
	endpoint       string
	serviceVersion string
	client         *http.Client
	ch             chan otlpExportTraceServiceRequest
	wg             sync.WaitGroup
	mu             sync.RWMutex
	closed         bool
	dropped        atomic.Uint64
	sent           atomic.Uint64
	failed         atomic.Uint64
}

// NewEmitter returns a non-blocking OTLP HTTP/JSON emitter.
// When endpoint is empty, emission is disabled and Emit is a no-op.
func NewEmitter(endpoint string, serviceVersion string) *Emitter {
	normalized := normalizeTracesEndpoint(endpoint)
	if normalized == "" {
		return &Emitter{}
	}
	e := &Emitter{
		endpoint:       normalized,
		serviceVersion: serviceVersion,
		client: &http.Client{
			Timeout: defaultHTTPTimeout,
		},
		ch: make(chan otlpExportTraceServiceRequest, defaultQueueCapacity),
	}
	e.wg.Add(1)
	go e.run()
	return e
}

// Enabled reports whether OTLP emission is active.
func (e *Emitter) Enabled() bool {
	return e != nil && e.endpoint != ""
}

// Endpoint returns the resolved OTLP traces URL (empty when disabled).
func (e *Emitter) Endpoint() string {
	if e == nil {
		return ""
	}
	return e.endpoint
}

// Emit enqueues a span for asynchronous OTLP HTTP/JSON export.
// It never blocks; if the queue is full or the emitter is disabled/closed, the span is dropped.
func (e *Emitter) Emit(rec SpanRecord) {
	if !e.Enabled() {
		return
	}
	payload := e.buildPayload(rec)

	e.mu.RLock()
	defer e.mu.RUnlock()
	if e.closed {
		e.dropped.Add(1)
		return
	}
	select {
	case e.ch <- payload:
	default:
		e.dropped.Add(1)
	}
}

// Close flushes queued spans until ctx expires or all queued spans complete.
func (e *Emitter) Close(ctx context.Context) {
	if !e.Enabled() {
		return
	}
	e.mu.Lock()
	if e.closed {
		e.mu.Unlock()
		return
	}
	e.closed = true
	close(e.ch)
	e.mu.Unlock()

	done := make(chan struct{})
	go func() {
		e.wg.Wait()
		close(done)
	}()
	select {
	case <-done:
	case <-ctx.Done():
	}
}

// Dropped returns the count of spans dropped due to queue saturation or shutdown.
func (e *Emitter) Dropped() uint64 {
	if e == nil {
		return 0
	}
	return e.dropped.Load()
}

// Sent returns the count of successfully delivered OTLP span batches.
func (e *Emitter) Sent() uint64 {
	if e == nil {
		return 0
	}
	return e.sent.Load()
}

// Failed returns the count of OTLP HTTP POST attempts that failed.
func (e *Emitter) Failed() uint64 {
	if e == nil {
		return 0
	}
	return e.failed.Load()
}

func (e *Emitter) run() {
	defer e.wg.Done()
	for payload := range e.ch {
		e.post(payload)
	}
}

func (e *Emitter) post(payload otlpExportTraceServiceRequest) {
	body, err := json.Marshal(payload)
	if err != nil {
		e.failed.Add(1)
		return
	}
	req, err := http.NewRequest(http.MethodPost, e.endpoint, bytes.NewReader(body))
	if err != nil {
		e.failed.Add(1)
		return
	}
	req.Header.Set("Content-Type", "application/json")

	resp, err := e.client.Do(req)
	if err != nil {
		e.failed.Add(1)
		return
	}
	_, _ = io.Copy(io.Discard, io.LimitReader(resp.Body, 4096))
	_ = resp.Body.Close()

	if resp.StatusCode >= 200 && resp.StatusCode < 300 {
		e.sent.Add(1)
		return
	}
	e.failed.Add(1)
}

func (e *Emitter) buildPayload(rec SpanRecord) otlpExportTraceServiceRequest {
	start := rec.StartTime
	if start.IsZero() {
		start = time.Now().UTC()
	}
	end := rec.EndTime
	if end.IsZero() || end.Before(start) {
		end = start
	}

	attrs := []otlpKeyValue{
		kvString(AttrGemaraPolicyID, rec.PolicyID),
		kvString(AttrGemaraControlID, rec.ControlID),
		kvString(AttrGemaraAssessmentRequirementID, rec.AssessmentRequirementID),
		kvString(AttrGemaraEvaluationResult, rec.EvaluationResult),
		kvString(AttrGemaraEnforcementAction, rec.EnforcementAction),
		kvString(AttrTelemetrySource, TelemetrySource),
	}
	for k, v := range rec.ExtraAttrs {
		if _, blocked := redactedKeySet[strings.ToLower(k)]; blocked {
			continue
		}
		attrs = append(attrs, kvString(k, v))
	}

	statusCode := 1 // STATUS_CODE_OK
	if rec.EvaluationResult == "failed" || rec.EnforcementAction == "deny" {
		statusCode = 2 // STATUS_CODE_ERROR
	}

	resourceAttrs := []otlpKeyValue{
		kvString("service.name", ServiceName),
		kvString(AttrTelemetrySource, TelemetrySource),
	}
	if e.serviceVersion != "" {
		resourceAttrs = append(resourceAttrs, kvString("service.version", e.serviceVersion))
	}

	return otlpExportTraceServiceRequest{
		ResourceSpans: []otlpResourceSpans{
			{
				Resource: otlpResource{Attributes: resourceAttrs},
				ScopeSpans: []otlpScopeSpans{
					{
						Scope: otlpInstrumentationScope{
							Name:    ServiceName,
							Version: e.serviceVersion,
						},
						Spans: []otlpSpan{
							{
								TraceID:           randomHex(16),
								SpanID:            randomHex(8),
								Name:              rec.Name,
								Kind:              1, // SPAN_KIND_INTERNAL
								StartTimeUnixNano: strconv.FormatInt(start.UnixNano(), 10),
								EndTimeUnixNano:   strconv.FormatInt(end.UnixNano(), 10),
								Attributes:        attrs,
								Status:            otlpStatus{Code: statusCode},
							},
						},
					},
				},
			},
		},
	}
}

func normalizeTracesEndpoint(raw string) string {
	ep := strings.TrimSpace(raw)
	if ep == "" {
		return ""
	}
	if !strings.HasPrefix(ep, "http://") && !strings.HasPrefix(ep, "https://") {
		ep = "http://" + ep
	}
	ep = strings.TrimRight(ep, "/")
	if !strings.HasSuffix(ep, "/v1/traces") {
		ep += "/v1/traces"
	}
	return ep
}

func randomHex(n int) string {
	b := make([]byte, n)
	_, _ = rand.Read(b)
	return hex.EncodeToString(b)
}

func kvString(key, val string) otlpKeyValue {
	return otlpKeyValue{
		Key:   key,
		Value: otlpAnyValue{StringValue: val},
	}
}

// OTLP/HTTP JSON wire types matching opentelemetry.proto.collector.trace.v1.ExportTraceServiceRequest.
type otlpExportTraceServiceRequest struct {
	ResourceSpans []otlpResourceSpans `json:"resourceSpans"`
}

type otlpResourceSpans struct {
	Resource   otlpResource     `json:"resource"`
	ScopeSpans []otlpScopeSpans `json:"scopeSpans"`
}

type otlpResource struct {
	Attributes []otlpKeyValue `json:"attributes"`
}

type otlpScopeSpans struct {
	Scope otlpInstrumentationScope `json:"scope"`
	Spans []otlpSpan               `json:"spans"`
}

type otlpInstrumentationScope struct {
	Name    string `json:"name"`
	Version string `json:"version,omitempty"`
}

type otlpSpan struct {
	TraceID           string         `json:"traceId"`
	SpanID            string         `json:"spanId"`
	Name              string         `json:"name"`
	Kind              int            `json:"kind"`
	StartTimeUnixNano string         `json:"startTimeUnixNano"`
	EndTimeUnixNano   string         `json:"endTimeUnixNano"`
	Attributes        []otlpKeyValue `json:"attributes"`
	Status            otlpStatus     `json:"status"`
}

type otlpStatus struct {
	Code int `json:"code"`
}

type otlpKeyValue struct {
	Key   string       `json:"key"`
	Value otlpAnyValue `json:"value"`
}

type otlpAnyValue struct {
	StringValue string `json:"stringValue"`
}
