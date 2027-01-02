package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_repo_bad_mcp_allowlisted: observerkernel.#WorkspaceBinding & {
	schema_version: "brain.workspace.v1"
	workspace_kind: "project"
	project_tier:   2
	project:        "example-control-plane"
	title:          "Invalid Non-Bool mcp_allowlisted Fixture"
	category:       "engineering"
	status:         "active"
	updated_at:     "2027-01-02T07:45:00-05:00"
	repos: [
		{
			path:            "src/example-control-plane"
			remote:          "example-org/example-control-plane"
			role:            "control-plane"
			mcp_allowlisted: "true" // MUST FAIL: must be bool, not string
		},
	]
}
