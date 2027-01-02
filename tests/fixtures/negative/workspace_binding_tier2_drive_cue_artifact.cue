package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_tier2_drive_cue_artifact: observerkernel.#WorkspaceBinding & {
	schema_version: "brain.workspace.v1"
	workspace_kind: "project"
	project_tier:   2
	project:        "example-control-plane"
	title:          "Tier 2 Drive CUE Artifact Fixture"
	category:       "engineering"
	status:         "active"
	updated_at:     "2027-01-01T23:40:00-05:00"
	repos: [
		{
			path: "src/example-control-plane"
			role: "control-plane"
		},
	]
	artifacts: [
		"project_index.json",
		"split_brain_contract.cue", // MUST FAIL: Tier 2 forbids .cue files in Drive artifacts
	]
}
