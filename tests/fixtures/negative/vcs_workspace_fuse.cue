package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_vcs_fuse_workspace: observerkernel.#VcsBoundary & {
	sourceOfTruth:   "git_github"
	syncDirection:   "one_way_git_to_drive"
	gitTracked:      ["kernel/"]
	privateOnly:     []
	driveOnly:       ["brains/gemini/"]
	neverInGit:      ["Private Case Files/"]
	codeWorkspaceFs: "rclone_fuse" // MUST FAIL: must be local_posix
}
