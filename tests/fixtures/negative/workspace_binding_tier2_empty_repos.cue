package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_tier2_empty_repos: observerkernel.#WorkspaceBinding & {
	schema_version: "brain.workspace.v1"
	workspace_kind: "project"
	project_tier:   2 // MUST FAIL: Tier 2 requires list.MinItems(1) repos
	project:        "example-control-plane"
	title:          "Tier 2 Empty Repos Fixture"
	category:       "engineering"
	status:         "active"
	updated_at:     "2027-01-01T23:40:00-05:00"
	repos:          []
}
