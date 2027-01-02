package positive

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

valid_workspace_binding: observerkernel.#WorkspaceBinding & {
	schema_version:   "brain.workspace.v1"
	workspace_kind:   "project"
	project:          "example-workspace"
	subprojects:      ["example-subproject"]
	title:            "Example Observer Workspace Binding"
	category:         "engineering"
	status:           "active"
	created_at:       "2026-12-31T17:08:53-05:00"
	updated_at:       "2027-01-01T12:40:26-05:00"
	shared_brain_uri: "brain://kernel/c_example0002"
	repos: [
		{
			path:           "src/kernel"
			remote:         "example-org/kernel"
			role:           "contracts-source-of-truth"
			id:             "kernel"
			default_branch: "main"
		},
		{
			path:   "~/src/dotfiles"
			remote: "example-org/dotfiles"
			role:   "example-bound-repo"
		},
	]
	topology: {}
	surfaces: ["cli", "ide", "cloud"]
	refs: [
		{
			uri:  "brain://kernel/c_example0002/summary_20261231-1708.json"
			rel:  "tracks"
			note: "Canonical workspace topology and shared kernel bus binding"
		},
	]
	semconv_attrs: {
		"brain.namespace":  "kernel"
		"brain.project":    "example-workspace"
		"workspace.kind":   "project"
		"agy.surface":      "cli"
		"cue.contract_rev": "1.2.0-edge"
	}
}

valid_workspace_binding_subproject: observerkernel.#WorkspaceBinding & {
	schema_version:   "brain.workspace.v1"
	workspace_kind:   "subproject"
	project:          "example-subproject"
	parent_project:   "example-workspace"
	title:            "Example Sub-Project Workspace Binding"
	category:         "engineering"
	status:           "active"
	updated_at:       "2027-01-01T15:31:00-05:00"
	shared_brain_uri: "brain://kernel/c_example0002"
	repos: [
		{
			path: "src/example-local"
			role: "local-tooling"
		},
	]
	semconv_attrs: {
		"brain.namespace":      "kernel"
		"brain.project":        "example-subproject"
		"workspace.kind":       "subproject"
		"brain.parent_project": "example-workspace"
		"cue.contract_rev":     "1.2.0-edge"
	}
}

valid_drive_project_layout_policy: observerkernel.#DriveProjectLayoutPolicy & {}

valid_workspace_bindings_manifest: observerkernel.#WorkspaceBindingsManifest & {
	schema_version: "brain.workspace_manifest.v1"
	updated_at:     "2027-01-01T12:40:26-05:00"
	topology: {
		ledger_stage_root: "~/work/external-observer/ledger"
	}
	bindings: [valid_workspace_binding]
}

valid_workspace_binding_research: observerkernel.#WorkspaceBinding & {
	schema_version: "brain.workspace.v1"
	project:        "example-research"
	title:          "Example Research Workspace Binding"
	category:       "research"
	status:         "active"
	created_at:     "2026-12-31T16:00:00-05:00"
	updated_at:     "2027-01-01T14:15:00-05:00"
	layout_note:    "Drive-only research workspace; thread snapshots live under /brains/gemini/threads/."
	artifacts: [
		"research_notes.md",
		"project_index.json",
	]
	refs: [
		{
			uri:  "brain://gemini/c_example0003/summary_20261231-1600.json"
			rel:  "tracks"
			note: "Initial research snapshot"
		},
	]
	semconv_attrs: {
		"brain.namespace": "gemini"
		"brain.project":   "example-research"
	}
}

valid_cross_brain_turn_agy: observerkernel.#CrossBrainTurn & {
	schema_version: "brain.v1"
	brain:          "kernel"
	thread_id:      "c_example0002"
	slug:           "example-workspace-shared-brain"
	title:          "AGY Round-2 Proposal"
	project:        "example-workspace"
	category:       "engineering"
	status:         "handoff"
	updated_at:     "2027-01-01T12:40:26-05:00"
	target_brain:   "both"
	refs:           []
	artifacts:      ["artifact_20270101-124026_agy_proposal.json"]
	body: {
		context_and_goal:      "Propose workspace binding and shared kernel bus contracts."
		decisions_and_outputs: ["Promote #WorkspaceBinding and #CrossBrainTurn."]
		next_actions:          ["Await human approval."]
	}
	semconv_attrs: {
		"brain.namespace":  "kernel"
		"brain.project":    "example-workspace"
		"brain.author":     "agy"
		"review.turn_kind": "proposal"
		"review.verdict":   "approve"
		"review.round":     2
		"agy.surface":      "cli"
		"contract.digest":  "0000000000000000000000000000000000000000000000000000000000000000"
		"cue.contract_rev": "1.1.0-edge"
	}
}

valid_cross_brain_turn_gemini: observerkernel.#CrossBrainTurn & {
	schema_version: "brain.v1"
	brain:          "kernel"
	thread_id:      "c_example0002"
	slug:           "example-workspace-shared-brain"
	title:          "Gemini Round-2 Convergence Decision"
	project:        "example-workspace"
	category:       "engineering"
	status:         "handoff"
	updated_at:     "2027-01-01T12:34:54-05:00"
	target_brain:   "agy"
	refs:           []
	artifacts:      ["artifact_20270101-123454_gemini_decision.json"]
	body: {
		context_and_goal:      "Converge on Round-1 review findings."
		decisions_and_outputs: ["Accept all findings."]
		next_actions:          ["Proceed with worktree PRs."]
	}
	semconv_attrs: {
		"brain.namespace":  "kernel"
		"brain.project":    "example-workspace"
		"brain.author":     "gemini"
		"review.turn_kind": "decision"
		"review.verdict":   "converged"
		"review.round":     2
		"cue.contract_rev": "1.1.0-edge"
	}
}

valid_convergence_gate_converged: observerkernel.#ConvergenceGate & {
	topic_id:       "c_example0002"
	round:          2
	gemini_verdict: "converged"
	agy_verdict:    "approve"
	status:         "handoff"
	target_brain:   "agy"
}

valid_convergence_gate_round2_blocked: observerkernel.#ConvergenceGate & {
	topic_id:       "c_example0002"
	round:          2
	gemini_verdict: "needs_revision"
	agy_verdict:    "approve"
}

valid_kernel_bus_append_policy: observerkernel.#KernelBusAppendPolicy & {}

valid_cross_brain_turn_cycle2: observerkernel.#CrossBrainTurn & {
	schema_version: "brain.v1"
	brain:          "kernel"
	thread_id:      "c_example0002"
	slug:           "example-workspace-shared-brain"
	title:          "AGY Cycle-2 Proposal"
	project:        "example-workspace"
	category:       "engineering"
	status:         "handoff"
	updated_at:     "2027-01-01T15:31:00-05:00"
	target_brain:   "gemini"
	refs: [
		{
			uri:  "brain://kernel/c_example0002/artifact_20270101-123454_gemini_decision.json"
			rel:  "continues"
			note: "Human arbiter closed cycle 1 before starting cycle 2."
		},
	]
	artifacts: ["artifact_20270101-153100_agy_proposal.json"]
	body: {
		context_and_goal:      "Start cycle 2 after human arbiter closed cycle 1."
		decisions_and_outputs: ["Open cycle-2 review."]
		next_actions:          ["Await peer review."]
	}
	semconv_attrs: {
		"brain.namespace":                       "kernel"
		"brain.project":                         "example-workspace"
		"brain.author":                          "agy"
		"review.turn_kind":                      "proposal"
		"review.verdict":                        "approve"
		"review.round":                          1
		"review.cycle":                          2
		"review.previous_cycle_closed_by_human": true
		"agy.surface":                           "cli"
		"cue.contract_rev":                      "1.2.0-edge"
	}
}

valid_convergence_gate_cycle2: observerkernel.#ConvergenceGate & {
	topic_id:                       "c_example0002"
	round:                          1
	cycle:                          2
	previous_cycle_closed_by_human: true
	gemini_verdict:                 "converged"
	agy_verdict:                    "approve"
	status:                         "handoff"
	target_brain:                   "none"
}

valid_workspace_binding_tier0_strict: observerkernel.#WorkspaceBinding & {
	schema_version:   "brain.workspace.v1"
	workspace_kind:   "project"
	project_tier:     0
	privacy_boundary: "drive_only_strict"
	project:          "case-ledger-example"
	title:            "Example Tier 0 Strict Case Workspace"
	category:         "personal"
	status:           "active"
	updated_at:       "2027-01-01T23:40:00-05:00"
	repos:            []
	artifacts:        ["project_index.json"]
	semconv_attrs: {
		"brain.namespace":  "gemini"
		"brain.project":    "case-ledger-example"
		"workspace.kind":   "project"
		"workspace.tier":   0
		"cue.contract_rev": "1.2.0-edge"
	}
}

valid_workspace_binding_tier2: observerkernel.#WorkspaceBinding & {
	schema_version:   "brain.workspace.v1"
	workspace_kind:   "project"
	project_tier:     2
	privacy_boundary: "standard"
	project:          "example-control-plane"
	title:            "Example Tier 2 Repo-Backed Control Plane"
	category:         "engineering"
	status:           "active"
	updated_at:       "2027-01-01T23:40:00-05:00"
	repos: [
		{
			path:            "src/example-control-plane"
			remote:          "example-org/example-control-plane"
			role:            "control-plane"
			mcp_allowlisted: true
		},
		{
			path:   "src/example-companion"
			remote: "example-org/example-companion"
			role:   "companion-tooling"
		},
	]
	artifacts: ["project_index.json"]
	semconv_attrs: {
		"brain.namespace":  "kernel"
		"brain.project":    "example-control-plane"
		"workspace.kind":   "project"
		"workspace.tier":   2
		"cue.contract_rev": "1.2.0-edge"
	}
}
