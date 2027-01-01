package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_convergence_gate_round2_unblocked: observerkernel.#ConvergenceGate & {
	topic_id:       "c_example0002"
	round:          2
	gemini_verdict: "needs_revision"
	agy_verdict:    "approve"
	status:         "handoff" // MUST FAIL: round 2 divergence forces status "blocked"
	target_brain:   "gemini"
}
