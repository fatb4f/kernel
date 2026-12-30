// External Observer Adaptive Feedback Controller — Stateless Client Relay Sentinel Contract
// Toolchain target: cue edge (cuelang.org/go@master, language v0.19.0)
// Reused unchanged by Phase 2 observerd & agy-cue-bridge (cue.v1.VetTransition).
package observerkernel

import "time"

#RelayReason:
	"compaction_preempt" |
		"ttft_cliff" |
		"turn_limit" |
		"manual_rotate" |
		"handoff_intake" |
		"phase_boundary"

#RelayTargetMode: "readonly" | "plan" | "mutating"

// #RelayReady defines the atomic wire sentinel written via temp-file + mv into
// $XDG_RUNTIME_DIR/agy-relay/outbox/ before a stateless agy client rotation.
#RelayReady: {
	schema_version:         "relay.v1"
	old_pid:                int & >=1
	handoff_uri:            string & =~"^brain://(agy|gemini|kernel|host)/[A-Za-z0-9_./:-]+\\.(json|md)$"
	git_head:               string & =~"^[0-9a-f]{40}$"
	hop_count:              int & >=0 & <=max_hops
	max_hops:               int & >=1 & <=5
	reason:                 #RelayReason
	requires_human_confirm: bool
	created_at:             time.Time
	target_mode:            *"plan" | #RelayTargetMode
	client_id?:             string & =~"^[A-Za-z0-9._-]{1,48}$"
	conversation_id?:       string & =~"^[A-Za-z0-9_-]{1,128}$"
	approved_by?:           string & =~"^[A-Za-z0-9._-]{1,64}$"
	approved_at?:           time.Time

	// Fail-closed safety invariant: mutating phases and phase boundaries MUST pause
	// for explicit human approval.
	if target_mode == "mutating" || reason == "phase_boundary" {
		requires_human_confirm: true
	}
}

// #RelayDispatchGate is the fail-closed admission contract checked before tearing down
// old_pid or starting agy-client@<id>.service:
//   1. Circuit breaker: hop_count < max_hops
//   2. Human approval gate: requires_human_confirm == true demands approved_by & approved_at
#RelayDispatchGate: {
	#RelayReady
	max_hops:               int
	hop_count:              <max_hops
	requires_human_confirm: bool
	if requires_human_confirm == true {
		approved_by: string & =~"^[A-Za-z0-9._-]{1,64}$"
		approved_at: time.Time
	}
}
