package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_synthetic_leak: observerkernel.#ShadowPromotionGate & {
	ruleId:                "host.context.compaction_drift"
	minSoakSamples:        100
	observedSamples:       150
	realTrafficFalsePos:   0
	hypothesesRun:         2
	hypothesesMatched:     2
	syntheticLeakedToProd: 1 // MUST FAIL: must be 0
	eligibleForPromotion:  true
}
