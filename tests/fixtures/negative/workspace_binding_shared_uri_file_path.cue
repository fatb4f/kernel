package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_shared_uri_file_path: observerkernel.#WorkspaceBinding & {
	schema_version:   "brain.workspace.v1"
	project:          "example-project"
	title:            "File Path Shared URI Fixture"
	category:         "engineering"
	status:           "active"
	updated_at:       "2027-01-01T15:31:00-05:00"
	shared_brain_uri: "brain://kernel/c_example0002/artifact_20270101-124026_agy_proposal.json" // MUST FAIL: thread-root URI only
	repos:            []
}
