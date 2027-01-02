// External Observer Adaptive Feedback Controller — Canonical Machine-Readable Brain Ledger Schema
// Toolchain target: cue edge (cuelang.org/go@v0.19.0-0.dev.0.20261225232148-95018159ac01, language v0.19.0)
// Version: 1.2.0-edge
// SemConv Alignment: Attribute keys mirror OTel Weaver V2 SemConv registry (semconv/model/brain_ledger.yaml)
package observerkernel

import "time"

#BrainCategory: "engineering" | "business" | "health" | "personal" | "research" | "unrelated"

#BrainStatus: "active" | "handoff" | "blocked" | "done" | "archived"

#BrainTarget: "none" | "agy" | "gemini" | "kernel" | "both"

#BrainRel: "continues" | "depends_on" | "implements" | "supersedes" | "relates_to"

#BrainRef: {
	uri:  string & =~"^brain://(gemini|agy|host|kernel)/[A-Za-z0-9._/:-]+$"
	rel:  #BrainRel
	note: string
}

// Optional routing metadata for brains/kernel/threads/*.json -> go-github conversation-centric pipeline
#GitHubConversationTarget: {
	repo:      string & =~"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$"
	kind:      "discussion" | "issue" | "rfc"
	category?: string
	labels?:   [...string]
	issueNum?: int & >0
}

// Canonical application/json ledger entry stored in:
//   - /brains/gemini/threads/<thread_id>--<slug>/{summary|handoff|artifact}_<YYYYMMDD-HHMM>.json
//   - /brains/kernel/threads/<thread_id>--<slug>/{summary|handoff|artifact}_<YYYYMMDD-HHMM>.json
//   - /brains/agy/threads/<thread_id>--<slug>/{summary|handoff|artifact}_<YYYYMMDD-HHMM>.json
#BrainLedgerEntry: {
	schema_version: "brain.v1"
	brain:          #BrainNamespace
	thread_id?:     string
	slug:           string & =~"^[a-z0-9]+(-[a-z0-9]+)*$"
	title:          string
	project:        string & =~"^[a-z0-9]+(-[a-z0-9]+)*$"
	category:       #BrainCategory
	status:         #BrainStatus
	updated_at:     time.Time // RFC3339 timestamp with timezone offset
	target_brain:   #BrainTarget
	refs:           [...#BrainRef]
	artifacts:      [...string]

	// Structured body (replaces ad-hoc Markdown scraping; rendered to .md on demand via Weaver Jinja2)
	body: {
		context_and_goal:      string
		decisions_and_outputs: [...string]
		next_actions:          [...string]
	}

	// Optional SemConv-aligned telemetry/governance attributes
	semconv_attrs?: {
		"brain.namespace":   brain
		"brain.project":     project
		"observer.domain"?:  string
		"cue.contract_rev"?: string
		[string]:            string | int | float | bool
	}

	// Optional go-github conversation-centric pipeline routing (primarily for brain == "kernel")
	github?: #GitHubConversationTarget
}

// On-demand Markdown export request (invoked via cue.v1.RenderMarkdown or `observerd render-md`)
#MarkdownRenderRequest: {
	input_json_paths: [...string]
	weaver_template:  *"templates/brain_ledger_v1.md.j2" | "templates/github_discussion.md.j2" | "templates/notebook_digest.md.j2" | string
	semconv_registry: string
	output_path:      string & =~"\\.md$"
	redact_keys:      #DefaultRedactedKeys
	max_sources?:     int & <=300
}

// Shared kernel-brain cross-agent bus turn primitives (Pattern 1: append-only /brains/kernel/threads/)
#BrainAuthor: "gemini" | "agy" | "host" | "human"

#TurnKind: "proposal" | "review" | "rebuttal" | "decision" | "summary"

#ReviewVerdict: "approve" | "converged" | "needs_revision" | "block" | "abstain"

#AlignedVerdict: "approve" | "converged"

// Collision-free immutable turn filename inside /brains/kernel/threads/<topic_id>--<slug>/
// Supports 4-digit HHMM (legacy/compat) and 6-digit HHMMSS with optional short collision suffix.
#KernelBusFilename: string & =~"^artifact_[0-9]{8}-[0-9]{4}([0-9]{2})?_(gemini|agy|host|human)_(proposal|review|rebuttal|decision|summary)(_[a-z0-9-]+)?\\.json$"

// Strict refinement over #BrainLedgerEntry storing turn metadata in semconv_attrs for 100% brain.v1 compatibility.
#CrossBrainTurn: #BrainLedgerEntry & {
	schema_version: "brain.v1"
	brain:          "kernel"
	thread_id:      string & =~"^[A-Za-z0-9_-]{4,128}$"
	artifacts:      [#KernelBusFilename, ...string]
	semconv_attrs: {
		"brain.namespace":                        "kernel"
		"brain.author":                           #BrainAuthor
		"review.turn_kind":                       #TurnKind
		"review.verdict":                         #ReviewVerdict
		"review.round":                           int & >=1 & <=2  // Hard BIBO damping bound: max 2 automated ping-pong rounds
		"review.cycle":                           *1 | (int & >=1) // Incremented only after a human decision closes the prior cycle
		"review.previous_cycle_closed_by_human"?: bool
		"agy.surface"?:                           #AgySurface
		"contract.digest"?:                       string & =~"^[0-9a-f]{64}$"
		[string]:                                 string | int | float | bool
	}
	if semconv_attrs["brain.author"] == "agy" {
		semconv_attrs: "agy.surface": #AgySurface
	}
	if semconv_attrs["review.cycle"] > 1 {
		refs: [_, ...]
		semconv_attrs: "review.previous_cycle_closed_by_human"!: true
	}
}

// Convergence & human arbiter gate preventing inter-agent oscillation.
// Treats any combination of #AlignedVerdict ("approve" | "converged") from both brains as aligned.
#ConvergenceGate: {
	topic_id:                        string & =~"^[A-Za-z0-9_-]{4,128}$"
	round:                           int & >=1 & <=2
	cycle:                           *1 | (int & >=1)
	previous_cycle_closed_by_human?: bool
	gemini_verdict:                  #ReviewVerdict
	agy_verdict:                     #ReviewVerdict
	verdicts_aligned:                bool
	status:                          #BrainStatus
	target_brain:                    #BrainTarget
	requires_human_arbiter:          bool

	// New cycles require an explicit human arbiter decision closing the previous cycle.
	if cycle > 1 {
		previous_cycle_closed_by_human!: true
	}

	if (gemini_verdict == "approve" || gemini_verdict == "converged") && (agy_verdict == "approve" || agy_verdict == "converged") {
		verdicts_aligned:       true
		requires_human_arbiter: true // Human still confirms Git PR / external mutation
	}

	// Hard damping: if brains have not both reached #AlignedVerdict at round 2, halt automated ping-pong and escalate.
	if round == 2 && !((gemini_verdict == "approve" || gemini_verdict == "converged") && (agy_verdict == "approve" || agy_verdict == "converged")) {
		verdicts_aligned:       false
		status:                 "blocked"
		target_brain:           "none"
		requires_human_arbiter: true
	}
}

// Single-writer isolation and transport seam policy for the shared kernel discussion bus.
#KernelBusAppendPolicy: {
	shared_append_only_dir: "/External Observer Adaptive Feedback Controller/brains/kernel/threads"
	single_writer_dirs: {
		gemini: "/External Observer Adaptive Feedback Controller/brains/gemini/threads"
		agy:    "/External Observer Adaptive Feedback Controller/brains/agy/threads"
	}
	overwrite_peer_files:    false
	mutate_kernel_mirror:    false
	flat_thread_folders:     true
	one_thread_per_project:  true // 1:1 shared_brain_uri per active project/subproject; cross-link via refs
	require_kernel_bus_name: true // New turns must match #KernelBusFilename
	host_agy_transport:      "rate_limited_rclone_copy"
	cloud_agy_transport:     *"gdrive_cli" | "rate_limited_rclone_copy"
	gemini_transport:        "google_drive_api_json"
	canonical_mime:          "application/json"
}
