package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_convergence_gate_cycle2_unclosed: observerkernel.#ConvergenceGate & {
	topic_id:                       "c_example0002"
	round:                          1
	cycle:                          2
	previous_cycle_closed_by_human: false // MUST FAIL: cycle > 1 requires human close of previous cycle
	gemini_verdict:                 "approve"
	agy_verdict:                    "approve"
	status:                         "handoff"
	target_brain:                   "none"
}
