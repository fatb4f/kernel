package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_workspace_binding_symlink_repos: observerkernel.#SessionizerTopology & {
	symlink_repos: true // MUST FAIL: repos stay at ~/src/<repo> without symlinks
}
