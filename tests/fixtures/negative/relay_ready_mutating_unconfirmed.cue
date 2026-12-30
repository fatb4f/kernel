package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_relay_mutating_unconfirmed: observerkernel.#RelayReady & {
	schema_version:         "relay.v1"
	old_pid:                424242
	handoff_uri:            "brain://agy/c_example0001/handoff_20261229-1850.md"
	git_head:               "58336c1fd30f7e4d571bea002f496be4c2b04c7d"
	hop_count:              0
	max_hops:               3
	reason:                 "manual_rotate"
	target_mode:            "mutating"
	requires_human_confirm: false // MUST FAIL: mutating phase requires human confirmation
	created_at:             "2026-12-29T18:50:00-05:00"
}
