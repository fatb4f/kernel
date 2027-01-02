package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_semconv_parent_mismatch: observerkernel.#WorkspaceBinding & {
	schema_version: "brain.workspace.v1"
	workspace_kind: "subproject"
	project:        "example-subproject"
	parent_project: "example-workspace"
	title:          "SemConv Parent Project Mismatch Fixture"
	category:       "engineering"
	status:         "active"
	updated_at:     "2027-01-01T23:40:00-05:00"
	repos:          []
	semconv_attrs: {
		"brain.namespace":      "kernel"
		"brain.project":        "example-subproject"
		"workspace.kind":       "subproject"
		"brain.parent_project": "different-parent" // MUST FAIL: conflicts with parent_project
	}
}
