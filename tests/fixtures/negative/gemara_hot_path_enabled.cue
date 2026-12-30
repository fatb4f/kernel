package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_gemara_hot_path: observerkernel.#GemaraProjection & {
	enabled:        true
	hotPathAllowed: true // MUST FAIL: hotPathAllowed must be false
}
