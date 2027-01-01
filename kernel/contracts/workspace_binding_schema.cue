// External Observer Adaptive Feedback Controller — Workspace Binding & Sessionizer Topology Schema
// Toolchain target: cue edge (cuelang.org/go@master, language v0.19.0)
// Version: 1.1.0-edge
// SemConv Alignment: brain.schema_version ("brain.workspace.v1", "brain.workspace_manifest.v1"), agy.surface
package observerkernel

import "time"

// Surface from which an Antigravity (agy) agent interaction originates.
#AgySurface: "cli" | "ide" | "desktop" | "web" | "cloud"

// Extended ref relation allowing existing Drive project_index.json "tracks" records without mutating #BrainRel.
#WorkspaceRefRel: #BrainRel | "tracks"

#WorkspaceRef: {
	uri:  string & =~"^brain://(gemini|agy|host|kernel)/[A-Za-z0-9._/:-]+$"
	rel:  #WorkspaceRefRel
	note: string
}

// Local POSIX Git repository bound logically to an External Observer project.
// Allows src/<repo> and ~/src/<repo>; rejects absolute home paths and physical umbrella paths.
#RepoBinding: {
	path:            string & =~"^(~/)?src/[A-Za-z0-9._-]+(/[A-Za-z0-9._-]+)*$"
	remote:          string & =~"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$"
	role:            string & =~"^[a-z0-9]+(-[a-z0-9]+)*$"
	id?:             string & =~"^[a-z0-9]+([._-][a-z0-9]+)*$"
	default_branch?: string & =~"^[A-Za-z0-9._/-]+$"
}

// Canonical WezTerm/Neovim/MCP sessionizer topology preserving local POSIX Git roots and FUSE isolation.
#SessionizerTopology: {
	repo_root_base:             "~/src"
	ledger_stage_root:          *"~/.local/share/external-observer/ledger" | "~/work/external-observer/ledger"
	symlink_repos:              false
	workspace_prefix:           "obs:"
	bindings_overlay_path:      *"~/.config/workspace-bindings.json" | string & =~"^~/\\.config/[A-Za-z0-9._-]+\\.json$"
	managed_by_dotfiles_deploy: false
	term_git_mcp_observer_mode: "fail_closed"
	code_workspace_fs:          "local_posix"
	hot_path_touches_mount:     false
}

// Canonical project-to-repo/shared-brain binding record stored at /projects/<slug>/project_index.json.
#WorkspaceBinding: {
	schema_version:    "brain.workspace.v1"
	project:           string & =~"^[a-z0-9]+(-[a-z0-9]+)*$"
	title:             string
	category:          #BrainCategory
	status:            #BrainStatus
	created_at?:       time.Time
	updated_at:        time.Time
	shared_brain_uri?: string & =~"^brain://kernel/[A-Za-z0-9._/:-]+$"
	repos:             *[] | [...#RepoBinding]
	layout_note?:      string
	artifacts?:        [...string]
	topology?:         #SessionizerTopology
	surfaces?:         [...#AgySurface]
	refs?:             [...#WorkspaceRef]

	// Optional SemConv-aligned governance attributes
	semconv_attrs?: {
		"brain.namespace":   *"kernel" | #BrainNamespace
		"brain.project":     project
		"agy.surface"?:      #AgySurface
		"cue.contract_rev"?: string
		[string]:            string | int | float | bool
	}
}

// Local runtime overlay manifest consumed by WezTerm workspace.projects.v4 (~/.config/workspace-bindings.json).
#WorkspaceBindingsManifest: {
	schema_version: "brain.workspace_manifest.v1"
	updated_at:     time.Time
	topology:       #SessionizerTopology
	bindings:       [...#WorkspaceBinding]
}
