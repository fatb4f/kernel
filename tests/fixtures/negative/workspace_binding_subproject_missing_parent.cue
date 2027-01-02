package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_subproject_missing_parent: observerkernel.#WorkspaceBinding & {
	schema_version: "brain.workspace.v1"
	workspace_kind: "subproject"
	project:        "example-subproject"
	title:          "Subproject Missing Parent Fixture"
	category:       "engineering"
	status:         "active"
	updated_at:     "2027-01-01T15:31:00-05:00"
	repos:          []
}
