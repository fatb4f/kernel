package gemaralog

import (
	"encoding/json"
	"testing"
	"time"

	gemara "github.com/gemaraproj/go-gemara"
)

func TestBuildEvaluationLogSerialization(t *testing.T) {
	now := time.Date(2026, 12, 30, 0, 0, 0, 0, time.UTC)

	tests := []struct {
		name         string
		eligible     bool
		controlID    string
		violations   []string
		wantResult   string
		wantGemara   gemara.Result
		wantReqID    string
	}{
		{
			name:       "passed default control",
			eligible:   true,
			wantResult: "passed",
			wantGemara: gemara.Passed,
			wantReqID:  "OSPS-QA-06.01",
		},
		{
			name:       "failed custom control",
			eligible:   false,
			controlID:  "OSPS-QA-06",
			violations: []string{"observedSamples: invalid value 50 (out of bound >=100)"},
			wantResult: "failed",
			wantGemara: gemara.Failed,
			wantReqID:  "OSPS-QA-06.01",
		},
	}

	for _, tc := range tests {
		t.Run(tc.name, func(t *testing.T) {
			env := BuildEvaluationLog(EvaluationInput{
				PolicyID:       DefaultPolicyID,
				ControlID:      tc.controlID,
				RuleID:         "host.context.compaction_drift",
				Eligible:       tc.eligible,
				ContractDigest: "abc123",
				EdgeRev:        "95018159ac01",
				Violations:     tc.violations,
				Timestamp:      now,
			})

			if env.PolicyID != DefaultPolicyID {
				t.Fatalf("PolicyID = %q, want %q", env.PolicyID, DefaultPolicyID)
			}
			if env.Result != tc.wantResult {
				t.Fatalf("Result = %q, want %q", env.Result, tc.wantResult)
			}
			if env.AssessmentRequirementID != tc.wantReqID {
				t.Fatalf("AssessmentRequirementID = %q, want %q", env.AssessmentRequirementID, tc.wantReqID)
			}
			if env.Gemara == nil {
				t.Fatal("Gemara EvaluationLog is nil")
			}
			if env.Gemara.Metadata.Type != gemara.EvaluationLogArtifact {
				t.Fatalf("Metadata.Type = %v, want EvaluationLogArtifact", env.Gemara.Metadata.Type)
			}
			if env.Gemara.Result != tc.wantGemara {
				t.Fatalf("Gemara.Result = %v, want %v", env.Gemara.Result, tc.wantGemara)
			}

			raw, err := json.Marshal(env.Gemara)
			if err != nil {
				t.Fatalf("marshal Gemara EvaluationLog: %v", err)
			}
			decoded, err := gemara.Decode[gemara.EvaluationLog](raw)
			if err != nil {
				t.Fatalf("gemara.Decode[EvaluationLog] failed: %v", err)
			}
			if decoded.Result != tc.wantGemara {
				t.Fatalf("decoded Result = %v, want %v", decoded.Result, tc.wantGemara)
			}
			if len(decoded.Evaluations) != 1 || len(decoded.Evaluations[0].AssessmentLogs) != 1 {
				t.Fatalf("unexpected decoded evaluations structure: %+v", decoded.Evaluations)
			}
		})
	}
}

func TestBuildEnforcementLogSerialization(t *testing.T) {
	start := time.Date(2026, 12, 30, 0, 0, 0, 0, time.UTC)
	end := start.Add(5 * time.Millisecond)

	tests := []struct {
		name            string
		verdict         string
		violations      []string
		wantAction      string
		wantResult      string
		wantDisposition gemara.Disposition
		wantFinding     gemara.Result
	}{
		{
			name:            "allow maps to DispositionClear and Passed",
			verdict:         "allow",
			wantAction:      "allow",
			wantResult:      "passed",
			wantDisposition: gemara.DispositionClear,
			wantFinding:     gemara.Passed,
		},
		{
			name:            "deny maps to DispositionEnforced and Failed",
			verdict:         "deny",
			violations:      []string{"hop_count: invalid value 3 (out of bound <3)"},
			wantAction:      "deny",
			wantResult:      "failed",
			wantDisposition: gemara.DispositionEnforced,
			wantFinding:     gemara.Failed,
		},
	}

	for _, tc := range tests {
		t.Run(tc.name, func(t *testing.T) {
			env := BuildEnforcementLog(EnforcementInput{
				PolicyID:       DefaultPolicyID,
				ControlID:      DefaultVetControlID,
				FSM:            "relay_dispatch",
				CurrentState:   "idle",
				ProposedAction: "rotate",
				Verdict:        tc.verdict,
				ContractDigest: "abc123",
				EdgeRev:        "95018159ac01",
				Violations:     tc.violations,
				StartTime:      start,
				EndTime:        end,
			})

			if env.Action != tc.wantAction || env.Result != tc.wantResult {
				t.Fatalf("Action=%q Result=%q, want %q/%q", env.Action, env.Result, tc.wantAction, tc.wantResult)
			}
			if env.Gemara == nil {
				t.Fatal("Gemara EnforcementLog is nil")
			}
			if env.Gemara.Metadata.Type != gemara.EnforcementLogArtifact {
				t.Fatalf("Metadata.Type = %v, want EnforcementLogArtifact", env.Gemara.Metadata.Type)
			}
			if env.Gemara.Disposition != tc.wantDisposition {
				t.Fatalf("Disposition = %v, want %v", env.Gemara.Disposition, tc.wantDisposition)
			}

			raw, err := json.Marshal(env.Gemara)
			if err != nil {
				t.Fatalf("marshal Gemara EnforcementLog: %v", err)
			}
			decoded, err := gemara.Decode[gemara.EnforcementLog](raw)
			if err != nil {
				t.Fatalf("gemara.Decode[EnforcementLog] failed: %v", err)
			}
			if decoded.Disposition != tc.wantDisposition {
				t.Fatalf("decoded Disposition = %v, want %v", decoded.Disposition, tc.wantDisposition)
			}
			if len(decoded.Actions) != 1 || len(decoded.Actions[0].Justification.Assessments) != 1 {
				t.Fatalf("unexpected decoded actions: %+v", decoded.Actions)
			}
			if got := decoded.Actions[0].Justification.Assessments[0].Result; got != tc.wantFinding {
				t.Fatalf("decoded finding result = %v, want %v", got, tc.wantFinding)
			}
		})
	}
}
