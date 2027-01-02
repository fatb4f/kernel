// External Observer Adaptive Feedback Controller — Workspace Binding & Sessionizer Topology Schema
// Toolchain target: cue edge (cuelang.org/go@v0.19.0-0.dev.0.20261225232148-95018159ac01, language v0.19.0)
// Version: 1.2.0-edge
// SemConv Alignment: brain.schema_version ("brain.workspace.v1", "brain.workspace_manifest.v1"), agy.surface, workspace.kind, workspace.tier, brain.parent_project
package observerkernel

import (
	"list"
	"time"
)

// Surface from which an Antigravity (agy) agent interaction originates.
#AgySurface: "cli" | "ide" | "desktop" | "web" | "cloud"

// Two-level Drive workspace classification (max nesting depth 2).
#WorkspaceKind: "project" | "subproject"

// External Observer 3-tier project classification (0=research/case, 1=repo-less engineering, 2=repo-backed control plane).
#ProjectTier: 0 | 1 | 2

// Privacy boundary controlling whether Git repositories may ever be bound to a workspace.
#PrivacyBoundary: "standard" | "drive_only_strict"

// Lowercase kebab-case workspace slug used for project and sub-project identifiers.
#WorkspaceSlug: string & =~"^[a-z0-9]+(-[a-z0-9]+)*$"

// Thread-root-only shared brain URI (no file paths; file-level links belong in refs).
#SharedBrainThreadURI: string & =~"^brain://kernel/[A-Za-z0-9_-]{4,128}$"

// Two-level Drive /projects/ discovery and hygiene policy.
#DriveProjectLayoutPolicy: {
	projects_root:         "/External Observer Adaptive Feedback Controller/projects"
	max_nesting_depth:     2                         // /projects/<project>/ or /projects/<parent_project>/<subproject>/
	parent_requires_index: true
	ignore_without_index:  true
	ignored_dir_prefixes:  ["tmp-", "_"]
	legacy_exceptions:     *[] | [...#WorkspaceSlug] // Per-host/Drive private legacy case exceptions (never hardcode private slugs in public repo)
}

// Extended ref relation allowing existing Drive project_index.json "tracks" records without mutating #BrainRel.
#WorkspaceRefRel: #BrainRel | "tracks"

#WorkspaceRef: {
	uri:  string & =~"^brain://(gemini|agy|host|kernel)/[A-Za-z0-9._/:-]+$"
	rel:  #WorkspaceRefRel
	note: string
}

// Local POSIX Git repository bound logically to an External Observer project.
// Allows src/<repo> and ~/src/<repo>; rejects absolute home paths and physical umbrella paths.
// remote is optional so local-only/private repos validate without forcing private repo names into public schemas.
#RepoBinding: {
	path:             string & =~"^(~/)?src/[A-Za-z0-9._-]+(/[A-Za-z0-9._-]+)*$"
	remote?:          string & =~"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$"
	role:             string & =~"^[a-z0-9]+(-[a-z0-9]+)*$"
	id?:              string & =~"^[a-z0-9]+([._-][a-z0-9]+)*$"
	default_branch?:  string & =~"^[A-Za-z0-9._/-]+$"
	mcp_allowlisted?: *false | bool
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

// Canonical project-to-repo/shared-brain binding record stored at /projects/<slug>/project_index.json
// or /projects/<parent_project>/<subproject>/project_index.json (max depth 2).
#WorkspaceBinding: {
	schema_version:    "brain.workspace.v1"
	workspace_kind:    *"project" | #WorkspaceKind
	project_tier?:     #ProjectTier
	privacy_boundary?: #PrivacyBoundary
	project:           #WorkspaceSlug
	parent_project?:   #WorkspaceSlug
	subprojects?:      [...#WorkspaceSlug]
	title:             string
	category:          #BrainCategory
	status:            #BrainStatus
	created_at?:       time.Time
	updated_at:        time.Time
	shared_brain_uri?: #SharedBrainThreadURI
	repos:             *[] | [...#RepoBinding]
	layout_note?:      string
	artifacts?:        [...string]
	topology?:         #SessionizerTopology
	surfaces?:         [...#AgySurface]
	refs?:             [...#WorkspaceRef]

	// Optional SemConv-aligned governance attributes
	semconv_attrs?: {
		"brain.namespace":       *"kernel" | #BrainNamespace
		"brain.project":         project
		"workspace.kind"?:       workspace_kind
		"workspace.tier"?:       #ProjectTier
		"brain.parent_project"?: #WorkspaceSlug
		"agy.surface"?:          #AgySurface
		"cue.contract_rev"?:     string
		[string]:                string | int | float | bool
	}

	if workspace_kind == "subproject" {
		parent_project: #WorkspaceSlug
		subprojects?:   [] // Max depth 2: subprojects cannot nest further
		semconv_attrs?: {
			"brain.parent_project"?: parent_project
		}
	}
	if workspace_kind == "project" {
		parent_project?: _|_
		semconv_attrs?: {
			"brain.parent_project"?: _|_
		}
	}

	// Tier 2 graduation rule: must bind >=1 local POSIX Git repo and keep .cue authority out of Drive artifacts.
	if project_tier != _|_ {
		semconv_attrs?: {
			"workspace.tier"?: project_tier
		}
		if project_tier == 2 {
			repos:      list.MinItems(1)
			artifacts?: [...(string & !~"\\.cue$")]
		}
	}

	// Strict Drive-only case workspaces can never bind a Git repo.
	if privacy_boundary != _|_ {
		if privacy_boundary == "drive_only_strict" {
			repos: []
		}
	}
}

// Local runtime overlay manifest consumed by WezTerm workspace.projects.v4 (~/.config/workspace-bindings.json).
#WorkspaceBindingsManifest: {
	schema_version: "brain.workspace_manifest.v1"
	updated_at:     time.Time
	topology:       #SessionizerTopology
	bindings:       [...#WorkspaceBinding]
}
