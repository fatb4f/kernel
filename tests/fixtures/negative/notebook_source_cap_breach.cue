package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_notebook_cap: observerkernel.#OuterNotebookObserver & {
	platform:         "gemini_notebook"
	actuationAllowed: false
	refreshModel:     "checkpointed_micro_batch"
	maxSources:       350 // MUST FAIL: <= 300
	ledgerRoot:       "/External Observer Adaptive Feedback Controller"
	rollingDigests:   []
	outputs:          ["mind_map"]
}
