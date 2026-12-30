package positive

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

valid_shadow_promotion_gate: observerkernel.#ShadowPromotionGate & {
	ruleId:                "host.context.compaction_drift"
	minSoakSamples:        100
	observedSamples:       150
	realTrafficFalsePos:   0
	hypothesesRun:         2
	hypothesesMatched:     2
	syntheticLeakedToProd: 0
	eligibleForPromotion:  true
}
