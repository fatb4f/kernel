// External Observer Adaptive Feedback Controller — Host Workstation Projection
// Instantiates observerkernel.#ObserverKernel (v1.1.0-edge) for the local Linux/systemd + AGY host plant.
// Toolchain target: cue edge (cuelang.org/go@master)
// References:
//   - kernel/projections/host/plant_contract.cue
//   - kernel/projections/host/workstation_blueprint.md
//   - kernel/contracts/kernel_contract.cue
package host

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

host_projection: observerkernel.#ObserverKernel & {
	domainName: "host-workstation-observer"

	// 1. Host Emitters (internal controlled plant & local toolchain producers)
	emitters: [
		{
			id:           "agy-server"
			domain:       "host-workstation-observer"
			kind:         "otlp_native"
			ownership:    "internal_controlled"
			signals:      ["traces", "metrics", "logs"]
			weaverGroup:  "agy.server"
			schemaSource: "brain://host/plant_contract.cue"
			readOnly:     false
		},
		{
			id:           "agy-cli-panes"
			domain:       "host-workstation-observer"
			kind:         "otlp_native"
			ownership:    "internal_controlled"
			signals:      ["traces", "logs"]
			weaverGroup:  "agy.cli"
			schemaSource: "brain://host/plant_contract.cue"
			readOnly:     false
		},
		{
			id:           "agy-admin-go-git"
			domain:       "host-workstation-observer"
			kind:         "otlp_native"
			ownership:    "internal_controlled"
			signals:      ["traces", "metrics"]
			weaverGroup:  "agy.admin.git"
			schemaSource: "go-git-otel"
			readOnly:     false
		},
		{
			id:           "agy-admin-go-github"
			domain:       "host-workstation-observer"
			kind:         "documented_api"
			ownership:    "external_uncontrolled"
			signals:      ["traces", "metrics"]
			weaverGroup:  "agy.admin.github"
			schemaSource: "go-github-otel"
			readOnly:     true
		},
		{
			id:           "agy-admin-gh-cli"
			domain:       "host-workstation-observer"
			kind:         "black_box_capture"
			ownership:    "internal_controlled"
			signals:      ["traces", "logs"]
			weaverGroup:  "agy.admin.gh"
			schemaSource: "go-gh-telemetry"
			readOnly:     false
		},
		{
			id:           "agy-cue-bridge-telemetry"
			domain:       "host-workstation-observer"
			kind:         "otlp_native"
			ownership:    "internal_controlled"
			signals:      ["traces", "metrics"]
			weaverGroup:  "agy.cue.bridge"
			schemaSource: "cue-go-api-telemetry"
			readOnly:     false
		},
		{
			id:           "weaver-live-check-meta"
			domain:       "host-workstation-observer"
			kind:         "otlp_native"
			ownership:    "internal_controlled"
			signals:      ["traces", "metrics", "logs"]
			weaverGroup:  "weaver.meta"
			schemaSource: "weaver-telemetry"
			readOnly:     true
		},
		{
			id:           "wezterm-osc7501"
			domain:       "host-workstation-observer"
			kind:         "black_box_capture"
			ownership:    "internal_controlled"
			signals:      ["logs"]
			weaverGroup:  "host.wezterm"
			schemaSource: "$XDG_RUNTIME_DIR/wezterm-attention.json"
			readOnly:     true
		},
		{
			id:           "nvim-rpc-listener"
			domain:       "host-workstation-observer"
			kind:         "black_box_capture"
			ownership:    "internal_controlled"
			signals:      ["logs"]
			weaverGroup:  "host.nvim"
			schemaSource: "nvim --listen"
			readOnly:     false
		},
	]

	// 2. Telemetry Plane (telemetryd + OTel Weaver V2)
	telemetry: {
		engine:              "otel-weaver-v2"
		liveCheckShadow:     true
		zeroGainAuditor:     true
		captureRawPrompts:   false
		quarantineDropAttr:  "agy.synthetic.hypothesis"
		antiRecursionSource: "weaver.live_check"
		registryPaths: [
			"$XDG_CONFIG_HOME/telemetryd/registry/agy",
			"$XDG_CONFIG_HOME/telemetryd/registry/host",
			"$XDG_CONFIG_HOME/telemetryd/registry/a2ui",
			"$XDG_CONFIG_HOME/telemetryd/registry/brain",
		]
		rules: [
			{
				id:                 "host.worker.max_turns"
				origin:             "authored"
				mode:               "enforce"
				namespace:          "agy.cli"
				antiRecursionGuard: "telemetry.source != \"weaver.live_check\""
				promotedBy:         "plant_contract.cue"
			},
			{
				id:                 "host.cue_bridge.timeout_ceiling"
				origin:             "authored"
				mode:               "enforce"
				namespace:          "agy.cue.bridge"
				antiRecursionGuard: "telemetry.source != \"weaver.live_check\""
				promotedBy:         "plant_contract.cue"
			},
			{
				id:                 "host.prompt.redaction_guard"
				origin:             "authored"
				mode:               "enforce"
				namespace:          "agy.server"
				antiRecursionGuard: "telemetry.source != \"weaver.live_check\""
				promotedBy:         "plant_contract.cue"
			},
			{
				id:                 "host.context.compaction_drift"
				origin:             "seeded"
				mode:               "shadow"
				namespace:          "agy.cli"
				antiRecursionGuard: "telemetry.source != \"weaver.live_check\""
			},
		]
		hypotheses: [
			{
				id:          "hyp-host-max-turns-breach"
				ruleId:      "host.worker.max_turns"
				expectation: "must_fire"
				payload: {
					"agy.worker.turns": 26
					"agy.worker.limit": 25
				}
			},
			{
				id:          "hyp-host-cue-latency-breach"
				ruleId:      "host.cue_bridge.timeout_ceiling"
				expectation: "must_fire"
				payload: {
					"cue.eval.duration_ms": 180
					"cue.eval.limit_ms":    150
				}
			},
			{
				id:          "hyp-host-prompt-redaction-ok"
				ruleId:      "host.prompt.redaction_guard"
				expectation: "must_ignore"
				payload: {
					"gen_ai.system":       "agy"
					"capture_raw_prompts": false
				}
			},
		]
	}

	// 3. Event Bus (Local NATS JetStream Leaf)
	eventBus: {
		engine:            "nats_jetstream"
		topology:          "edge_leaf_to_hub"
		appendOnlyIngress: true
		replayEnabled:     true
		liveCloudMirror:   false
		traceIdRequired:   true
	}

	// 4. Materialized Store (Local ACID SQLite + Litestream + DuckDB BI/Digest)
	store: {
		acidEngine:        "sqlite_litestream"
		biEngine:          "duckdb"
		idempotencyKeyReq: true
		traceIdCorrelated: true
	}

	// 5. Enforcement Split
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

	// 6. Inner Watchdog Loop (Rust observer-controller in app-telemetry.slice)
	innerLoop: {
		runtime:        "rust"
		isolatedDomain: true
		selfObserving:  true
		zeroUI:         true
		zeroLLM:        true
		bridge: {
			channel:       "edge"
			transport:     "stdio" // optional UDS: $XDG_RUNTIME_DIR/agy-cue-bridge.sock (mode 0600)
			evalTimeoutMs: 150
			failClosed:    true
		}
		probes: [
			"otlp_canary",
			"live_check_drift",
			"heartbeat",
			"queue_backpressure",
			"osc7501_blocked_pane",
		]
		hysteresis: {
			cooldownSeconds: 15
			maxRespawns:     2
		}
	}

	// 7. Supervisory A2UI 1.0 Loop (agent-view-server + Fuzzel dmenu)
	supervisory: {
		protocolVersion:    "1.0"
		hotPathLLM:         false
		statelessPresenter: true
		metaTelemetry:      true
		rpcs: [
			{
				name:    "cue.v1.Health"
				kind:    "observe_readonly"
				target:  "agy-cue-bridge"
				confirm: false
			},
			{
				name:    "cue.v1.ExportConfig"
				kind:    "observe_readonly"
				target:  "agy-cue-bridge"
				confirm: false
			},
			{
				name:    "cue.v1.RenderMarkdown"
				kind:    "observe_readonly"
				target:  "observerd-weaver"
				confirm: false
			},
			{
				name:    "cue.v1.VetTransition"
				kind:    "control_gated"
				target:  "agy-cue-bridge"
				confirm: true
			},
			{
				name:    "cue.v1.EvalPromotion"
				kind:    "control_gated"
				target:  "agy-cue-bridge"
				confirm: true
			},
			{
				name:    "host.actuator.jump_blocked_pane"
				kind:    "observe_readonly"
				target:  "wezterm cli"
				confirm: false
			},
			{
				name:    "host.actuator.spawn_project_pair"
				kind:    "control_gated"
				target:  "app2unit"
				confirm: true
			},
			{
				name:    "host.actuator.open_in_nvim"
				kind:    "observe_readonly"
				target:  "nvim --remote"
				confirm: false
			},
		]
	}

	// 8. Outer Semantic Observer (Gemini Notebook over Rolling Drive Digests)
	outerObserver: {
		platform:         "gemini_notebook"
		actuationAllowed: false
		refreshModel:     "checkpointed_micro_batch"
		maxSources:       300
		ledgerRoot:       "/External Observer Adaptive Feedback Controller"
		rollingDigests: [
			"/External Observer Adaptive Feedback Controller/kernel/contracts/kernel_contract.cue",
			"/External Observer Adaptive Feedback Controller/kernel/specs/kernel_blueprint.md",
			"/External Observer Adaptive Feedback Controller/kernel/contracts/brain_ledger_schema.cue",
			"/External Observer Adaptive Feedback Controller/kernel/contracts/workspace_binding_schema.cue",
			"/External Observer Adaptive Feedback Controller/kernel/contracts/relay_contract.cue",
			"/External Observer Adaptive Feedback Controller/kernel/projections/host/host_projection.cue",
			"/External Observer Adaptive Feedback Controller/kernel/projections/host/host_projection_blueprint.md",
			"/External Observer Adaptive Feedback Controller/kernel/projections/host/plant_contract.cue",
			"/External Observer Adaptive Feedback Controller/kernel/projections/host/workstation_blueprint.md",
			"/External Observer Adaptive Feedback Controller/brains/references/awesome-antigravity-plugins-summary.md",
			"/External Observer Adaptive Feedback Controller/brains/references/gemini-notebooks-labs-customize-summary.md",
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
			"cue.mod/module.cue",
			"CONTRACTS.sha256",
			"kernel/contracts/",
			"kernel/specs/",
			"kernel/projections/host/",
			"kernel/projections/gemini/",
			"observerd/",
			"agy-cue-bridge/",
			"semconv/",
			"skills/",
		]
		privateOnly: [
			"kernel/projections/hospitality-ops-example/",
			"kernel/projections/case-ledger-example/",
		]
		driveOnly: [
			"brains/agy/",
			"brains/gemini/",
			"brains/kernel/",
			"brains/host/digests/telemetry_digest_latest.md",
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
		enabled:        false // Personal host inner loop uses Weaver + CUE natively; CI validates Layer 3 policy
		hotPathAllowed: false
	}
}

// Host Runtime Binding Metadata (non-kernel systemd & actuator topology)
host_runtime_bindings: {
	systemd_slices: {
		"app-agy-server.slice": {
			service:  "agy-server.service"
			mem_high: "4G"
			mem_max:  "6G"
			bind:     "127.0.0.1:4400"
			otlp:     "127.0.0.1:4318"
		}
		"app-agy-cli.slice": {
			scope:    "agy --server"
			mem_max:  "2G"
			osc_7501: true
		}
		"app-nvim.slice": {
			scope:   "nvim --listen"
			mem_max: "2G"
		}
		"app-telemetry.slice": {
			services: [
				"telemetryd.service",
				"observer-controller.service",
				"nats-server.service",
				"agent-view-server.service",
			]
			telemetryd_mem_high: "64M"
			telemetryd_mem_max:  "128M"
			otlp_ingest:         "127.0.0.1:4318"
		}
	}
	actuators: [
		"app2unit",
		"wezterm cli",
		"nvim --remote",
		"agy-server-rpc",
		"fuzzel",
	]
	worker_bounds: {
		max_turns_per_worker: 25
		max_respawns:         2
		require_cue_verdict:  true
	}
}
