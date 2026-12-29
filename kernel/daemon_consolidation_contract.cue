// External Observer Adaptive Feedback Controller — Unified Rust Daemon & Multi-Domain Consolidation Contract
// Toolchain target: cue edge (cuelang.org/go@master)
// Version: 1.0.0-edge
// References:
//   - kernel/kernel_contract.cue
//   - projections/host/host_projection.cue
//   - host-brain/plant_contract.cue
package observerkernel

// 1. Canonical Domain Registry (all domains isomorphic to #ObserverKernel)
#DomainKind: "workstation" | "mobile_edge" | "business_ops" | "case_ledger" | "knowledge_mesh"

#DomainSpec: {
	id:                 string
	kind:               #DomainKind
	projectionPath:     string
	status:             "active" | "planned"
	innerLoopOwner:     "observerd" | "hachineo_leaf" | "none"
	outerObserver:      "gemini_notebook"
	actuationBoundary:  "fail_closed_cue" | "human_only" | "readonly_edge_sync"
	primaryEmitters:    [...string]
	upstreamReferences: [...string]
}

#DomainRegistry: {
	domains: [
		{
			id:                "host-workstation-observer"
			kind:              "workstation"
			projectionPath:    "/External Observer Adaptive Feedback Controller/projections/host/"
			status:            "active"
			innerLoopOwner:    "observerd"
			outerObserver:     "gemini_notebook"
			actuationBoundary: "fail_closed_cue"
			primaryEmitters:   ["agy-server", "agy-cli-panes", "agy-admin-otel", "wezterm-osc7501", "nvim-rpc"]
			upstreamReferences: [
				"Ostrakon", "AGY Vitals", "Antigravity Limit Notifier", "ContextRadar",
				"AGY Relay", "Compaction Guard", "outfold", "agy-guard", "CC Safety Net",
				"Env Shield", "Horon", "agy-memory", "AgentMeshMessenger", "Agent Primitives (ap)",
				"Ora", "Neuromancer", "AGY Multi-Session Kit", "antigravity-nix", "agy-hq",
			]
		},
		{
			id:                "android-edge-node"
			kind:              "mobile_edge"
			projectionPath:    "/External Observer Adaptive Feedback Controller/projections/android-edge/"
			status:            "planned"
			innerLoopOwner:    "hachineo_leaf"
			outerObserver:     "gemini_notebook"
			actuationBoundary: "readonly_edge_sync"
			primaryEmitters:   ["hachineo-agy-cli", "termux-local-tools", "android-work-island"]
			upstreamReferences: [
				"chenshi723/hachineo", "Verre", "Multigravity",
			]
		},
		{
			id:                "hospitality-ops-example"
			kind:              "business_ops"
			projectionPath:    "/External Observer Adaptive Feedback Controller/projections/hospitality-ops-example/"
			status:            "planned"
			innerLoopOwner:    "observerd"
			outerObserver:     "gemini_notebook"
			actuationBoundary: "fail_closed_cue"
			primaryEmitters:   ["pos-webhooks", "inventory-feeds", "scheduling-portal", "marketing-analytics"]
			upstreamReferences: [
				"n8n", "Google Workspace Suite", "Daily Work Summary", "SRE Extension",
			]
		},
		{
			id:                "case-ledger-example"
			kind:              "case_ledger"
			projectionPath:    "/External Observer Adaptive Feedback Controller/projections/case-ledger-example/"
			status:            "planned"
			innerLoopOwner:    "none"
			outerObserver:     "gemini_notebook"
			actuationBoundary: "human_only"
			primaryEmitters:   ["gdrive-case-folder", "manual-portal-ocr"]
			upstreamReferences: [
				"NotebookLM via Antigravity", "Antigravity Research Kit", "Google Workspace Suite",
			]
		},
		{
			id:                "personal-brain-ledger"
			kind:              "knowledge_mesh"
			projectionPath:    "/External Observer Adaptive Feedback Controller/kernel/"
			status:            "active"
			innerLoopOwner:    "observerd"
			outerObserver:     "gemini_notebook"
			actuationBoundary: "fail_closed_cue"
			primaryEmitters:   ["agy-brain", "gemini-brain", "host-brain", "rolling-digests"]
			upstreamReferences: [
				"COG Second Brain", "NotebookLM via Antigravity", "Daily Work Summary",
				"cc-suite", "IDE & AI Rules Sync", "Antigravity Meta Plugin Kit", "Skill Forge",
			]
		},
	]
}

// 2. Unified Rust Daemon Contract (observerd)
#DaemonSubsystem: {
	crate:             string
	responsibility:    string
	replacesUpstream:  [...string]
	zeroLLMHotPath:    true
	failClosed:        bool
	exposedInterfaces: [...string]
}

#UnifiedRustDaemon: {
	binaryName:        "observerd"
	slice:             "app-telemetry.slice"
	memoryHigh:        "64M"
	memoryMax:         "128M"
	controlSocket:     "$XDG_RUNTIME_DIR/observerd.sock"
	controlSocketMode: "0600"
	otlpListenAddr:    "127.0.0.1:4318"
	a2uiListenAddr:    "127.0.0.1:4319"

	// Single external sidecar kept outside Rust: canonical Go CUE edge evaluator
	cueBridge: #CueEvaluatorBridge & {
		channel:       "edge"
		transport:     "stdio"
		evalTimeoutMs: 150
		failClosed:    true
	}

	// Single-binary multi-mode CLI entrypoints (eliminates Node/Python hook sprawl)
	entrypoints: [
		"observerd daemon",
		"observerd hook pre-tool",
		"observerd hook post-tool",
		"observerd hook stop",
		"observerd statusline",
		"observerd mcp-stdio",
		"observerd digest",
	]

	subsystems: [
		{
			crate:             "observerd-ingest"
			responsibility:    "OTLP :4318 receiver, agy lifecycle hook ingest, WezTerm OSC 7501 attention watcher, agy usage --json quota poller, and HachiNeo Tailscale/NATS leaf ingress."
			replacesUpstream:  ["Ostrakon", "Antigravity Limit Notifier", "Antigravity Status Monitor", "AGY Vitals"]
			zeroLLMHotPath:    true
			failClosed:        false
			exposedInterfaces: ["otlp://127.0.0.1:4318", "uds://$XDG_RUNTIME_DIR/observerd.sock"]
		},
		{
			crate:             "observerd-redact"
			responsibility:    "Streaming secret/prompt redaction (capture_raw_prompts: false), quarantine drop on agy.synthetic.hypothesis, and anti-recursion filter (telemetry.source != weaver.live_check)."
			replacesUpstream:  ["Env Shield", "Ora (CaptureOnce firewall)"]
			zeroLLMHotPath:    true
			failClosed:        true
			exposedInterfaces: ["internal-pipeline"]
		},
		{
			crate:             "observerd-weaver"
			responsibility:    "Embedded Rust-native OTel Weaver V2 live-check auditor, synthetic hypothesis emitter, and #ShadowPromotionGate soak tracker (minSoakSamples >= 100, FP=0, Leak=0)."
			replacesUpstream:  ["weaver CLI script wrapper"]
			zeroLLMHotPath:    true
			failClosed:        true
			exposedInterfaces: ["cue.v1.EvalPromotion"]
		},
		{
			crate:             "observerd-context"
			responsibility:    "5-way KV-cache cold-break attribution, 260k/300k TTFT & max_turns<=25 watchdogs, reversible tool-output compaction, and SHA-256 revision-pinned /handoff relay."
			replacesUpstream:  ["ContextRadar", "AGY Relay", "Compaction Guard", "TokenOps", "outfold", "Antigravity Context Mode"]
			zeroLLMHotPath:    true
			failClosed:        true
			exposedInterfaces: ["observerd hook post-tool", "observerd mcp-stdio"]
		},
		{
			crate:             "observerd-guard"
			responsibility:    "Supervised agy-cue-bridge (cue edge <= 150ms) + PreToolUse destructive git/fs/secret blocker with SHA-256 pre-write snapshots and learned Horon-style lesson hooks."
			replacesUpstream:  ["agy-guard", "CC Safety Net", "Horon (hook guard)", "Agent Primitives (WAL undo)"]
			zeroLLMHotPath:    true
			failClosed:        true
			exposedInterfaces: ["observerd hook pre-tool", "cue.v1.VetTransition"]
		},
		{
			crate:             "observerd-store"
			responsibility:    "Unified SQLite WAL + FTS5 + CAS Markdown store with Litestream replication, local NATS JetStream leaf bus, and cross-session memory queries."
			replacesUpstream:  ["agy-memory", "Claude Note", "AgentMeshMessenger", "Antigravity Status Bar"]
			zeroLLMHotPath:    true
			failClosed:        true
			exposedInterfaces: ["observerd mcp-stdio", "nats://127.0.0.1:4222"]
		},
		{
			crate:             "observerd-actuate"
			responsibility:    "Fail-closed actuator dispatcher (app2unit, wezterm cli, nvim --remote, agy-server-rpc, fuzzel), stateless A2UI 1.0 presenter, and sub-5ms CLI statusline."
			replacesUpstream:  ["Neuromancer", "AGY HUD", "gravity-hud", "Antigravity Action Launchpad", "Liquid AI Cockpit"]
			zeroLLMHotPath:    true
			failClosed:        true
			exposedInterfaces: ["http://127.0.0.1:4319/a2ui", "observerd statusline"]
		},
		{
			crate:             "observerd-sync"
			responsibility:    "DuckDB analytical rollup compiling bounded rolling Markdown digests and syncing /External Observer Adaptive Feedback Controller to Google Drive via rclone for Gemini & Notebooks."
			replacesUpstream:  ["Daily Work Summary", "NotebookLM via Antigravity (local rollup)"]
			zeroLLMHotPath:    true
			failClosed:        false
			exposedInterfaces: ["observerd digest", "systemd-timer:brain-ledger-digest.timer"]
		},
	]
}

// 3. Five-Surface Consolidation Topology
#SurfaceMesh: {
	surfaces: {
		host: {
			role:       "Local Linux systemd --user plant (WezTerm, Neovim, Fuzzel, app2unit slices)"
			busToCore:  "uds_and_otlp_loopback"
			maxLatency: "150ms"
		}
		agy: {
			role:      "Primary local coding/execution agent (agy-server :4400 + CLI panes + thin skill packs)"
			busToCore: "pre_post_hooks_and_mcp_stdio"
			keptExternalPlugins: [
				"Conductor", "SRE Extension", "Elephant-Goldfish Model",
				"Google Workspace Suite", "antigravity-nix", "cc-suite",
			]
		}
		android: {
			role:      "Portable non-root ARM64 edge workstation (chenshi723/hachineo + Termux + Work Island)"
			busToCore: "tailscale_nats_leaf_or_gdrive_sync"
			telemetry: "zero_third_party_telemetry"
		}
		gdrive_ledger: {
			role:       "Canonical durable state & cross-brain contract mirror (/External Observer Adaptive Feedback Controller)"
			layout:     ["kernel/", "projections/", "references/", "agy-brain/", "gemini-brain/", "host-brain/", "Private Case Files/"]
			syncEngine: "rclone_checkpointed_micro_batch"
		}
		gemini_cloud: {
			role:           "Outer semantic observer: Gemini Agent (brain-ledger + readonly MCP), Gemini Notebooks (<=300 sources), Mind Maps"
			actuation:      false
			feedbackToCore: "gemini-brain/threads/handoff_*.md -> observerd -> agy-cue-bridge -> human_confirm -> agy"
		}
	}
}

#DaemonConsolidationSpec: {
	schemaVersion: "1.0.0-edge"
	registry:      #DomainRegistry
	daemon:        #UnifiedRustDaemon
	mesh:          #SurfaceMesh
}
