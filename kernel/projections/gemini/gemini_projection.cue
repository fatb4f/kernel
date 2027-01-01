// External Observer Adaptive Feedback Controller — Gemini Customize, Labs & Notebooks Projection
// Instantiates observerkernel.#ObserverKernel (v1.1.0-edge) for the cloud outer-observer & Customize/Labs plane.
// Toolchain target: cue edge (cuelang.org/go@master)
// References:
//   - kernel/contracts/kernel_contract.cue
//   - kernel/contracts/daemon_consolidation_contract.cue
//   - /External Observer Adaptive Feedback Controller/brains/references/gemini-notebooks-labs-customize-summary.md
package gemini

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

#GeminiSkillSpec: {
	name:           string
	status:         "active" | "planned"
	bundleFormat:   "skill_md" | "folder" | "zip_max_100mb"
	invocation:     [...("/" | "@" | "auto")]
	stackable:      true
	actuationScope: "gdrive_ledger_only" | "readonly_review"
	purpose:        string
}

#GeminiConnectorSpec: {
	id:           string
	kind:         "google_workspace" | "third_party_app" | "custom_remote_mcp"
	endpoint?:    string & =~"^https://"
	auth:         "google_oauth" | "oauth2" | "none"
	readOnly:     bool
	exposureRule: string
}

#GeminiLabsFeature: {
	name:         string
	lifecycle:    "experimental_rotating" | "graduated_to_skills"
	surface:      "web_tools_menu"
	kernelRole:   "ephemeral_visual_lens" | "retired"
	durableState: false
	notes:        string
}

#GeminiNotebookDomainPack: {
	notebookName:  string
	domainId:      string
	groundingMode: "strict_source_standalone" | "hybrid_gemini_app"
	maxSources:    int & <=300
	containsChats: bool
	shareable:     bool
	if containsChats == true {
		shareable: false
	}
	rollingDigests: [...string]
	studioOutputs:  [...("mind_map" | "audio_overview" | "video_overview" | "slide_deck" | "infographic" | "quiz" | "flashcards")]
}

gemini_customize_labs_projection: observerkernel.#ObserverKernel & {
	domainName: "gemini-customize-labs-observer"

	// 1. Emitters (Read-only cloud-synced digests & remote MCP status reads)
	emitters: [
		{
			id:           "gdrive-brain-ledger"
			domain:       "gemini-customize-labs-observer"
			kind:         "documented_api"
			ownership:    "internal_controlled"
			signals:      ["logs"]
			schemaSource: "brain.v1 (application/json)"
			readOnly:     false // append-only JSON to brains/gemini/threads & brains/kernel/threads; brains/agy strictly read-only
		},
		{
			id:           "observerd-mcp-ro"
			domain:       "gemini-customize-labs-observer"
			kind:         "documented_api"
			ownership:    "internal_controlled"
			signals:      ["metrics", "logs", "traces"]
			schemaSource: "mcp-streamable-http-readonly"
			readOnly:     true
		},
		{
			id:           "gemini-notebook-corpus"
			domain:       "gemini-customize-labs-observer"
			kind:         "documented_api"
			ownership:    "external_uncontrolled"
			signals:      ["logs"]
			schemaSource: "notebooklm-sources-v1"
			readOnly:     true
		},
	]

	// 2. Telemetry Plane (inherits host observerd redaction & zero-raw-prompt invariants)
	telemetry: {
		engine:              "otel-weaver-v2"
		liveCheckShadow:     true
		zeroGainAuditor:     true
		captureRawPrompts:   false
		quarantineDropAttr:  "agy.synthetic.hypothesis"
		antiRecursionSource: "weaver.live_check"
		registryPaths: [
			"$XDG_CONFIG_HOME/telemetryd/registry/gemini_mcp",
			"$XDG_CONFIG_HOME/telemetryd/registry/brain",
		]
		rules: [
			{
				id:                 "gemini.mcp.readonly_only"
				origin:             "authored"
				mode:               "enforce"
				namespace:          "gemini.mcp"
				antiRecursionGuard: "telemetry.source != \"weaver.live_check\""
				promotedBy:         "gemini_projection.cue"
			},
			{
				id:                 "gemini.notebook.source_cap_guard"
				origin:             "authored"
				mode:               "enforce"
				namespace:          "gemini.notebook"
				antiRecursionGuard: "telemetry.source != \"weaver.live_check\""
				promotedBy:         "gemini_projection.cue"
			},
			{
				id:                 "gemini.ledger.json_canonical_only"
				origin:             "authored"
				mode:               "enforce"
				namespace:          "brain.ledger"
				antiRecursionGuard: "telemetry.source != \"weaver.live_check\""
				promotedBy:         "gemini_projection.cue"
			},
		]
		hypotheses: [
			{
				id:          "hyp-gemini-mcp-write-denied"
				ruleId:      "gemini.mcp.readonly_only"
				expectation: "must_fire"
				payload: {
					"mcp.method":    "tools/call"
					"mcp.tool.kind": "mutate"
				}
			},
		]
	}

	// 3. Event Bus (Checkpointed async handoffs via Drive + optional Tailscale MCP read)
	eventBus: {
		engine:            "nats_jetstream"
		topology:          "edge_leaf_to_hub"
		appendOnlyIngress: true
		replayEnabled:     true
		liveCloudMirror:   false
		traceIdRequired:   true
	}

	// 4. Materialized Store (Drive ledger as durable outer store; DuckDB compiles rolling digests)
	store: {
		acidEngine:        "sqlite_litestream"
		biEngine:          "duckdb"
		idempotencyKeyReq: true
		traceIdCorrelated: true
	}

	// 5. Enforcement Split (Cloud Gemini NEVER actuates host directly)
	enforcement: {
		externalEmitters: {
			mode:           "append_only_eventual_reconciliation"
			exceptionQueue: "daily_exception_queue"
			hotPathLLM:     false
		}
		internalCommands: {
			mode:                "strict_pre_commit_cue_acid"
			requireCueVerdict:   true
			requireHumanConfirm: true
		}
	}

	// 6. Inner Watchdog Loop (Delegated to host observerd; cloud has zero inner-loop authority)
	innerLoop: {
		runtime:        "rust"
		isolatedDomain: true
		selfObserving:  true
		zeroUI:         true
		zeroLLM:        true
		bridge: {
			channel:       "edge"
			transport:     "stdio"
			evalTimeoutMs: 150
			failClosed:    true
		}
		probes: ["otlp_canary", "live_check_drift", "heartbeat"]
		hysteresis: {
			cooldownSeconds: 15
			maxRespawns:     2
		}
	}

	// 7. Supervisory A2UI 1.0 Loop (Read-only MCP queries; handoffs require host confirmation)
	supervisory: {
		protocolVersion:    "1.0"
		hotPathLLM:         false
		statelessPresenter: true
		metaTelemetry:      true
		rpcs: [
			{
				name:    "observerd.mcp.get_rolling_digest"
				kind:    "observe_readonly"
				target:  "observerd-mcp-ro"
				confirm: false
			},
			{
				name:    "observerd.mcp.get_shadow_gate_status"
				kind:    "observe_readonly"
				target:  "observerd-mcp-ro"
				confirm: false
			},
			{
				name:    "observerd.mcp.get_quota_and_attention"
				kind:    "observe_readonly"
				target:  "observerd-mcp-ro"
				confirm: false
			},
			{
				name:    "observerd.mcp.request_md_export"
				kind:    "observe_readonly"
				target:  "observerd-weaver"
				confirm: false
			},
			{
				name:    "ledger.handoff.propose_to_agy"
				kind:    "control_gated"
				target:  "brains/gemini/threads/handoff_*.json"
				confirm: true
			},
			{
				name:    "ledger.kernel_discussion.sync"
				kind:    "control_gated"
				target:  "brains/kernel/threads/{artifact,summary}_*.json"
				confirm: true
			},
		]
	}

	// 8. Outer Semantic Observer (Gemini Notebooks consume Jinja2-rendered .md digests, not raw .json)
	outerObserver: {
		platform:         "gemini_notebook"
		actuationAllowed: false
		refreshModel:     "checkpointed_micro_batch"
		maxSources:       300
		ledgerRoot:       "/External Observer Adaptive Feedback Controller"
		rollingDigests: [
			"/External Observer Adaptive Feedback Controller/kernel/contracts/kernel_contract.cue",
			"/External Observer Adaptive Feedback Controller/kernel/contracts/daemon_consolidation_contract.cue",
			"/External Observer Adaptive Feedback Controller/kernel/contracts/brain_ledger_schema.cue",
			"/External Observer Adaptive Feedback Controller/kernel/contracts/workspace_binding_schema.cue",
			"/External Observer Adaptive Feedback Controller/kernel/projections/host/host_projection.cue",
			"/External Observer Adaptive Feedback Controller/kernel/projections/gemini/gemini_projection.cue",
			"/External Observer Adaptive Feedback Controller/brains/agy/digests/rolling_digest_latest.md",
			"/External Observer Adaptive Feedback Controller/brains/kernel/digests/rolling_digest_latest.md",
			"/External Observer Adaptive Feedback Controller/brains/host/digests/telemetry_digest_latest.md",
		]
		outputs: [
			"mind_map",
			"drift_review",
			"candidate_hypothesis",
			"handoff_proposal",
		]
	}

	// 9. VCS Boundary, Canonical JSON Ledger & Gemara Policy
	vcsBoundary: {
		sourceOfTruth: "git_github"
		syncDirection: "one_way_git_to_drive"
		gitTracked: [
			"kernel/contracts/",
			"kernel/specs/",
			"kernel/projections/gemini/",
			"skills/",
		]
		privateOnly: []
		driveOnly: [
			"brains/gemini/",
			"brains/kernel/",
			"brains/references/",
		]
		neverInGit:      ["projects/"]
		codeWorkspaceFs: "local_posix"
		brainAccessMode: "systemd_path_rclone_copy"
	}

	ledgerFormat: {
		canonicalMime:       "application/json"
		canonicalExtension:  ".json"
		schemaSource:        "otel_semconv_weaver_cue_hybrid"
		markdownRendering:   "on_demand_weaver_jinja2_cue"
		notebookDigestExt:   ".md"
		kernelDiscussionDir: "/External Observer Adaptive Feedback Controller/brains/kernel/threads"
		githubPipeline:      "go_github_conversation_centric"
		mutateKernelOnSync:  false
	}

	gemaraProjection: {
		enabled:        false // Raw brain.v1 conversation threads stay outside Gemara GRC logs
		hotPathAllowed: false
	}
}

// Concrete Gemini Customize, Labs & Notebooks Product Catalog
#GeminiCustomizeLabsCatalog: {
	customize: {
		maxActiveSkills: int & <=100
		skills:          [...#GeminiSkillSpec]
		connectors:      [...#GeminiConnectorSpec]
		plugins: {
			surface: string
			policy:  string
		}
	}
	labs:      [...#GeminiLabsFeature]
	notebooks: [...#GeminiNotebookDomainPack]
}

gemini_customize_labs_catalog: #GeminiCustomizeLabsCatalog & {
	customize: {
		maxActiveSkills: 100
		skills: [
			{
				name:           "brain-ledger"
				status:         "active"
				bundleFormat:   "skill_md"
				invocation:     ["/", "@", "auto"]
				stackable:      true
				actuationScope: "gdrive_ledger_only"
				purpose:        "Sync Gemini threads, ingest browser inbox, cross-reference agy/host/kernel/projections, and emit agy handoffs."
			},
			{
				name:           "kernel-contract-reviewer"
				status:         "planned"
				bundleFormat:   "folder"
				invocation:     ["/", "@"]
				stackable:      true
				actuationScope: "readonly_review"
				purpose:        "Audit proposed CUE rules, projections, or plugin changes against kernel_contract.cue and #ShadowPromotionGate invariants."
			},
			{
				name:           "notebook-digest-curator"
				status:         "planned"
				bundleFormat:   "skill_md"
				invocation:     ["/", "@"]
				stackable:      true
				actuationScope: "gdrive_ledger_only"
				purpose:        "Refresh bounded rolling Drive digests in domain Notebooks, run drift reviews, and draft candidate #SyntheticHypothesis tests."
			},
			{
				name:           "domain-projector"
				status:         "planned"
				bundleFormat:   "folder"
				invocation:     ["/"]
				stackable:      true
				actuationScope: "gdrive_ledger_only"
				purpose:        "Scaffold new kernel/projections/<domain>/ CUE contracts and blueprints (e.g. hospitality-ops-example, android-edge, case-ledger-example)."
			},
		]
		connectors: [
			{
				id:           "google-workspace"
				kind:         "google_workspace"
				auth:         "google_oauth"
				readOnly:     false
				exposureRule: "Drive/Docs/Gmail/Calendar access; brains/agy remains strictly read-only by skill invariant."
			},
			{
				id:           "observerd-mcp-ro"
				kind:         "custom_remote_mcp"
				endpoint:     "https://observerd-ro.example.ts.net/mcp" // Replace with your Tailscale Funnel / reverse-proxy URL
				auth:         "oauth2"
				readOnly:     true
				exposureRule: "Strictly read-only Streamable HTTP MCP (digests, soak metrics, quota headroom, blocked panes); zero mutation tools."
			},
		]
		plugins: {
			surface: "Customize -> Discover"
			policy:  "Advisory & Workspace bundles only; never grant direct host execution."
		}
	}

	labs: [
		{
			name:         "Visual Layout"
			lifecycle:    "experimental_rotating"
			surface:      "web_tools_menu"
			kernelRole:   "ephemeral_visual_lens"
			durableState: false
			notes:        "Use for ad-hoc visual synthesis of comparisons or drift reports; persist durable outputs to Drive ledger."
		},
		{
			name:         "Dynamic View"
			lifecycle:    "experimental_rotating"
			surface:      "web_tools_menu"
			kernelRole:   "ephemeral_visual_lens"
			durableState: false
			notes:        "Use for interactive visual exploration in browser sessions; never rely on Labs UI as canonical storage."
		},
		{
			name:         "Opal & Gems made by Labs"
			lifecycle:    "graduated_to_skills"
			surface:      "web_tools_menu"
			kernelRole:   "retired"
			durableState: false
			notes:        "Retired 2026-11-17; migrated into Customize -> Skills (legacy prompts archived in My Drive > Opal)."
		},
	]

	notebooks: [
		{
			notebookName:  "External Observer Kernel — Host Projection"
			domainId:      "host-workstation-observer"
			groundingMode: "strict_source_standalone"
			maxSources:    300
			containsChats: false
			shareable:     true
			rollingDigests: [
				"kernel/specs/kernel_blueprint.md",
				"kernel/specs/daemon_consolidation_blueprint.md",
				"kernel/projections/host/host_projection_blueprint.md",
				"kernel/projections/gemini/gemini_projection_blueprint.md",
				"kernel/projections/host/workstation_blueprint.md",
				"brains/agy/digests/rolling_digest_latest.md",
				"brains/host/digests/telemetry_digest_latest.md",
			]
			studioOutputs: ["mind_map", "audio_overview", "video_overview", "slide_deck", "quiz"]
		},
	]
}
