package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_bridge_timeout: observerkernel.#CueEvaluatorBridge & {
	channel:       "edge"
	transport:     "stdio"
	evalTimeoutMs: 250 // MUST FAIL: <= 150
	failClosed:    true
}
