package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_workspace_binding_schema_version: observerkernel.#WorkspaceBinding & {
	schema_version:   "brain.v1" // MUST FAIL: must be brain.workspace.v1
	project:          "example-workspace"
	title:            "Wrong Schema Version Fixture"
	category:         "engineering"
	status:           "active"
	updated_at:       "2027-01-01T12:40:26-05:00"
	shared_brain_uri: "brain://kernel/c_example0002"
	repos:            []
}
