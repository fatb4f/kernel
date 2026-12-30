package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_nonzero_fp: observerkernel.#ShadowPromotionGate & {
	ruleId:                "host.context.compaction_drift"
	minSoakSamples:        100
	observedSamples:       150
	realTrafficFalsePos:   1 // MUST FAIL: must be 0
	hypothesesRun:         2
	hypothesesMatched:     2
	syntheticLeakedToProd: 0
	eligibleForPromotion:  true
}
