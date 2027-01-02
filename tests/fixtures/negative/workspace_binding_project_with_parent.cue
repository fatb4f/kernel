package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_project_with_parent: observerkernel.#WorkspaceBinding & {
	schema_version: "brain.workspace.v1"
	workspace_kind: "project"
	project:        "example-project"
	parent_project: "unexpected-parent" // MUST FAIL: top-level project cannot declare parent_project
	title:          "Project With Parent Fixture"
	category:       "engineering"
	status:         "active"
	updated_at:     "2027-01-01T15:31:00-05:00"
	repos:          []
}
