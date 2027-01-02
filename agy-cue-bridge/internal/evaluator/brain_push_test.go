package evaluator

import (
	"context"
	"strings"
	"testing"
)

func TestVetBrainArtifact_CrossBrainTurnAndGuards(t *testing.T) {
	eval := newTestEvaluator(t)
	ctx := context.Background()

	validAgy := []byte(`{
		"schema_version": "brain.v1",
		"brain": "kernel",
		"thread_id": "c_example0002",
		"slug": "example-workspace-shared-brain",
		"title": "AGY Round-2 Proposal",
		"project": "example-workspace",
		"category": "engineering",
		"status": "handoff",
		"updated_at": "2027-01-01T12:40:26-05:00",
		"target_brain": "both",
		"refs": [],
		"artifacts": ["artifact_20270101-124026_agy_proposal.json"],
		"body": {
			"context_and_goal": "Propose workspace binding and shared kernel bus contracts.",
			"decisions_and_outputs": ["Promote #WorkspaceBinding and #CrossBrainTurn."],
			"next_actions": ["Await approval."]
		},
		"semconv_attrs": {
			"brain.namespace": "kernel",
			"brain.project": "example-workspace",
			"brain.author": "agy",
			"review.turn_kind": "proposal",
			"review.verdict": "approve",
			"review.round": 2,
			"agy.surface": "cli"
		}
	}`)

	if res := eval.VetBrainArtifact(ctx, BrainKindCrossBrainTurn, "artifact_20270101-124026_agy_proposal.json", validAgy); res.Verdict != "allow" || len(res.Violations) != 0 {
		t.Fatalf("expected valid agy turn allow, got %+v", res)
	}

	validGemini := []byte(`{
		"schema_version": "brain.v1",
		"brain": "kernel",
		"thread_id": "c_example0002",
		"slug": "example-workspace-shared-brain",
		"title": "Gemini Round-2 Decision",
		"project": "example-workspace",
		"category": "engineering",
		"status": "handoff",
		"updated_at": "2027-01-01T12:34:54-05:00",
		"target_brain": "agy",
		"refs": [],
		"artifacts": ["artifact_20270101-123454_gemini_decision.json"],
		"body": {
			"context_and_goal": "Converge on Round-1 review.",
			"decisions_and_outputs": ["Accept findings."],
			"next_actions": ["Proceed."]
		},
		"semconv_attrs": {
			"brain.namespace": "kernel",
			"brain.project": "example-workspace",
			"brain.author": "gemini",
			"review.turn_kind": "decision",
			"review.verdict": "converged",
			"review.round": 2
		}
	}`)

	if res := eval.VetBrainArtifact(ctx, BrainKindCrossBrainTurn, "artifact_20270101-123454_gemini_decision.json", validGemini); res.Verdict != "allow" || len(res.Violations) != 0 {
		t.Fatalf("expected valid gemini turn allow, got %+v", res)
	}

	cases := []struct {
		name     string
		filename string
		payload  string
		wantSub  string
	}{
		{
			name:     "round overflow",
			filename: "artifact_20270101-124026_agy_proposal.json",
			payload:  strings.Replace(string(validAgy), `"review.round": 2`, `"review.round": 3`, 1),
			wantSub:  "out of bound <=2",
		},
		{
			name:     "bad filename",
			filename: "summary_20270101-1240.json",
			payload:  strings.Replace(string(validAgy), "artifact_20270101-124026_agy_proposal.json", "summary_20270101-1240.json", 1),
			wantSub:  "#KernelBusFilename",
		},
		{
			name:     "artifact mismatch",
			filename: "artifact_20270101-124027_agy_proposal.json",
			payload:  string(validAgy),
			wantSub:  "artifacts[0]",
		},
		{
			name:     "missing agy surface",
			filename: "artifact_20270101-124026_agy_proposal.json",
			payload:  strings.Replace(string(validAgy), ",\n\t\t\t\"agy.surface\": \"cli\"", "", 1),
			wantSub:  "agy.surface",
		},
		{
			name:     "redacted gen_ai.prompt key",
			filename: "artifact_20270101-124026_agy_proposal.json",
			payload:  strings.Replace(string(validAgy), `"agy.surface": "cli"`, `"agy.surface": "cli", "gen_ai.prompt": "secret"`, 1),
			wantSub:  "#DefaultRedactedKeys",
		},
		{
			name:     "redacted api_key",
			filename: "artifact_20270101-124026_agy_proposal.json",
			payload:  strings.Replace(string(validAgy), `"agy.surface": "cli"`, `"agy.surface": "cli", "api_key": "tok"`, 1),
			wantSub:  "#DefaultRedactedKeys",
		},
		{
			name:     "private key material",
			filename: "artifact_20270101-124026_agy_proposal.json",
			payload:  strings.Replace(string(validAgy), "Await approval.", "-----BEGIN OPENSSH PRIVATE KEY-----", 1),
			wantSub:  "private key material",
		},
	}

	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			res := eval.VetBrainArtifact(ctx, BrainKindCrossBrainTurn, tc.filename, []byte(tc.payload))
			if res.Verdict != "deny" {
				t.Fatalf("expected deny, got %+v", res)
			}
			joined := strings.Join(res.Violations, "\n")
			if !strings.Contains(joined, tc.wantSub) {
				t.Fatalf("expected violation containing %q, got:\n%s", tc.wantSub, joined)
			}
		})
	}
}

func TestVetBrainArtifact_WorkspaceBinding(t *testing.T) {
	eval := newTestEvaluator(t)
	ctx := context.Background()

	repoBound := []byte(`{
		"schema_version": "brain.workspace.v1",
		"project": "example-workspace",
		"title": "Example Workspace Binding",
		"category": "engineering",
		"status": "active",
		"created_at": "2026-12-31T17:08:53-05:00",
		"updated_at": "2027-01-01T14:15:00-05:00",
		"shared_brain_uri": "brain://kernel/c_example0002",
		"repos": [
			{"path": "src/kernel", "remote": "example-org/kernel", "role": "contracts-source-of-truth"}
		],
		"refs": [
			{"uri": "brain://kernel/c_example0002/summary_20261231-1708.json", "rel": "tracks", "note": "Tracks canonical workspace."}
		],
		"semconv_attrs": {"brain.namespace": "kernel", "brain.project": "example-workspace"}
	}`)

	if res := eval.VetBrainArtifact(ctx, BrainKindWorkspaceBinding, "project_index.json", repoBound); res.Verdict != "allow" {
		t.Fatalf("expected repo-bound binding allow, got %+v", res)
	}

	researchOnly := []byte(`{
		"schema_version": "brain.workspace.v1",
		"project": "example-research",
		"title": "Example Research Workspace",
		"category": "research",
		"status": "active",
		"updated_at": "2027-01-01T14:15:00-05:00",
		"layout_note": "Drive-only research workspace.",
		"artifacts": ["notes.md", "project_index.json"],
		"repos": [],
		"refs": [
			{"uri": "brain://gemini/c_example0003/summary_20261231-1600.json", "rel": "tracks", "note": "Initial research."}
		]
	}`)

	if res := eval.VetBrainArtifact(ctx, BrainKindWorkspaceBinding, "project_index.json", researchOnly); res.Verdict != "allow" {
		t.Fatalf("expected research binding allow, got %+v", res)
	}

	wrongVersion := strings.Replace(string(repoBound), "brain.workspace.v1", "brain.v1", 1)
	if res := eval.VetBrainArtifact(ctx, BrainKindWorkspaceBinding, "project_index.json", []byte(wrongVersion)); res.Verdict != "deny" {
		t.Fatalf("expected wrong schema_version deny, got %+v", res)
	}

	subprojectValid := []byte(`{
		"schema_version": "brain.workspace.v1",
		"workspace_kind": "subproject",
		"project": "example-subproject",
		"parent_project": "example-workspace",
		"title": "Example Sub-Project Binding",
		"category": "engineering",
		"status": "active",
		"updated_at": "2027-01-01T15:31:00-05:00",
		"shared_brain_uri": "brain://kernel/c_example0002",
		"repos": [
			{"path": "src/example-local", "role": "local-tooling"}
		],
		"semconv_attrs": {
			"brain.namespace": "kernel",
			"brain.project": "example-subproject",
			"workspace.kind": "subproject",
			"brain.parent_project": "example-workspace"
		}
	}`)
	if res := eval.VetBrainArtifact(ctx, BrainKindWorkspaceBinding, "project_index.json", subprojectValid); res.Verdict != "allow" {
		t.Fatalf("expected valid subproject with optional remote allow, got %+v", res)
	}

	v12NegCases := []struct {
		name    string
		kind    string
		fname   string
		payload string
	}{
		{
			name:    "subproject missing parent_project",
			kind:    BrainKindWorkspaceBinding,
			fname:   "project_index.json",
			payload: strings.Replace(string(subprojectValid), "\n\t\t\"parent_project\": \"example-workspace\",", "", 1),
		},
		{
			name:    "subproject with non-empty subprojects",
			kind:    BrainKindWorkspaceBinding,
			fname:   "project_index.json",
			payload: strings.Replace(string(subprojectValid), `"repos": [`, `"subprojects": ["too-deep"], "repos": [`, 1),
		},
		{
			name:    "project with parent_project",
			kind:    BrainKindWorkspaceBinding,
			fname:   "project_index.json",
			payload: strings.Replace(string(repoBound), `"project": "example-workspace",`, `"project": "example-workspace", "parent_project": "other-parent",`, 1),
		},
		{
			name:    "file-path shared_brain_uri",
			kind:    BrainKindWorkspaceBinding,
			fname:   "project_index.json",
			payload: strings.Replace(string(repoBound), `"brain://kernel/c_example0002"`, `"brain://kernel/c_example0002/artifact_20270101-124026_agy_proposal.json"`, 1),
		},
		{
			name:  "review.cycle zero",
			kind:  BrainKindCrossBrainTurn,
			fname: "artifact_20270101-124026_agy_proposal.json",
			payload: `{
				"schema_version": "brain.v1",
				"brain": "kernel",
				"thread_id": "c_example0002",
				"slug": "example-workspace-shared-brain",
				"title": "AGY Cycle Zero",
				"project": "example-workspace",
				"category": "engineering",
				"status": "handoff",
				"updated_at": "2027-01-01T12:40:26-05:00",
				"target_brain": "both",
				"refs": [],
				"artifacts": ["artifact_20270101-124026_agy_proposal.json"],
				"body": {"context_and_goal": "Test cycle bound.", "decisions_and_outputs": [], "next_actions": []},
				"semconv_attrs": {
					"brain.namespace": "kernel",
					"brain.project": "example-workspace",
					"brain.author": "agy",
					"review.turn_kind": "proposal",
					"review.verdict": "approve",
					"review.round": 1,
					"review.cycle": 0,
					"agy.surface": "cli"
				}
			}`,
		},
	}

	for _, tc := range v12NegCases {
		t.Run(tc.name, func(t *testing.T) {
			if res := eval.VetBrainArtifact(ctx, tc.kind, tc.fname, []byte(tc.payload)); res.Verdict != "deny" {
				t.Fatalf("expected deny for %s, got %+v", tc.name, res)
			}
		})
	}

	cycle2Turn := []byte(`{
		"schema_version": "brain.v1",
		"brain": "kernel",
		"thread_id": "c_example0002",
		"slug": "example-workspace-shared-brain",
		"title": "AGY Cycle 2 Proposal",
		"project": "example-workspace",
		"category": "engineering",
		"status": "handoff",
		"updated_at": "2027-01-01T12:40:26-05:00",
		"target_brain": "both",
		"refs": [
			{"uri": "brain://kernel/c_example0002/artifact_20270101-123454_gemini_decision.json", "rel": "continues", "note": "Human arbiter closed cycle 1."}
		],
		"artifacts": ["artifact_20270101-124026_agy_proposal.json"],
		"body": {"context_and_goal": "Test cycle 2.", "decisions_and_outputs": [], "next_actions": []},
		"semconv_attrs": {
			"brain.namespace": "kernel",
			"brain.project": "example-workspace",
			"brain.author": "agy",
			"review.turn_kind": "proposal",
			"review.verdict": "approve",
			"review.round": 1,
			"review.cycle": 2,
			"review.previous_cycle_closed_by_human": true,
			"agy.surface": "cli"
		}
	}`)
	if res := eval.VetBrainArtifact(ctx, BrainKindCrossBrainTurn, "artifact_20270101-124026_agy_proposal.json", cycle2Turn); res.Verdict != "allow" {
		t.Fatalf("expected review.cycle=2 with human close allow, got %+v", res)
	}

	cycle2Unclosed := strings.Replace(string(cycle2Turn), `"review.previous_cycle_closed_by_human": true,`, "", 1)
	if cycle2Unclosed == string(cycle2Turn) {
		t.Fatal("failed to construct cycle2Unclosed fixture")
	}
	if res := eval.VetBrainArtifact(ctx, BrainKindCrossBrainTurn, "artifact_20270101-124026_agy_proposal.json", []byte(cycle2Unclosed)); res.Verdict != "deny" {
		t.Fatalf("expected review.cycle=2 without human close deny, got %+v", res)
	}

	cycle2NoRefs := strings.Replace(string(cycle2Turn), `"refs": [
			{"uri": "brain://kernel/c_example0002/artifact_20270101-123454_gemini_decision.json", "rel": "continues", "note": "Human arbiter closed cycle 1."}
		],`, `"refs": [],`, 1)
	if cycle2NoRefs == string(cycle2Turn) {
		t.Fatal("failed to construct cycle2NoRefs fixture")
	}
	if res := eval.VetBrainArtifact(ctx, BrainKindCrossBrainTurn, "artifact_20270101-124026_agy_proposal.json", []byte(cycle2NoRefs)); res.Verdict != "deny" {
		t.Fatalf("expected review.cycle=2 with empty refs deny, got %+v", res)
	}
}
