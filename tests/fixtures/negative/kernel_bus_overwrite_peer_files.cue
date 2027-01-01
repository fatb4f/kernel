package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_kernel_bus_overwrite_peer_files: observerkernel.#KernelBusAppendPolicy & {
	overwrite_peer_files: true // MUST FAIL: shared bus is strictly append-only
}
