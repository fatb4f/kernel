package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_low_soak: observerkernel.#ShadowPromotionGate & {
	ruleId:                "host.context.compaction_drift"
	minSoakSamples:        100
	observedSamples:       50 // MUST FAIL: < minSoakSamples
	realTrafficFalsePos:   0
	hypothesesRun:         2
	hypothesesMatched:     2
	syntheticLeakedToProd: 0
	eligibleForPromotion:  true
}
