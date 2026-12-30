// External Observer Adaptive Feedback Controller — Canonical Machine-Readable Brain Ledger Schema
// Toolchain target: cue edge (cuelang.org/go@master, language v0.19.0)
// Version: 1.1.0-edge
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
