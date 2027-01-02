package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_subproject_depth_exceeded: observerkernel.#WorkspaceBinding & {
	schema_version: "brain.workspace.v1"
	workspace_kind: "subproject"
	project:        "example-subproject"
	parent_project: "example-parent"
	subprojects:    ["nested-too-deep"] // MUST FAIL: max nesting depth 2
	title:          "Subproject Depth Exceeded Fixture"
	category:       "engineering"
	status:         "active"
	updated_at:     "2027-01-01T15:31:00-05:00"
	repos:          []
}
