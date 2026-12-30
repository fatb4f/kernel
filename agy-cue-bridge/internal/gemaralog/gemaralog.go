package gemaralog

import (
	"fmt"
	"strings"
	"time"

	gemara "github.com/gemaraproj/go-gemara"
)

const (
	DefaultPolicyID       = "kernel-osps-baseline-policy"
	DefaultVetControlID   = "OSPS-AC-03"
	DefaultEvalControlID  = "OSPS-QA-06"
	CatalogReferenceID    = "OSPS-BASELINE"
	EnforcementMethodID   = "EM-CUE-BRIDGE-01"
	AssessmentPlanEntryID = "EV-CUE-EDGE-01"
	ArtifactVersion       = "1.0.0"
)

// EvaluationLogEnvelope wraps a real go-gemara Layer 5 EvaluationLog in the
// wire format defined by docs/references/bridge-protocol.md.
type EvaluationLogEnvelope struct {
	PolicyID                string                `json:"policy_id"`
	ControlID               string                `json:"control_id"`
	AssessmentRequirementID string                `json:"assessment_requirement_id"`
	Result                  string                `json:"result"`
	Timestamp               string                `json:"timestamp"`
	Gemara                  *gemara.EvaluationLog `json:"gemara"`
}

// EnforcementLogEnvelope wraps a real go-gemara Layer 6 EnforcementLog in the
// wire format defined by docs/references/bridge-protocol.md.
type EnforcementLogEnvelope struct {
	PolicyID  string                 `json:"policy_id"`
	ControlID string                 `json:"control_id"`
	Action    string                 `json:"action"`
	Result    string                 `json:"result"`
	Timestamp string                 `json:"timestamp"`
	Gemara    *gemara.EnforcementLog `json:"gemara"`
}

// EvaluationInput carries the inputs needed to construct a Layer 5 EvaluationLog.
type EvaluationInput struct {
	PolicyID       string
	ControlID      string
	RuleID         string
	Eligible       bool
	ContractDigest string
	EdgeRev        string
	Violations     []string
	Timestamp      time.Time
}

// EnforcementInput carries the inputs needed to construct a Layer 6 EnforcementLog.
type EnforcementInput struct {
	PolicyID       string
	ControlID      string
	FSM            string
	CurrentState   string
	ProposedAction string
	Verdict        string // "allow" | "deny"
	ContractDigest string
	EdgeRev        string
	Violations     []string
	StartTime      time.Time
	EndTime        time.Time
}

// BuildEvaluationLog constructs a standardized Layer 5 go-gemara EvaluationLog
// for cue.v1.EvalPromotion (#ShadowPromotionGate).
func BuildEvaluationLog(in EvaluationInput) *EvaluationLogEnvelope {
	now := in.Timestamp.UTC()
	if now.IsZero() {
		now = time.Now().UTC()
	}
	policyID := fallbackString(in.PolicyID, DefaultPolicyID)
	controlID := fallbackString(in.ControlID, DefaultEvalControlID)
	reqID := assessmentRequirementID(controlID)
	ruleID := fallbackString(in.RuleID, "unknown-rule")

	resultStr := "failed"
	gemaraResult := gemara.Failed
	summaryMsg := "shadow promotion gate failed"
	if in.Eligible {
		resultStr = "passed"
		gemaraResult = gemara.Passed
		summaryMsg = "shadow promotion gate satisfied observerkernel.#ShadowPromotionGate"
	} else if len(in.Violations) > 0 {
		summaryMsg = strings.Join(in.Violations, "; ")
	}

	ts := now.Format(time.RFC3339)
	dt := gemara.Datetime(ts)
	logID := fmt.Sprintf("eval-%s-%d", sanitizeID(ruleID), now.UnixNano())

	ctrlEval := &gemara.ControlEvaluation{
		Name: fmt.Sprintf("Shadow Promotion Gate (%s)", ruleID),
		Control: gemara.EntryMapping{
			ReferenceId: CatalogReferenceID,
			EntryId:     controlID,
		},
	}

	step := gemara.NamedStep("cue.v1.EvalPromotion/ShadowPromotionGate", func(_ any) (gemara.Result, string, gemara.ConfidenceLevel) {
		return gemaraResult, summaryMsg, gemara.High
	})
	assessment := ctrlEval.AddAssessment(
		reqID,
		"Evaluate shadow telemetry rule against observerkernel.#ShadowPromotionGate (soak>=100, FP=0, recall=100%, leak=0)",
		[]string{"shadow-promotion"},
		[]gemara.AssessmentStep{step},
	)
	if assessment != nil {
		assessment.Requirement.ReferenceId = CatalogReferenceID
		assessment.Plan = &gemara.EntryMapping{
			ReferenceId: policyID,
			EntryId:     AssessmentPlanEntryID,
		}
		assessment.Evidence = []gemara.Evidence{
			{
				Id:          fmt.Sprintf("ev-%s", logID),
				Type:        "cue-unification",
				CollectedAt: dt,
				Description: "CUE #ShadowPromotionGate unification outcome",
				Payload: map[string]any{
					"rule_id":         ruleID,
					"contract_digest": in.ContractDigest,
					"eligible":        in.Eligible,
					"violation_count": len(in.Violations),
				},
			},
		}
		if !in.Eligible {
			assessment.Recommendation = "Keep rule in shadow mode until soak >= min_soak_samples, fp_count == 0, hypotheses_matched == hypotheses_run, and leaked_synthetic == 0."
		}
	}

	ctrlEval.Evaluate(map[string]any{"rule_id": ruleID}, []string{"shadow-promotion"})
	if assessment != nil {
		assessment.Start = dt
		assessment.End = dt
	}

	evalLog := &gemara.EvaluationLog{
		Metadata: gemara.Metadata{
			Id:                logID,
			Type:              gemara.EvaluationLogArtifact,
			GemaraVersion:     gemara.SchemaVersion,
			Version:           ArtifactVersion,
			Date:              dt,
			Description:       "Layer 5 EvaluationLog emitted by agy-cue-bridge for #ShadowPromotionGate",
			Author:            bridgeActor(in.EdgeRev),
			MappingReferences: defaultMappingReferences(policyID),
		},
		Result:      ctrlEval.Result,
		Evaluations: []*gemara.ControlEvaluation{ctrlEval},
		Target: gemara.Resource{
			Id:   ruleID,
			Name: ruleID,
			Owner: gemara.Contact{
				Name:        "observerd-weaver",
				Affiliation: strPtr("github.com/fatb4f/kernel"),
			},
			Type:        gemara.Software,
			Description: "Observer telemetry rule candidate evaluated for promotion from shadow to enforce",
		},
	}

	return &EvaluationLogEnvelope{
		PolicyID:                policyID,
		ControlID:               controlID,
		AssessmentRequirementID: reqID,
		Result:                  resultStr,
		Timestamp:               ts,
		Gemara:                  evalLog,
	}
}

// BuildEnforcementLog constructs a standardized Layer 6 go-gemara EnforcementLog
// for cue.v1.VetTransition (#CueBridgeVerdict).
func BuildEnforcementLog(in EnforcementInput) *EnforcementLogEnvelope {
	start := in.StartTime.UTC()
	if start.IsZero() {
		start = time.Now().UTC()
	}
	end := in.EndTime.UTC()
	if end.IsZero() || end.Before(start) {
		end = start
	}

	policyID := fallbackString(in.PolicyID, DefaultPolicyID)
	controlID := fallbackString(in.ControlID, DefaultVetControlID)
	reqID := assessmentRequirementID(controlID)
	fsm := fallbackString(in.FSM, "unknown")
	currentState := fallbackString(in.CurrentState, "unknown")
	proposedAction := fallbackString(in.ProposedAction, "unknown")

	action := "deny"
	resultStr := "failed"
	disposition := gemara.DispositionEnforced
	findingResult := gemara.Failed
	msg := "transition denied by fail-closed CUE gate"
	if in.Verdict == "allow" {
		action = "allow"
		resultStr = "passed"
		disposition = gemara.DispositionClear
		findingResult = gemara.Passed
		msg = fmt.Sprintf("transition allowed for fsm=%s action=%s", fsm, proposedAction)
	} else if len(in.Violations) > 0 {
		msg = strings.Join(in.Violations, "; ")
	}

	ts := end.Format(time.RFC3339)
	startDT := gemara.Datetime(start.Format(time.RFC3339))
	endDT := gemara.Datetime(ts)
	logID := fmt.Sprintf("enf-%s-%d", sanitizeID(fsm), end.UnixNano())

	enfLog := &gemara.EnforcementLog{
		Metadata: gemara.Metadata{
			Id:                logID,
			Type:              gemara.EnforcementLogArtifact,
			GemaraVersion:     gemara.SchemaVersion,
			Version:           ArtifactVersion,
			Date:              endDT,
			Description:       fmt.Sprintf("Layer 6 EnforcementLog emitted by agy-cue-bridge for FSM %s", fsm),
			Author:            bridgeActor(in.EdgeRev),
			MappingReferences: defaultMappingReferences(policyID),
		},
		Disposition: disposition,
		Actions: []*gemara.ActionResult{
			{
				Disposition: disposition,
				Method: gemara.EntryMapping{
					ReferenceId: policyID,
					EntryId:     EnforcementMethodID,
				},
				Message: &msg,
				Start:   startDT,
				End:     endDT,
				Steps: []gemara.EnforcementStep{
					gemara.EnforcementStep(fmt.Sprintf("cue.v1.VetTransition/%s", fsm)),
				},
				Justification: gemara.Justification{
					Assessments: []gemara.AssessmentFinding{
						{
							Result: findingResult,
							Requirement: gemara.EntryMapping{
								ReferenceId: CatalogReferenceID,
								EntryId:     reqID,
							},
							Plan: gemara.EntryMapping{
								ReferenceId: policyID,
								EntryId:     AssessmentPlanEntryID,
							},
							Log: gemara.EntryMapping{
								ReferenceId: policyID,
								EntryId:     logID,
							},
						},
					},
				},
			},
		},
		Target: gemara.Resource{
			Id:   fmt.Sprintf("%s:%s", fsm, proposedAction),
			Name: proposedAction,
			Owner: gemara.Contact{
				Name:        "observerd-guard",
				Affiliation: strPtr("github.com/fatb4f/kernel"),
			},
			Type:        gemara.Software,
			Description: fmt.Sprintf("FSM %s transition from state %q (contract_digest=%s)", fsm, currentState, in.ContractDigest),
		},
	}

	return &EnforcementLogEnvelope{
		PolicyID:  policyID,
		ControlID: controlID,
		Action:    action,
		Result:    resultStr,
		Timestamp: ts,
		Gemara:    enfLog,
	}
}

func bridgeActor(edgeRev string) gemara.Actor {
	return gemara.Actor{
		Contact: gemara.Contact{
			Name:        "agy-cue-bridge",
			Affiliation: strPtr("github.com/fatb4f/kernel"),
		},
		Id:          "agy-cue-bridge",
		Name:        "agy-cue-bridge",
		Type:        gemara.Software,
		Version:     fallbackString(edgeRev, "edge"),
		Description: "Stateless Go CUE edge contract evaluator sidecar",
	}
}

func defaultMappingReferences(policyID string) []gemara.MappingReference {
	return []gemara.MappingReference{
		{
			Id:          policyID,
			Title:       "External Observer Kernel Security & Contract Governance Policy",
			Version:     ArtifactVersion,
			Description: "Layer 3 Gemara policy governing github.com/fatb4f/kernel.",
		},
		{
			Id:          CatalogReferenceID,
			Title:       "OpenSSF Open Source Project Security Baseline",
			Version:     "2026-02",
			Description: "Minimum security controls for open source software repositories.",
			Url:         "https://baseline.openssf.org/",
		},
	}
}

func assessmentRequirementID(controlID string) string {
	if strings.Contains(controlID, ".") {
		return controlID
	}
	return controlID + ".01"
}

func strPtr(s string) *string {
	return &s
}

func fallbackString(val, fallback string) string {
	trimmed := strings.TrimSpace(val)
	if trimmed == "" {
		return fallback
	}
	return trimmed
}

func sanitizeID(s string) string {
	var b strings.Builder
	for _, r := range s {
		if (r >= 'a' && r <= 'z') || (r >= 'A' && r <= 'Z') || (r >= '0' && r <= '9') || r == '-' || r == '_' {
			b.WriteRune(r)
		} else {
			b.WriteByte('-')
		}
	}
	out := strings.Trim(b.String(), "-")
	if out == "" {
		return "entry"
	}
	if len(out) > 48 {
		return out[:48]
	}
	return out
}
