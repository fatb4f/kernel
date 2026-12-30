package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_relay_unapproved_confirm: observerkernel.#RelayDispatchGate & {
	schema_version:         "relay.v1"
	old_pid:                424242
	handoff_uri:            "brain://gemini/c_example0001/handoff_20261229-1630.md"
	git_head:               "58336c1fd30f7e4d571bea002f496be4c2b04c7d"
	hop_count:              0
	max_hops:               3
	reason:                 "phase_boundary"
	requires_human_confirm: true // MUST FAIL #RelayDispatchGate without approved_by & approved_at
	created_at:             "2026-12-29T18:50:00-05:00"
}
