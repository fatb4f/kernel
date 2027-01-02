package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_cross_brain_turn_cycle_zero: observerkernel.#CrossBrainTurn & {
	schema_version: "brain.v1"
	brain:          "kernel"
	thread_id:      "c_example0002"
	slug:           "example-workspace-shared-brain"
	title:          "Invalid Review Cycle Zero"
	project:        "example-workspace"
	category:       "engineering"
	status:         "handoff"
	updated_at:     "2027-01-01T15:31:00-05:00"
	target_brain:   "gemini"
	refs:           []
	artifacts:      ["artifact_20270101-153100_agy_proposal.json"]
	body: {
		context_and_goal:      "Test cycle >= 1 bound."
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
		"review.cycle":     0 // MUST FAIL: must be >= 1
		"agy.surface":      "cli"
	}
}
