package rpc

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"net"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/fatb4f/kernel/agy-cue-bridge/internal/evaluator"
)

func newTestServer(t *testing.T) (*Server, *bytes.Buffer) {
	t.Helper()
	contractsDir, err := filepath.Abs(filepath.Join("..", "..", ".."))
	if err != nil {
		t.Fatalf("resolve contracts dir: %v", err)
	}
	eval, err := evaluator.New(evaluator.Config{
		ContractsDir: contractsDir,
		TimeoutMs:    evaluator.DefaultTimeoutMs,
	})
	if err != nil {
		t.Fatalf("evaluator.New failed: %v", err)
	}
	var errBuf bytes.Buffer
	return NewServer(eval, &errBuf), &errBuf
}

func TestStdioNDJSONProtocol(t *testing.T) {
	srv, errBuf := newTestServer(t)

	input := strings.Join([]string{
		`{"jsonrpc":"2.0","id":1,"method":"cue.v1.Health","params":{}}`,
		`{"jsonrpc":"2.0","id":"vet-ok","method":"cue.v1.VetTransition","params":{"fsm":"worker_watchdog","current_state":"active","proposed_action":"step","telemetry_snapshot":{"turns":10,"respawns":0,"eval_timeout_ms":100,"capture_raw_prompts":false}}}`,
		`{"jsonrpc":"2.0","id":"vet-deny","method":"cue.v1.VetTransition","params":{"fsm":"relay_dispatch","current_state":"idle","proposed_action":"rotate","telemetry_snapshot":{"schema_version":"relay.v1","old_pid":100,"handoff_uri":"brain://agy/c_1/h.md","git_head":"58336c1fd30f7e4d571bea002f496be4c2b04c7d","hop_count":3,"max_hops":3,"reason":"turn_limit","requires_human_confirm":false,"created_at":"2026-12-29T18:50:00Z"}}}`,
		`{"jsonrpc":"2.0","id":3,"method":"cue.v1.EvalPromotion","params":{"rule_id":"host.context.compaction_drift","min_soak_samples":100,"soak_samples":150,"fp_count":0,"hypotheses_run":2,"hypotheses_matched":2,"leaked_synthetic":0}}`,
		`{"jsonrpc":"2.0","id":4,"method":"cue.v1.ExportConfig","params":{"target":"host_projection","format":"json"}}`,
	}, "\n") + "\n"

	var out bytes.Buffer
	start := time.Now()
	if err := srv.ServeStream(context.Background(), strings.NewReader(input), &out); err != nil {
		t.Fatalf("ServeStream failed: %v", err)
	}
	if elapsed := time.Since(start); elapsed >= 150*time.Millisecond {
		t.Errorf("batch of 5 RPC calls took %v, expected <150ms", elapsed)
	}

	if errBuf.Len() != 0 {
		t.Errorf("unexpected stderr diagnostics on valid requests: %q", errBuf.String())
	}

	lines := strings.Split(strings.TrimSpace(out.String()), "\n")
	if len(lines) != 5 {
		t.Fatalf("got %d NDJSON responses, want 5:\n%s", len(lines), out.String())
	}

	// 1. Health
	var healthResp struct {
		JSONRPC string                 `json:"jsonrpc"`
		ID      int                    `json:"id"`
		Result  evaluator.HealthResult `json:"result"`
		Error   *RPCError              `json:"error"`
	}
	if err := json.Unmarshal([]byte(lines[0]), &healthResp); err != nil {
		t.Fatalf("decode health response: %v", err)
	}
	if healthResp.Error != nil || healthResp.ID != 1 || healthResp.Result.CUEChannel != "edge" {
		t.Fatalf("unexpected health response: %+v", healthResp)
	}

	// 2. VetTransition allow
	var vetOK struct {
		ID     string                        `json:"id"`
		Result evaluator.VetTransitionResult `json:"result"`
	}
	if err := json.Unmarshal([]byte(lines[1]), &vetOK); err != nil {
		t.Fatalf("decode vet-ok response: %v", err)
	}
	if vetOK.ID != "vet-ok" || vetOK.Result.Verdict != "allow" || !strings.Contains(lines[1], `"violations":[]`) {
		t.Fatalf("unexpected vet-ok response: %s", lines[1])
	}

	// 3. VetTransition deny
	var vetDeny struct {
		ID     string                        `json:"id"`
		Result evaluator.VetTransitionResult `json:"result"`
	}
	if err := json.Unmarshal([]byte(lines[2]), &vetDeny); err != nil {
		t.Fatalf("decode vet-deny response: %v", err)
	}
	if vetDeny.ID != "vet-deny" || vetDeny.Result.Verdict != "deny" || len(vetDeny.Result.Violations) == 0 {
		t.Fatalf("unexpected vet-deny response: %s", lines[2])
	}

	// 4. EvalPromotion pass
	var evalResp struct {
		ID     int                           `json:"id"`
		Result evaluator.EvalPromotionResult `json:"result"`
	}
	if err := json.Unmarshal([]byte(lines[3]), &evalResp); err != nil {
		t.Fatalf("decode eval response: %v", err)
	}
	if !evalResp.Result.Eligible || evalResp.Result.EvaluationLog == nil || evalResp.Result.EvaluationLog.Result != "passed" {
		t.Fatalf("unexpected eval response: %+v", evalResp)
	}

	// 5. ExportConfig
	var expResp struct {
		ID     int                          `json:"id"`
		Result evaluator.ExportConfigResult `json:"result"`
	}
	if err := json.Unmarshal([]byte(lines[4]), &expResp); err != nil {
		t.Fatalf("decode export response: %v", err)
	}
	if expResp.Result.Content == "" || len(expResp.Result.SHA256) != 64 {
		t.Fatalf("unexpected export response: %+v", expResp)
	}
}

func TestMalformedJSONAndUnknownMethodNeverCorruptStdout(t *testing.T) {
	srv, errBuf := newTestServer(t)

	input := strings.Join([]string{
		`{not valid json`,
		`{"jsonrpc":"2.0","id":2,"method":"cue.v1.DoesNotExist","params":{}}`,
		`{"jsonrpc":"1.0","id":3,"method":"cue.v1.Health","params":{}}`,
		`{"jsonrpc":"2.0","id":4,"method":"cue.v1.ExportConfig","params":{"target":"bogus","format":"json"}}`,
		`{"jsonrpc":"2.0","id":5,"method":"cue.v1.Health","params":{}}`,
	}, "\n") + "\n"

	var out bytes.Buffer
	if err := srv.ServeStream(context.Background(), strings.NewReader(input), &out); err != nil {
		t.Fatalf("ServeStream failed: %v", err)
	}

	lines := strings.Split(strings.TrimSpace(out.String()), "\n")
	if len(lines) != 5 {
		t.Fatalf("got %d lines on stdout, want 5:\n%s", len(lines), out.String())
	}

	wantCodes := []int{CodeParseError, CodeMethodNotFound, CodeInvalidRequest, CodeInvalidParams}
	for i, wantCode := range wantCodes {
		var resp Response
		if err := json.Unmarshal([]byte(lines[i]), &resp); err != nil {
			t.Fatalf("stdout line %d is not valid JSON: %v (line=%q)", i, err, lines[i])
		}
		if resp.Error == nil || resp.Error.Code != wantCode {
			t.Fatalf("line %d error=%+v, want code %d", i, resp.Error, wantCode)
		}
	}

	// Verify stream recovered cleanly for subsequent valid request.
	var okResp Response
	if err := json.Unmarshal([]byte(lines[4]), &okResp); err != nil {
		t.Fatalf("stdout line 4 invalid JSON: %v", err)
	}
	if okResp.Error != nil || okResp.Result == nil {
		t.Fatalf("expected line 4 Health call to succeed after errors, got %+v", okResp)
	}

	stderrText := errBuf.String()
	if !strings.Contains(stderrText, "parse error") || !strings.Contains(stderrText, "method not found") {
		t.Fatalf("expected parse error and method not found diagnostics on stderr, got: %q", stderrText)
	}
}

func TestUDSTransport0600AndStaleSocketCleanup(t *testing.T) {
	srv, _ := newTestServer(t)

	// Use short temp dir path to stay well below Linux 108-byte sun_path limit.
	sockDir := t.TempDir()
	sockPath := filepath.Join(sockDir, "bridge.sock")

	// Create a stale Unix socket file to confirm ListenUDS cleans it up cleanly.
	staleLn, err := net.Listen("unix", sockPath)
	if err != nil {
		t.Fatalf("create stale socket: %v", err)
	}
	// Detach file descriptor without unlinking via dup/close? Simply closing net.UnixListener unlinks by default unless SetUnlinkOnClose(false).
	staleLn.(*net.UnixListener).SetUnlinkOnClose(false)
	_ = staleLn.Close()
	if _, err := os.Lstat(sockPath); err != nil {
		t.Fatalf("expected stale socket file to exist before ListenUDS: %v", err)
	}

	// Confirm ListenUDS refuses to delete a non-socket regular file.
	regFile := filepath.Join(sockDir, "regular.txt")
	if err := os.WriteFile(regFile, []byte("do not delete"), 0o600); err != nil {
		t.Fatalf("write regular file: %v", err)
	}
	if _, err := ListenUDS(regFile); err == nil {
		t.Fatalf("expected ListenUDS to refuse non-socket regular file")
	}

	ln, err := ListenUDS(sockPath)
	if err != nil {
		t.Fatalf("ListenUDS failed on stale socket cleanup: %v", err)
	}

	info, err := os.Lstat(sockPath)
	if err != nil {
		_ = ln.Close()
		t.Fatalf("lstat uds socket: %v", err)
	}
	if info.Mode()&os.ModeSocket == 0 {
		_ = ln.Close()
		t.Fatalf("expected %s to be a Unix socket", sockPath)
	}
	if perm := info.Mode().Perm(); perm != 0o600 {
		_ = ln.Close()
		t.Fatalf("uds socket permissions = %04o, want 0600", perm)
	}

	ctx, cancel := context.WithCancel(context.Background())
	serveDone := make(chan error, 1)
	go func() {
		defer func() { _ = os.Remove(sockPath) }()
		serveDone <- srv.ServeListener(ctx, ln)
	}()

	// Exercise concurrent UDS clients under -race and check <150ms round-trip latency.
	const clients = 4
	var wg sync.WaitGroup
	for i := 0; i < clients; i++ {
		wg.Add(1)
		go func(idx int) {
			defer wg.Done()
			conn, err := net.DialTimeout("unix", sockPath, 2*time.Second)
			if err != nil {
				t.Errorf("client %d dial failed: %v", idx, err)
				return
			}
			defer func() { _ = conn.Close() }()

			reqLine := fmt.Sprintf(`{"jsonrpc":"2.0","id":%d,"method":"cue.v1.Health","params":{}}`+"\n", idx)
			start := time.Now()
			if _, err := conn.Write([]byte(reqLine)); err != nil {
				t.Errorf("client %d write failed: %v", idx, err)
				return
			}
			line, err := bufio.NewReader(conn).ReadBytes('\n')
			if err != nil {
				t.Errorf("client %d read failed: %v", idx, err)
				return
			}
			if elapsed := time.Since(start); elapsed >= 150*time.Millisecond {
				t.Errorf("client %d UDS Health RTT %v exceeded 150ms", idx, elapsed)
			}

			var resp struct {
				ID     int                    `json:"id"`
				Result evaluator.HealthResult `json:"result"`
				Error  *RPCError              `json:"error"`
			}
			if err := json.Unmarshal(line, &resp); err != nil {
				t.Errorf("client %d decode response failed: %v", idx, err)
				return
			}
			if resp.Error != nil || resp.ID != idx || resp.Result.CUEChannel != "edge" {
				t.Errorf("client %d unexpected response: %+v", idx, resp)
			}
		}(i)
	}
	wg.Wait()

	cancel()
	select {
	case err := <-serveDone:
		if err != nil {
			t.Fatalf("ServeListener returned error on shutdown: %v", err)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("ServeListener did not stop promptly after context cancel")
	}
}
