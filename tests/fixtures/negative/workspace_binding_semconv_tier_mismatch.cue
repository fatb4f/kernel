package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_semconv_tier_mismatch: observerkernel.#WorkspaceBinding & {
	schema_version: "brain.workspace.v1"
	workspace_kind: "project"
	project_tier:   2
	project:        "example-control-plane"
	title:          "SemConv Tier Mismatch Fixture"
	category:       "engineering"
	status:         "active"
	updated_at:     "2027-01-01T23:40:00-05:00"
	repos: [
		{
			path: "src/example-control-plane"
			role: "control-plane"
		},
	]
	semconv_attrs: {
		"brain.namespace": "kernel"
		"brain.project":   "example-control-plane"
		"workspace.kind":  "project"
		"workspace.tier":  1 // MUST FAIL: conflicts with project_tier 2
	}
}
