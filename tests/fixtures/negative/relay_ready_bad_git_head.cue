package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_relay_bad_git_head: observerkernel.#RelayReady & {
	schema_version:         "relay.v1"
	old_pid:                424242
	handoff_uri:            "brain://agy/c_example0001/handoff_20261229-1850.md"
	git_head:               "58336c1" // MUST FAIL: full 40-char lowercase SHA required
	hop_count:              0
	max_hops:               3
	reason:                 "compaction_preempt"
	requires_human_confirm: false
	created_at:             "2026-12-29T18:50:00-05:00"
}
