package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_cross_brain_turn_round_overflow: observerkernel.#CrossBrainTurn & {
	schema_version: "brain.v1"
	brain:          "kernel"
	thread_id:      "c_example0002"
	slug:           "round-overflow-fixture"
	title:          "Round Overflow Fixture"
	project:        "example-workspace"
	category:       "engineering"
	status:         "handoff"
	updated_at:     "2027-01-01T12:40:26-05:00"
	target_brain:   "gemini"
	refs:           []
	artifacts:      ["artifact_20270101-124026_agy_review.json"]
	body: {
		context_and_goal:      "Test BIBO 2-round bound."
		decisions_and_outputs: []
		next_actions:          []
	}
	semconv_attrs: {
		"brain.namespace":  "kernel"
		"brain.project":    "example-workspace"
		"brain.author":     "agy"
		"review.turn_kind": "review"
		"review.verdict":   "needs_revision"
		"review.round":     3 // MUST FAIL: exceeds max round 2
		"agy.surface":      "cli"
	}
}
