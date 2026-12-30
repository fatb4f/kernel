package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_brain_ledger_timestamp: observerkernel.#BrainLedgerEntry & {
	schema_version: "brain.v1"
	brain:          "gemini"
	slug:           "bad-timestamp-fixture"
	title:          "Invalid RFC3339 Timestamp Fixture"
	project:        "kernel"
	category:       "engineering"
	status:         "active"
	updated_at:     "2026-12-29 19:00:00" // MUST FAIL: not RFC3339 time.Time
	target_brain:   "agy"
	refs:           []
	artifacts:      []
	body: {
		context_and_goal:      "Test RFC3339 validation."
		decisions_and_outputs: []
		next_actions:          []
	}
}
