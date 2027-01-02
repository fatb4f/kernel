package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_strict_case_with_repo: observerkernel.#WorkspaceBinding & {
	schema_version:   "brain.workspace.v1"
	workspace_kind:   "project"
	project_tier:     0
	privacy_boundary: "drive_only_strict" // MUST FAIL: cannot bind any Git repository
	project:          "case-ledger-example"
	title:            "Strict Case With Bound Repo Fixture"
	category:         "personal"
	status:           "active"
	updated_at:       "2027-01-01T23:40:00-05:00"
	repos: [
		{
			path: "src/accidental-repo"
			role: "leak"
		},
	]
}
