package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_cross_brain_turn_cycle2_unclosed: observerkernel.#CrossBrainTurn & {
	schema_version: "brain.v1"
	brain:          "kernel"
	thread_id:      "c_example0002"
	slug:           "example-workspace-shared-brain"
	title:          "AGY Cycle-2 Without Human Close"
	project:        "example-workspace"
	category:       "engineering"
	status:         "handoff"
	updated_at:     "2027-01-01T15:31:00-05:00"
	target_brain:   "gemini"
	refs: [
		{
			uri:  "brain://kernel/c_example0002/artifact_20270101-123454_gemini_decision.json"
			rel:  "continues"
			note: "Prior turn without human close attestation."
		},
	]
	artifacts: ["artifact_20270101-153100_agy_proposal.json"]
	body: {
		context_and_goal:      "Attempt to open cycle 2 without human close evidence."
		decisions_and_outputs: []
		next_actions:          []
	}
	semconv_attrs: {
		"brain.namespace":  "kernel"
		"brain.project":    "example-workspace"
		"brain.author":     "agy"
		"review.turn_kind": "proposal"
		"review.verdict":   "approve"
		"review.round":     1
		"review.cycle":     2 // MUST FAIL: missing refs and review.previous_cycle_closed_by_human: true
		"agy.surface":      "cli"
		"cue.contract_rev": "1.2.0-edge"
	}
}
