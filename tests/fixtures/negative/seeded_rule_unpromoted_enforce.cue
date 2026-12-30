package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_unpromoted_seeded_rule: observerkernel.#PolicyRule & {
	id:                 "host.seeded.unvetted"
	origin:             "seeded"
	mode:               "enforce" // MUST FAIL: seeded rule without promotedBy must stay in mode: "shadow"
	namespace:          "agy.cli"
	antiRecursionGuard: "telemetry.source != \"weaver.live_check\""
}
