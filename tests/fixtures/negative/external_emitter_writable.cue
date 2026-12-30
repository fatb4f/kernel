package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_external_emitter: observerkernel.#Emitter & {
	id:        "ext-pos-feed"
	domain:    "hospitality-ops-example"
	kind:      "documented_api"
	ownership: "external_uncontrolled"
	signals:   ["logs"]
	readOnly:  false // MUST FAIL: external_uncontrolled requires readOnly: true
}
