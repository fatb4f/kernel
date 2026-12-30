package positive

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

valid_brain_ledger_entry: observerkernel.#BrainLedgerEntry & {
	schema_version: "brain.v1"
	brain:          "kernel"
	thread_id:      "c_example0001"
	slug:           "kernel-v110-ledger-check"
	title:          "Canonical JSON Brain Ledger Fixture"
	project:        "kernel"
	category:       "engineering"
	status:         "handoff"
	updated_at:     "2026-12-29T19:00:00-05:00"
	target_brain:   "agy"
	refs: [
		{
			uri:  "brain://host/plant_contract.cue"
			rel:  "implements"
			note: "Host plant contract aligned to v1.1.0-edge"
		},
	]
	artifacts: ["handoff_20261229-1900.json"]
	body: {
		context_and_goal:      "Validate canonical JSON ledger entries against CUE and brain.* SemConv."
		decisions_and_outputs: ["Store thread snapshots as raw application/json."]
		next_actions:          ["Render rolling digests via Weaver Jinja2 in Phase 2."]
	}
	semconv_attrs: {
		"brain.namespace":  "kernel"
		"brain.project":    "kernel"
		"observer.domain":  "personal-brain-ledger"
		"cue.contract_rev": "1.1.0-edge"
	}
	github: {
		repo:     "fatb4f/kernel"
		kind:     "discussion"
		category: "Architecture"
		labels:   ["kernel", "v1.1.0"]
	}
}

valid_markdown_render_request: observerkernel.#MarkdownRenderRequest & {
	input_json_paths: ["brains/kernel/threads/c_example0001--kernel-v110-ledger-check/summary_20261229-1900.json"]
	weaver_template:  "templates/notebook_digest.md.j2"
	semconv_registry: "semconv/"
	output_path:      "brains/kernel/digests/rolling_digest_latest.md"
	max_sources:      100
}
