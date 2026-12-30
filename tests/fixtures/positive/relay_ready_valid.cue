package positive

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

// 1. Auto-dispatchable non-mutating rotation sentinel (default target_mode: "plan")
valid_relay_dispatch_auto: observerkernel.#RelayDispatchGate & {
	schema_version:         "relay.v1"
	old_pid:                424242
	handoff_uri:            "brain://agy/c_example0001/handoff_20261229-1850.md"
	git_head:               "58336c1fd30f7e4d571bea002f496be4c2b04c7d"
	hop_count:              0
	max_hops:               3
	reason:                 "compaction_preempt"
	requires_human_confirm: false
	created_at:             "2026-12-29T18:50:00-05:00"
}

// 2. Valid wire sentinel awaiting human confirmation before a mutating phase
valid_relay_pending_human: observerkernel.#RelayReady & {
	schema_version:         "relay.v1"
	old_pid:                424242
	handoff_uri:            "brain://gemini/c_example0001/handoff_20261229-1630.md"
	git_head:               "58336c1fd30f7e4d571bea002f496be4c2b04c7d"
	hop_count:              1
	max_hops:               3
	reason:                 "phase_boundary"
	target_mode:            "mutating"
	requires_human_confirm: true
	created_at:             "2026-12-29T18:55:00-05:00"
}

// 3. Human-approved mutating sentinel passes #RelayDispatchGate
valid_relay_approved_mutating: observerkernel.#RelayDispatchGate & {
	schema_version:         "relay.v1"
	old_pid:                424242
	handoff_uri:            "brain://gemini/c_example0001/handoff_20261229-1630.md"
	git_head:               "58336c1fd30f7e4d571bea002f496be4c2b04c7d"
	hop_count:              1
	max_hops:               3
	reason:                 "phase_boundary"
	target_mode:            "mutating"
	requires_human_confirm: true
	created_at:             "2026-12-29T18:55:00-05:00"
	approved_by:            "operator"
	approved_at:            "2026-12-29T18:56:00-05:00"
}

// 4. Canonical JSON handoff URI under brain://kernel/ passes #RelayDispatchGate
valid_relay_kernel_json_handoff: observerkernel.#RelayDispatchGate & {
	schema_version:         "relay.v1"
	old_pid:                424242
	handoff_uri:            "brain://kernel/c_example0001/handoff_20261229-1900.json"
	git_head:               "58336c1fd30f7e4d571bea002f496be4c2b04c7d"
	hop_count:              0
	max_hops:               3
	reason:                 "handoff_intake"
	requires_human_confirm: false
	created_at:             "2026-12-29T19:00:00-05:00"
}
