package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_cross_brain_turn_bad_filename: observerkernel.#CrossBrainTurn & {
	schema_version: "brain.v1"
	brain:          "kernel"
	thread_id:      "c_example0002"
	slug:           "bad-filename-fixture"
	title:          "Bad Turn Filename Fixture"
	project:        "example-workspace"
	category:       "engineering"
	status:         "handoff"
	updated_at:     "2027-01-01T12:40:26-05:00"
	target_brain:   "gemini"
	refs:           []
	artifacts:      ["summary_20270101-1240.json"] // MUST FAIL: not #KernelBusFilename
	body: {
		context_and_goal:      "Test immutable author-scoped filename regex."
		decisions_and_outputs: []
		next_actions:          []
	}
	semconv_attrs: {
		"brain.namespace":  "kernel"
		"brain.project":    "example-workspace"
		"brain.author":     "gemini"
		"review.turn_kind": "summary"
		"review.verdict":   "converged"
		"review.round":     1
	}
}
