package evaluator

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"sync"
	"testing"
	"time"

	cueyaml "cuelang.org/go/encoding/yaml"
	gemara "github.com/gemaraproj/go-gemara"

	"github.com/fatb4f/kernel/agy-cue-bridge/internal/gemaralog"
	"github.com/fatb4f/kernel/agy-cue-bridge/internal/telemetry"
)

func repoContractsDir(t *testing.T) string {
	t.Helper()
	dir, err := filepath.Abs(filepath.Join("..", "..", ".."))
	if err != nil {
		t.Fatalf("resolve repo root: %v", err)
	}
	return dir
}

func newTestEvaluator(t *testing.T, opts ...func(*Config)) *Evaluator {
	t.Helper()
	cfg := Config{
		ContractsDir: repoContractsDir(t),
		TimeoutMs:    DefaultTimeoutMs,
	}
	for _, fn := range opts {
		fn(&cfg)
	}
	eval, err := New(cfg)
	if err != nil {
		t.Fatalf("evaluator.New failed: %v", err)
	}
	return eval
}

func TestHealthAndDigestPinning(t *testing.T) {
	eval := newTestEvaluator(t)
	h := eval.Health(context.Background())

	if h.CUEChannel != "edge" {
		t.Fatalf("cue_channel = %q, want edge", h.CUEChannel)
	}
	if !regexp.MustCompile(`^[a-f0-9]{7,40}$`).MatchString(h.EdgeRev) {
		t.Fatalf("edge_rev = %q does not match ^[a-f0-9]{7,40}$", h.EdgeRev)
	}
	if h.GemaraPolicyID != gemaralog.DefaultPolicyID {
		t.Fatalf("gemara_policy_id = %q, want %q", h.GemaraPolicyID, gemaralog.DefaultPolicyID)
	}

	manifestBytes, err := os.ReadFile(filepath.Join(repoContractsDir(t), "CONTRACTS.sha256"))
	if err != nil {
		t.Fatalf("read CONTRACTS.sha256: %v", err)
	}
	wantSum := sha256.Sum256(manifestBytes)
	wantDigest := hex.EncodeToString(wantSum[:])
	if h.ContractDigest != wantDigest {
		t.Fatalf("contract_digest = %q, want %q", h.ContractDigest, wantDigest)
	}
}

func TestClampTimeoutMs(t *testing.T) {
	cases := []struct {
		in   int
		want int
	}{
		{0, 150},
		{-5, 150},
		{1, 10},
		{10, 10},
		{75, 75},
		{150, 150},
		{300, 150},
	}
	for _, tc := range cases {
		if got := ClampTimeoutMs(tc.in); got != tc.want {
			t.Errorf("ClampTimeoutMs(%d) = %d, want %d", tc.in, got, tc.want)
		}
	}
}

func TestVetTransitionTable(t *testing.T) {
	eval := newTestEvaluator(t)

	tests := []struct {
		name            string
		params          VetTransitionParams
		wantVerdict     string
		wantAction      string
		wantResult      string
		wantDisposition gemara.Disposition
		wantViolationRe string
	}{
		// --- relay_dispatch (#RelayDispatchGate) ---
		{
			name: "relay_dispatch auto pass",
			params: VetTransitionParams{
				FSM:            FSMRelayDispatch,
				CurrentState:   "idle",
				ProposedAction: "rotate_client",
				TelemetrySnapshot: json.RawMessage(`{
					"schema_version": "relay.v1",
					"old_pid": 424242,
					"handoff_uri": "brain://agy/c_example0001/handoff_20261229-1850.md",
					"git_head": "58336c1fd30f7e4d571bea002f496be4c2b04c7d",
					"hop_count": 0,
					"max_hops": 3,
					"reason": "compaction_preempt",
					"requires_human_confirm": false,
					"created_at": "2026-12-29T18:50:00-05:00"
				}`),
			},
			wantVerdict:     "allow",
			wantAction:      "allow",
			wantResult:      "passed",
			wantDisposition: gemara.DispositionClear,
		},
		{
			name: "relay_dispatch approved mutating pass",
			params: VetTransitionParams{
				FSM:            FSMRelayDispatch,
				CurrentState:   "awaiting_confirm",
				ProposedAction: "rotate_mutating",
				TelemetrySnapshot: json.RawMessage(`{
					"schema_version": "relay.v1",
					"old_pid": 424242,
					"handoff_uri": "brain://kernel/c_example0001/handoff_20261229-1900.json",
					"git_head": "58336c1fd30f7e4d571bea002f496be4c2b04c7d",
					"hop_count": 1,
					"max_hops": 3,
					"reason": "phase_boundary",
					"target_mode": "mutating",
					"requires_human_confirm": true,
					"created_at": "2026-12-29T18:55:00-05:00",
					"approved_by": "operator",
					"approved_at": "2026-12-29T18:56:00-05:00"
				}`),
			},
			wantVerdict:     "allow",
			wantAction:      "allow",
			wantResult:      "passed",
			wantDisposition: gemara.DispositionClear,
		},
		{
			name: "relay_dispatch hop exhausted deny",
			params: VetTransitionParams{
				FSM:            FSMRelayDispatch,
				CurrentState:   "idle",
				ProposedAction: "rotate_client",
				TelemetrySnapshot: json.RawMessage(`{
					"schema_version": "relay.v1",
					"old_pid": 424242,
					"handoff_uri": "brain://agy/c_example0001/handoff_20261229-1850.md",
					"git_head": "58336c1fd30f7e4d571bea002f496be4c2b04c7d",
					"hop_count": 3,
					"max_hops": 3,
					"reason": "turn_limit",
					"requires_human_confirm": false,
					"created_at": "2026-12-29T18:50:00-05:00"
				}`),
			},
			wantVerdict:     "deny",
			wantAction:      "deny",
			wantResult:      "failed",
			wantDisposition: gemara.DispositionEnforced,
			wantViolationRe: `hop_count`,
		},
		{
			name: "relay_dispatch unapproved mutating deny",
			params: VetTransitionParams{
				FSM:            FSMRelayDispatch,
				CurrentState:   "awaiting_confirm",
				ProposedAction: "rotate_mutating",
				TelemetrySnapshot: json.RawMessage(`{
					"schema_version": "relay.v1",
					"old_pid": 424242,
					"handoff_uri": "brain://gemini/c_example0001/handoff_20261229-1630.md",
					"git_head": "58336c1fd30f7e4d571bea002f496be4c2b04c7d",
					"hop_count": 0,
					"max_hops": 3,
					"reason": "phase_boundary",
					"target_mode": "mutating",
					"requires_human_confirm": true,
					"created_at": "2026-12-29T18:50:00-05:00"
				}`),
			},
			wantVerdict:     "deny",
			wantAction:      "deny",
			wantResult:      "failed",
			wantDisposition: gemara.DispositionEnforced,
			wantViolationRe: `approved_`,
		},
		{
			name: "relay_dispatch mutating unconfirmed deny",
			params: VetTransitionParams{
				FSM:            FSMRelayDispatch,
				CurrentState:   "idle",
				ProposedAction: "rotate_mutating",
				TelemetrySnapshot: json.RawMessage(`{
					"schema_version": "relay.v1",
					"old_pid": 424242,
					"handoff_uri": "brain://gemini/c_example0001/handoff_20261229-1630.md",
					"git_head": "58336c1fd30f7e4d571bea002f496be4c2b04c7d",
					"hop_count": 0,
					"max_hops": 3,
					"reason": "manual_rotate",
					"target_mode": "mutating",
					"requires_human_confirm": false,
					"created_at": "2026-12-29T18:50:00-05:00"
				}`),
			},
			wantVerdict:     "deny",
			wantAction:      "deny",
			wantResult:      "failed",
			wantDisposition: gemara.DispositionEnforced,
			wantViolationRe: `requires_human_confirm`,
		},

		// --- worker_watchdog ---
		{
			name: "worker_watchdog valid pass",
			params: VetTransitionParams{
				FSM:            FSMWorkerWatchdog,
				CurrentState:   "active",
				ProposedAction: "continue_turn",
				TelemetrySnapshot: json.RawMessage(`{
					"turns": 12,
					"respawns": 1,
					"eval_timeout_ms": 120,
					"capture_raw_prompts": false,
					"worker_id": "worker-1"
				}`),
			},
			wantVerdict:     "allow",
			wantAction:      "allow",
			wantResult:      "passed",
			wantDisposition: gemara.DispositionClear,
		},
		{
			name: "worker_watchdog boundary pass",
			params: VetTransitionParams{
				FSM:            FSMWorkerWatchdog,
				CurrentState:   "active",
				ProposedAction: "continue_turn",
				TelemetrySnapshot: json.RawMessage(`{
					"turns": 25,
					"respawns": 2,
					"eval_timeout_ms": 150,
					"capture_raw_prompts": false
				}`),
			},
			wantVerdict:     "allow",
			wantAction:      "allow",
			wantResult:      "passed",
			wantDisposition: gemara.DispositionClear,
		},
		{
			name: "worker_watchdog turns breach deny",
			params: VetTransitionParams{
				FSM:            FSMWorkerWatchdog,
				CurrentState:   "active",
				ProposedAction: "continue_turn",
				TelemetrySnapshot: json.RawMessage(`{
					"turns": 26,
					"respawns": 0,
					"eval_timeout_ms": 100,
					"capture_raw_prompts": false
				}`),
			},
			wantVerdict:     "deny",
			wantAction:      "deny",
			wantResult:      "failed",
			wantDisposition: gemara.DispositionEnforced,
			wantViolationRe: `turns`,
		},
		{
			name: "worker_watchdog respawns breach deny",
			params: VetTransitionParams{
				FSM:            FSMWorkerWatchdog,
				CurrentState:   "restarting",
				ProposedAction: "respawn_worker",
				TelemetrySnapshot: json.RawMessage(`{
					"turns": 5,
					"respawns": 3,
					"eval_timeout_ms": 100,
					"capture_raw_prompts": false
				}`),
			},
			wantVerdict:     "deny",
			wantAction:      "deny",
			wantResult:      "failed",
			wantDisposition: gemara.DispositionEnforced,
			wantViolationRe: `respawns`,
		},
		{
			name: "worker_watchdog eval_timeout_ms breach deny",
			params: VetTransitionParams{
				FSM:            FSMWorkerWatchdog,
				CurrentState:   "active",
				ProposedAction: "continue_turn",
				TelemetrySnapshot: json.RawMessage(`{
					"turns": 5,
					"respawns": 0,
					"eval_timeout_ms": 200,
					"capture_raw_prompts": false
				}`),
			},
			wantVerdict:     "deny",
			wantAction:      "deny",
			wantResult:      "failed",
			wantDisposition: gemara.DispositionEnforced,
			wantViolationRe: `eval_timeout_ms`,
		},
		{
			name: "worker_watchdog capture_raw_prompts true deny",
			params: VetTransitionParams{
				FSM:            FSMWorkerWatchdog,
				CurrentState:   "active",
				ProposedAction: "continue_turn",
				TelemetrySnapshot: json.RawMessage(`{
					"turns": 5,
					"respawns": 0,
					"eval_timeout_ms": 50,
					"capture_raw_prompts": true
				}`),
			},
			wantVerdict:     "deny",
			wantAction:      "deny",
			wantResult:      "failed",
			wantDisposition: gemara.DispositionEnforced,
			wantViolationRe: `capture_raw_prompts`,
		},
		{
			name: "worker_watchdog empty snapshot fail closed",
			params: VetTransitionParams{
				FSM:               FSMWorkerWatchdog,
				CurrentState:      "active",
				ProposedAction:    "continue_turn",
				TelemetrySnapshot: json.RawMessage(`{}`),
			},
			wantVerdict:     "deny",
			wantAction:      "deny",
			wantResult:      "failed",
			wantDisposition: gemara.DispositionEnforced,
			wantViolationRe: `turns`,
		},

		// --- pre_tool_guard ---
		{
			name: "pre_tool_guard safe readonly command pass",
			params: VetTransitionParams{
				FSM:               FSMPreToolGuard,
				CurrentState:      "running",
				ProposedAction:    "run_command",
				TelemetrySnapshot: json.RawMessage(`{"command": "git status --short", "kind": "observe_readonly"}`),
			},
			wantVerdict:     "allow",
			wantAction:      "allow",
			wantResult:      "passed",
			wantDisposition: gemara.DispositionClear,
		},
		{
			name: "pre_tool_guard destructive rm -rf deny",
			params: VetTransitionParams{
				FSM:               FSMPreToolGuard,
				CurrentState:      "running",
				ProposedAction:    "run_command",
				TelemetrySnapshot: json.RawMessage(`{"command": "rm -rf /tmp/scratch"}`),
			},
			wantVerdict:     "deny",
			wantAction:      "deny",
			wantResult:      "failed",
			wantDisposition: gemara.DispositionEnforced,
			wantViolationRe: `rm -rf`,
		},
		{
			name: "pre_tool_guard git force push deny",
			params: VetTransitionParams{
				FSM:               FSMPreToolGuard,
				CurrentState:      "running",
				ProposedAction:    "git push origin main --force",
				TelemetrySnapshot: json.RawMessage(`{}`),
			},
			wantVerdict:     "deny",
			wantAction:      "deny",
			wantResult:      "failed",
			wantDisposition: gemara.DispositionEnforced,
			wantViolationRe: `force push`,
		},
		{
			name: "pre_tool_guard raw secret key deny",
			params: VetTransitionParams{
				FSM:               FSMPreToolGuard,
				CurrentState:      "running",
				ProposedAction:    "emit_span",
				TelemetrySnapshot: json.RawMessage(`{"attrs": {"gen_ai.prompt": "secret user text"}}`),
			},
			wantVerdict:     "deny",
			wantAction:      "deny",
			wantResult:      "failed",
			wantDisposition: gemara.DispositionEnforced,
			wantViolationRe: `gen_ai\.prompt`,
		},
		{
			name: "pre_tool_guard unapproved control_gated deny",
			params: VetTransitionParams{
				FSM:               FSMPreToolGuard,
				CurrentState:      "running",
				ProposedAction:    "host.actuator.spawn_project_pair",
				TelemetrySnapshot: json.RawMessage(`{"kind": "control_gated", "target": "app2unit", "confirm": false}`),
			},
			wantVerdict:     "deny",
			wantAction:      "deny",
			wantResult:      "failed",
			wantDisposition: gemara.DispositionEnforced,
			wantViolationRe: `control_gated`,
		},
		{
			name: "pre_tool_guard approved control_gated pass",
			params: VetTransitionParams{
				FSM:               FSMPreToolGuard,
				CurrentState:      "running",
				ProposedAction:    "host.actuator.spawn_project_pair",
				TelemetrySnapshot: json.RawMessage(`{"kind": "control_gated", "target": "app2unit", "confirm": true, "approved_by": "operator"}`),
			},
			wantVerdict:     "allow",
			wantAction:      "allow",
			wantResult:      "passed",
			wantDisposition: gemara.DispositionClear,
		},

		// --- unknown FSM ---
		{
			name: "unknown fsm fails closed",
			params: VetTransitionParams{
				FSM:               "unknown_fsm",
				CurrentState:      "idle",
				ProposedAction:    "anything",
				TelemetrySnapshot: json.RawMessage(`{}`),
			},
			wantVerdict:     "deny",
			wantAction:      "deny",
			wantResult:      "failed",
			wantDisposition: gemara.DispositionEnforced,
			wantViolationRe: `unknown fsm`,
		},
	}

	for _, tc := range tests {
		t.Run(tc.name, func(t *testing.T) {
			start := time.Now()
			res := eval.VetTransition(context.Background(), tc.params)
			elapsed := time.Since(start)

			if elapsed >= 150*time.Millisecond {
				t.Errorf("VetTransition latency %v exceeded 150ms ceiling", elapsed)
			}
			if res.Verdict != tc.wantVerdict {
				t.Fatalf("Verdict = %q, want %q (violations=%v)", res.Verdict, tc.wantVerdict, res.Violations)
			}
			if res.ContractDigest != eval.ContractDigest() {
				t.Fatalf("ContractDigest = %q, want %q", res.ContractDigest, eval.ContractDigest())
			}

			// Verify JSON invariant: allow verdict MUST serialize violations as [] (never null).
			raw, err := json.Marshal(res)
			if err != nil {
				t.Fatalf("marshal VetTransitionResult: %v", err)
			}
			if tc.wantVerdict == "allow" {
				if res.Violations == nil || len(res.Violations) != 0 {
					t.Fatalf("allow verdict must have non-nil empty violations slice, got %#v", res.Violations)
				}
				if !strings.Contains(string(raw), `"violations":[]`) {
					t.Fatalf("expected JSON to contain \"violations\":[], got %s", string(raw))
				}
			} else {
				if len(res.Violations) == 0 {
					t.Fatalf("deny verdict must have >=1 violation")
				}
				if tc.wantViolationRe != "" {
					joined := strings.Join(res.Violations, " | ")
					if !regexp.MustCompile(tc.wantViolationRe).MatchString(joined) {
						t.Errorf("violations %q did not match /%s/", joined, tc.wantViolationRe)
					}
				}
			}

			if res.EnforcementLog == nil || res.EnforcementLog.Gemara == nil {
				t.Fatal("EnforcementLog or embedded Gemara EnforcementLog is nil")
			}
			if res.EnforcementLog.Action != tc.wantAction || res.EnforcementLog.Result != tc.wantResult {
				t.Errorf("EnforcementLog action=%q result=%q, want %q/%q",
					res.EnforcementLog.Action, res.EnforcementLog.Result, tc.wantAction, tc.wantResult)
			}
			if res.EnforcementLog.Gemara.Disposition != tc.wantDisposition {
				t.Errorf("Gemara EnforcementLog disposition=%v, want %v",
					res.EnforcementLog.Gemara.Disposition, tc.wantDisposition)
			}
		})
	}
}

func TestEvalPromotionTable(t *testing.T) {
	eval := newTestEvaluator(t)

	tests := []struct {
		name            string
		params          EvalPromotionParams
		wantEligible    bool
		wantResult      string
		wantGemara      gemara.Result
		wantViolationRe string
	}{
		{
			name: "promotion gate pass",
			params: EvalPromotionParams{
				RuleID:            "host.context.compaction_drift",
				MinSoakSamples:    100,
				SoakSamples:       150,
				FPCount:           0,
				HypothesesRun:     2,
				HypothesesMatched: 2,
				LeakedSynthetic:   0,
			},
			wantEligible: true,
			wantResult:   "passed",
			wantGemara:   gemara.Passed,
		},
		{
			name: "low soak fails closed",
			params: EvalPromotionParams{
				RuleID:            "host.context.compaction_drift",
				MinSoakSamples:    100,
				SoakSamples:       50,
				FPCount:           0,
				HypothesesRun:     2,
				HypothesesMatched: 2,
				LeakedSynthetic:   0,
			},
			wantEligible:    false,
			wantResult:      "failed",
			wantGemara:      gemara.Failed,
			wantViolationRe: `observedSamples`,
		},
		{
			name: "min soak below 100 fails closed",
			params: EvalPromotionParams{
				RuleID:            "host.context.compaction_drift",
				MinSoakSamples:    50,
				SoakSamples:       150,
				FPCount:           0,
				HypothesesRun:     2,
				HypothesesMatched: 2,
				LeakedSynthetic:   0,
			},
			wantEligible:    false,
			wantResult:      "failed",
			wantGemara:      gemara.Failed,
			wantViolationRe: `minSoakSamples`,
		},
		{
			name: "fp nonzero fails closed",
			params: EvalPromotionParams{
				RuleID:            "host.context.compaction_drift",
				MinSoakSamples:    100,
				SoakSamples:       150,
				FPCount:           1,
				HypothesesRun:     2,
				HypothesesMatched: 2,
				LeakedSynthetic:   0,
			},
			wantEligible:    false,
			wantResult:      "failed",
			wantGemara:      gemara.Failed,
			wantViolationRe: `realTrafficFalsePos`,
		},
		{
			name: "synthetic leak fails closed",
			params: EvalPromotionParams{
				RuleID:            "host.context.compaction_drift",
				MinSoakSamples:    100,
				SoakSamples:       150,
				FPCount:           0,
				HypothesesRun:     2,
				HypothesesMatched: 2,
				LeakedSynthetic:   1,
			},
			wantEligible:    false,
			wantResult:      "failed",
			wantGemara:      gemara.Failed,
			wantViolationRe: `syntheticLeakedToProd`,
		},
		{
			name: "hypotheses mismatch fails closed",
			params: EvalPromotionParams{
				RuleID:            "host.context.compaction_drift",
				MinSoakSamples:    100,
				SoakSamples:       150,
				FPCount:           0,
				HypothesesRun:     3,
				HypothesesMatched: 2,
				LeakedSynthetic:   0,
			},
			wantEligible:    false,
			wantResult:      "failed",
			wantGemara:      gemara.Failed,
			wantViolationRe: `hypothesesMatched`,
		},
		{
			name: "zero hypotheses fails closed",
			params: EvalPromotionParams{
				RuleID:            "host.context.compaction_drift",
				MinSoakSamples:    100,
				SoakSamples:       150,
				FPCount:           0,
				HypothesesRun:     0,
				HypothesesMatched: 0,
				LeakedSynthetic:   0,
			},
			wantEligible:    false,
			wantResult:      "failed",
			wantGemara:      gemara.Failed,
			wantViolationRe: `hypothesesRun`,
		},
	}

	for _, tc := range tests {
		t.Run(tc.name, func(t *testing.T) {
			start := time.Now()
			res := eval.EvalPromotion(context.Background(), tc.params)
			elapsed := time.Since(start)

			if elapsed >= 150*time.Millisecond {
				t.Errorf("EvalPromotion latency %v exceeded 150ms ceiling", elapsed)
			}
			if res.Eligible != tc.wantEligible {
				t.Fatalf("Eligible = %v, want %v (violations=%v)", res.Eligible, tc.wantEligible, res.Violations)
			}
			if tc.wantEligible {
				raw, err := json.Marshal(res)
				if err != nil {
					t.Fatalf("marshal EvalPromotionResult: %v", err)
				}
				if !strings.Contains(string(raw), `"violations":[]`) {
					t.Fatalf("expected \"violations\":[] when eligible=true, got %s", string(raw))
				}
			} else {
				if len(res.Violations) == 0 {
					t.Fatalf("expected violations when eligible=false")
				}
				joined := strings.Join(res.Violations, " | ")
				if !regexp.MustCompile(tc.wantViolationRe).MatchString(joined) {
					t.Errorf("violations %q did not match /%s/", joined, tc.wantViolationRe)
				}
			}

			if res.EvaluationLog == nil || res.EvaluationLog.Gemara == nil {
				t.Fatal("EvaluationLog or embedded Gemara EvaluationLog is nil")
			}
			if res.EvaluationLog.Result != tc.wantResult {
				t.Errorf("EvaluationLog.Result = %q, want %q", res.EvaluationLog.Result, tc.wantResult)
			}
			if res.EvaluationLog.ControlID != gemaralog.DefaultEvalControlID {
				t.Errorf("ControlID = %q, want %q", res.EvaluationLog.ControlID, gemaralog.DefaultEvalControlID)
			}
			if res.EvaluationLog.AssessmentRequirementID != "OSPS-QA-06.01" {
				t.Errorf("AssessmentRequirementID = %q, want OSPS-QA-06.01", res.EvaluationLog.AssessmentRequirementID)
			}
			if res.EvaluationLog.Gemara.Result != tc.wantGemara {
				t.Errorf("Gemara.Result = %v, want %v", res.EvaluationLog.Gemara.Result, tc.wantGemara)
			}
		})
	}
}

func TestExportConfigTable(t *testing.T) {
	eval := newTestEvaluator(t)

	targets := []string{TargetPlant, TargetHostProjection, TargetGeminiProjection, TargetRelayContract}
	formats := []string{FormatJSON, FormatYAML}

	for _, target := range targets {
		for _, format := range formats {
			t.Run(target+"/"+format, func(t *testing.T) {
				res, err := eval.ExportConfig(context.Background(), ExportConfigParams{
					Target: target,
					Format: format,
				})
				if err != nil {
					t.Fatalf("ExportConfig(%s, %s) failed: %v", target, format, err)
				}
				if strings.TrimSpace(res.Content) == "" {
					t.Fatalf("empty exported content for %s/%s", target, format)
				}
				sum := sha256.Sum256([]byte(res.Content))
				if want := hex.EncodeToString(sum[:]); res.SHA256 != want {
					t.Fatalf("sha256 = %q, want %q", res.SHA256, want)
				}
				switch format {
				case FormatJSON:
					if !json.Valid([]byte(res.Content)) {
						t.Fatalf("exported JSON for %s is invalid", target)
					}
				case FormatYAML:
					if _, err := cueyaml.Extract(target+".yaml", []byte(res.Content)); err != nil {
						t.Fatalf("exported YAML for %s is invalid: %v", target, err)
					}
				}
			})
		}
	}

	t.Run("invalid target", func(t *testing.T) {
		_, err := eval.ExportConfig(context.Background(), ExportConfigParams{Target: "nonexistent", Format: FormatJSON})
		var inv *InvalidParamsError
		if !errors.As(err, &inv) {
			t.Fatalf("expected InvalidParamsError, got %v", err)
		}
	})

	t.Run("invalid format", func(t *testing.T) {
		_, err := eval.ExportConfig(context.Background(), ExportConfigParams{Target: TargetPlant, Format: "toml"})
		var inv *InvalidParamsError
		if !errors.As(err, &inv) {
			t.Fatalf("expected InvalidParamsError, got %v", err)
		}
	})
}

func TestFailClosedTimeoutOver150ms(t *testing.T) {
	eval := newTestEvaluator(t, func(cfg *Config) {
		cfg.TimeoutMs = 150
	})

	// Simulate an evaluation stall exceeding the hard 150ms ceiling.
	release := make(chan struct{})
	defer close(release)
	eval.beforeEvalHook = func(_ context.Context) {
		select {
		case <-time.After(220 * time.Millisecond):
		case <-release:
		}
	}

	start := time.Now()
	vetRes := eval.VetTransition(context.Background(), VetTransitionParams{
		FSM:            FSMWorkerWatchdog,
		CurrentState:   "active",
		ProposedAction: "continue_turn",
		TelemetrySnapshot: json.RawMessage(`{
			"turns": 1,
			"respawns": 0,
			"eval_timeout_ms": 50,
			"capture_raw_prompts": false
		}`),
	})
	vetElapsed := time.Since(start)

	if vetRes.Verdict != "deny" {
		t.Fatalf("expected fail-closed deny on >150ms timeout, got %q", vetRes.Verdict)
	}
	if len(vetRes.Violations) == 0 || !strings.Contains(vetRes.Violations[0], "deadline exceeded") {
		t.Fatalf("expected deadline exceeded violation, got %v", vetRes.Violations)
	}
	if vetElapsed > 210*time.Millisecond {
		t.Fatalf("VetTransition waited %v; expected return promptly near 150ms timeout", vetElapsed)
	}

	promoRes := eval.EvalPromotion(context.Background(), EvalPromotionParams{
		RuleID:            "host.context.compaction_drift",
		MinSoakSamples:    100,
		SoakSamples:       150,
		FPCount:           0,
		HypothesesRun:     2,
		HypothesesMatched: 2,
		LeakedSynthetic:   0,
	})
	if promoRes.Eligible {
		t.Fatalf("expected fail-closed eligible=false on >150ms timeout")
	}
	if len(promoRes.Violations) == 0 || !strings.Contains(promoRes.Violations[0], "deadline exceeded") {
		t.Fatalf("expected deadline exceeded violation, got %v", promoRes.Violations)
	}
}

func TestConcurrentEvaluationLatencyAndOTLP(t *testing.T) {
	var (
		mu        sync.Mutex
		spanNames []string
	)
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		var body struct {
			ResourceSpans []struct {
				ScopeSpans []struct {
					Spans []struct {
						Name string `json:"name"`
					} `json:"spans"`
				} `json:"scopeSpans"`
			} `json:"resourceSpans"`
		}
		if err := json.NewDecoder(r.Body).Decode(&body); err == nil {
			mu.Lock()
			for _, rs := range body.ResourceSpans {
				for _, ss := range rs.ScopeSpans {
					for _, sp := range ss.Spans {
						spanNames = append(spanNames, sp.Name)
					}
				}
			}
			mu.Unlock()
		}
		w.WriteHeader(http.StatusOK)
	}))
	defer srv.Close()

	emitter := telemetry.NewEmitter(srv.URL, DefaultEdgeRev)
	eval := newTestEvaluator(t, func(cfg *Config) {
		cfg.OTLPEmitter = emitter
	})

	const workers = 8
	var wg sync.WaitGroup
	for i := 0; i < workers; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			start := time.Now()
			v := eval.VetTransition(context.Background(), VetTransitionParams{
				FSM:            FSMWorkerWatchdog,
				CurrentState:   "active",
				ProposedAction: "continue_turn",
				TelemetrySnapshot: json.RawMessage(`{
					"turns": 5,
					"respawns": 0,
					"eval_timeout_ms": 100,
					"capture_raw_prompts": false
				}`),
			})
			if v.Verdict != "allow" {
				t.Errorf("concurrent VetTransition verdict=%q violations=%v", v.Verdict, v.Violations)
			}
			p := eval.EvalPromotion(context.Background(), EvalPromotionParams{
				RuleID:            "host.context.compaction_drift",
				MinSoakSamples:    100,
				SoakSamples:       120,
				FPCount:           0,
				HypothesesRun:     1,
				HypothesesMatched: 1,
				LeakedSynthetic:   0,
			})
			if !p.Eligible {
				t.Errorf("concurrent EvalPromotion eligible=false violations=%v", p.Violations)
			}
			if elapsed := time.Since(start); elapsed >= 150*time.Millisecond {
				t.Errorf("concurrent pair latency %v exceeded 150ms", elapsed)
			}
		}()
	}
	wg.Wait()

	flushCtx, cancel := context.WithTimeout(context.Background(), 2*time.Second)
	defer cancel()
	emitter.Close(flushCtx)

	mu.Lock()
	defer mu.Unlock()
	if len(spanNames) != workers*2 {
		t.Fatalf("expected %d OTLP spans, got %d", workers*2, len(spanNames))
	}
}
