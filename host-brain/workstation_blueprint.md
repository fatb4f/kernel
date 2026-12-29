---
schema_version: "brain.v1"
brain: "host"
slug: "workstation-plant-blueprint"
title: "Workstation Plant Blueprint & Unified CUE Edge Contract"
project: "agy-admin-golang"
category: "engineering"
status: "active"
updated_at: "2026-12-29T13:28:00-05:00"
target_brain: "both"
artifacts:
  - "workstation_blueprint.md"
  - "plant_contract.cue"
---

Standardizing on **`cue edge`** across `agy-admin-golang`, `telemetryd`, `hwledger`, and the Rust external observer eliminates the `v0.18.1` / `v0.19.0` compatibility layer. `agy-admin-golang` shrinks to a stateless **`agy-cue-bridge`** evaluator plus a thin `agy` config plugin, while all runtime state, watchdog FSMs, and `weaver live-check` loops live in Rust.

---

## 1. `agy-cue-bridge` Specification

`agy-cue-bridge` is a single-responsibility Go binary wrapping `cuelang.org/go` (`edge`). It holds **no mutable runtime state** and executes **no actuators**; it only loads compiled/embedded CUE modules, unifies proposed state transitions, and returns a deterministic `allow | deny` verdict.

### Core Design
* **Toolchain (`cue edge`):** Built against `cuelang.org/go@master` (pinned by commit SHA in `go.mod` and `flake.nix` / `justfile`). Removes `#CueBridgeConfig.strictVersionPin` dual-version workarounds in favor of a single `edge_rev` fingerprint checked on startup.
* **Transport:** Dual-mode NDJSON (JSON-RPC 2.0):
  * **`stdio` (default for Rust observer):** Spawned as a supervised child process inside the observer's slice—zero network surface, automatic lifecycle coupling.
  * **Unix Domain Socket (`$XDG_RUNTIME_DIR/agy-cue-bridge.sock`, mode `0600`):** Optional local listener when both the `agy` config plugin and the Rust observer share one warm CUE instance cache.
* **Fail-Closed Invariant:** Any CUE evaluation error, missing schema field, timeout (`> 150ms`), or bridge crash returns a hard `deny` to the Rust observer. No actuator fires without an explicit `allow` verdict + `contract_digest`.
* **OTel Instrumentation:** Emits `cue.bridge.vet_transition` and `cue.bridge.export` spans to `telemetryd` (`127.0.0.1:4318`) using constants generated from the upstream Weaver V2 registry.

### RPC Surface (`cue.v1.Bridge`)

| Method | Request Payload | Response Payload | Purpose |
| :--- | :--- | :--- | :--- |
| `cue.v1.Health` | `{}` | `{ cue_channel: "edge", edge_rev, contract_digest }` | Verifies toolchain parity on observer boot. |
| `cue.v1.VetTransition` | `{ fsm, current_state, proposed_action, telemetry_snapshot }` | `{ verdict: "allow" \| "deny", violations: [...], digest }` | Synchronous guard called before any actuator fires. |
| `cue.v1.ExportConfig` | `{ target: "telemetryd" \| "wezterm" \| "agy", format: "toml" \| "json" }` | `{ content, sha256 }` | Projects XDG dotfiles/configs directly from the unified contract. |
| `cue.v1.EvalPromotion` | `{ rule_id, soak_samples, fp_count, recall, leaked_synthetic }` | `{ eligible: bool, violations: [...] }` | Evaluates `#ShadowPromotionGate` for `weaver live-check`. |

---

## 2. Plant & Control-Loop Diagrams

### A. Decoupled Plant & Two-Loop Control Architecture

```svg
<svg viewBox="0 0 740 360" xmlns="http://www.w3.org/2000/svg">
  <style>
    text { font-family: 'Google Sans Flex', var(--font-family, 'Google Sans', sans-serif); font-weight: 400; stroke: none; }
    .t-title { font-size: 14px; font-weight: 600; fill: light-dark(#000000, #e8eaed); }
    .t-sub { font-size: 12px; fill: light-dark(#5f6368, #9aa0a6); }
    .t-code { font-family: 'Google Sans Code', ui-monospace, monospace; font-size: 11px; fill: light-dark(#1a73e8, #8ab4f8); }
    .box-plant { fill: light-dark(#f2f0f0, #242528); stroke: light-dark(#727676, #5f6368); stroke-width: 1.2; }
    .box-rust { fill: light-dark(#dcf1ff, #192967); stroke: light-dark(#3186ff, #9dd2ff); stroke-width: 1.4; }
    .box-go { fill: light-dark(#e6f4ea, #133929); stroke: light-dark(#1e8e3e, #81c995); stroke-width: 1.4; }
    .box-outer { fill: light-dark(#fef7e0, #3d3012); stroke: light-dark(#f9ab00, #fdd663); stroke-width: 1.2; }
    .edge { fill: none; stroke: light-dark(#3c4043, #dadce0); stroke-width: 1.4; marker-end: url(#arr); }
    .edge-ctrl { fill: none; stroke: light-dark(#3186ff, #9dd2ff); stroke-width: 1.6; marker-end: url(#arr-b); }
    .edge-go { fill: none; stroke: light-dark(#1e8e3e, #81c995); stroke-width: 1.5; stroke-dasharray: 4 3; marker-end: url(#arr-g); }
  </style>
  <defs>
    <marker id="arr" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="7" markerHeight="7" orient="auto">
      <path d="M 1 1.5 L 8 5 L 1 8.5" fill="none" stroke="light-dark(#3c4043, #dadce0)" stroke-width="1.6"/>
    </marker>
    <marker id="arr-b" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="7" markerHeight="7" orient="auto">
      <path d="M 1 1.5 L 8 5 L 1 8.5" fill="none" stroke="light-dark(#3186ff, #9dd2ff)" stroke-width="1.6"/>
    </marker>
    <marker id="arr-g" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="7" markerHeight="7" orient="auto">
      <path d="M 1 1.5 L 8 5 L 1 8.5" fill="none" stroke="light-dark(#1e8e3e, #81c995)" stroke-width="1.6"/>
    </marker>
  </defs>

  <!-- Outer Supervisory Loop -->
  <rect class="box-outer" x="200" y="14" width="340" height="58" rx="14"/>
  <text class="t-title" x="370" y="36" text-anchor="middle">Outer Supervisory Loop (Human-in-Loop)</text>
  <text class="t-sub" x="370" y="55" text-anchor="middle">WezTerm Lua (OSC 7501) -> notify-send / Fuzzel Jumper</text>

  <!-- Plant -->
  <rect class="box-plant" x="20" y="114" width="230" height="148" rx="16"/>
  <text class="t-title" x="135" y="138" text-anchor="middle">Plant (P) — app2unit Slices</text>
  <text class="t-code" x="135" y="162" text-anchor="middle">app-nvim.slice (nvim 0.13)</text>
  <text class="t-code" x="135" y="184" text-anchor="middle">app-agy-cli.slice (OSC 7501)</text>
  <text class="t-code" x="135" y="206" text-anchor="middle">app-agy-server.slice (:4400)</text>
  <text class="t-sub" x="135" y="238" text-anchor="middle">WezTerm local mux + Git worktrees</text>

  <!-- telemetryd -->
  <rect class="box-rust" x="290" y="114" width="180" height="92" rx="14"/>
  <text class="t-title" x="380" y="138" text-anchor="middle">telemetryd (Rust)</text>
  <text class="t-code" x="380" y="158" text-anchor="middle">app-telemetry.slice</text>
  <text class="t-sub" x="380" y="178" text-anchor="middle">OTLP :4318 + cgroups</text>
  <text class="t-sub" x="380" y="194" text-anchor="middle">Redaction &amp; Quarantine</text>

  <!-- Rust External Observer -->
  <rect class="box-rust" x="510" y="114" width="210" height="148" rx="16"/>
  <text class="t-title" x="615" y="138" text-anchor="middle">External Observer (Rust)</text>
  <text class="t-sub" x="615" y="162" text-anchor="middle">Coupled Watchdog FSMs</text>
  <text class="t-code" x="615" y="184" text-anchor="middle">weaver live-check (Shadow)</text>
  <text class="t-code" x="615" y="204" text-anchor="middle">weaver emit (Synthetic)</text>
  <text class="t-sub" x="615" y="236" text-anchor="middle">Actuators: app2unit / cli / rpc</text>

  <!-- agy-cue-bridge -->
  <rect class="box-go" x="290" y="268" width="210" height="76" rx="14"/>
  <text class="t-title" x="395" y="292" text-anchor="middle">agy-cue-bridge (Go)</text>
  <text class="t-code" x="395" y="312" text-anchor="middle">cuelang.org/go (cue edge)</text>
  <text class="t-sub" x="395" y="330" text-anchor="middle">Stateless JSON-RPC / stdio</text>

  <!-- Arrows -->
  <!-- Plant -> Outer -->
  <path class="edge" d="M 135 114 L 135 43 L 194 43"/>
  <!-- Outer -> Plant -->
  <path class="edge" d="M 200 58 L 160 58 L 160 108"/>
  <!-- Plant -> telemetryd -->
  <line class="edge" x1="250" y1="160" x2="284" y2="160"/>
  <!-- telemetryd -> Observer -->
  <line class="edge-ctrl" x1="470" y1="160" x2="504" y2="160"/>
  <!-- Observer <-> agy-cue-bridge -->
  <path class="edge-go" d="M 560 262 L 560 296 L 506 296"/>
  <path class="edge-go" d="M 500 318 L 580 318 L 580 268"/>
  <!-- Observer -> Plant (Actuation) -->
  <path class="edge-ctrl" d="M 615 262 L 615 352 L 135 352 L 135 268"/>
</svg>
```

### B. Synchronous Guard & Shadow Verification Flow

```svg
<svg viewBox="0 0 720 220" xmlns="http://www.w3.org/2000/svg">
  <style>
    text { font-family: 'Google Sans Flex', var(--font-family, 'Google Sans', sans-serif); stroke: none; }
    .t-h { font-size: 13px; font-weight: 600; fill: light-dark(#000, #e8eaed); }
    .t-s { font-size: 11px; fill: light-dark(#5f6368, #9aa0a6); }
    .t-c { font-family: 'Google Sans Code', ui-monospace, monospace; font-size: 11px; fill: light-dark(#1a73e8, #8ab4f8); }
    .n-1 { fill: light-dark(#f2f0f0, #242528); stroke: light-dark(#727676, #5f6368); stroke-width: 1.2; }
    .n-2 { fill: light-dark(#e6f4ea, #133929); stroke: light-dark(#1e8e3e, #81c995); stroke-width: 1.4; }
    .n-3 { fill: light-dark(#dcf1ff, #192967); stroke: light-dark(#3186ff, #9dd2ff); stroke-width: 1.4; }
    .e { fill: none; stroke: light-dark(#3c4043, #dadce0); stroke-width: 1.4; marker-end: url(#a2); }
  </style>
  <defs>
    <marker id="a2" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="7" markerHeight="7" orient="auto">
      <path d="M 1 1.5 L 8 5 L 1 8.5" fill="none" stroke="light-dark(#3c4043, #dadce0)" stroke-width="1.6"/>
    </marker>
  </defs>

  <rect class="n-1" x="16" y="24" width="150" height="68" rx="12"/>
  <text class="t-h" x="91" y="48" text-anchor="middle">1. FSM Trigger</text>
  <text class="t-s" x="91" y="68" text-anchor="middle">e.g. turn &gt; 25 or OOM</text>

  <line class="e" x1="166" y1="58" x2="196" y2="58"/>

  <rect class="n-2" x="202" y="24" width="170" height="68" rx="12"/>
  <text class="t-h" x="287" y="48" text-anchor="middle">2. agy-cue-bridge</text>
  <text class="t-c" x="287" y="68" text-anchor="middle">cue.v1.VetTransition</text>

  <line class="e" x1="372" y1="58" x2="402" y2="58"/>

  <rect class="n-3" x="408" y="24" width="136" height="68" rx="12"/>
  <text class="t-h" x="476" y="48" text-anchor="middle">3. Verdict Gate</text>
  <text class="t-s" x="476" y="68" text-anchor="middle">allow / fail-closed</text>

  <line class="e" x1="544" y1="58" x2="574" y2="58"/>

  <rect class="n-1" x="580" y="24" width="124" height="68" rx="12"/>
  <text class="t-h" x="642" y="48" text-anchor="middle">4. Actuate</text>
  <text class="t-s" x="642" y="68" text-anchor="middle">app2unit / agy</text>

  <!-- Shadow track -->
  <rect class="n-3" x="16" y="128" width="210" height="68" rx="12"/>
  <text class="t-h" x="121" y="152" text-anchor="middle">Shadow + Synthetic Loop</text>
  <text class="t-c" x="121" y="172" text-anchor="middle">weaver live-check + emit</text>

  <line class="e" x1="226" y1="162" x2="264" y2="162"/>

  <rect class="n-2" x="270" y="128" width="200" height="68" rx="12"/>
  <text class="t-h" x="370" y="152" text-anchor="middle">cue.v1.EvalPromotion</text>
  <text class="t-s" x="370" y="172" text-anchor="middle">FP=0, Recall=1, Leak=0</text>

  <line class="e" x1="470" y1="162" x2="508" y2="162"/>

  <rect class="n-1" x="514" y="128" width="190" height="68" rx="12"/>
  <text class="t-h" x="609" y="152" text-anchor="middle">Promote to Enforce</text>
  <text class="t-s" x="609" y="172" text-anchor="middle">Updates active CUE bundle</text>
</svg>
```

---

## 3. Unified Plant Contract (`plant_contract.cue` — CUE Edge)

```cue
package plant

#SliceName: =~"^app-[a-z0-9-]+\\.slice$"
#SockPath:  =~"^/run/user/[0-9]+/.+\\.sock$"
#MemLimit:  =~"^[0-9]+(M|G)$"

#CueToolchain: {
	channel:         "edge"
	edge_rev:        string & =~"^[a-f0-9]{7,40}$"
	bridge_binary:   "agy-cue-bridge"
	transport:       *"stdio" | "uds"
	uds_path?:       #SockPath
	eval_timeout_ms: int & >=10 & <=150
	fail_closed:     true
}

#CueBridgeVerdict: {
	verdict:         "allow" | "deny"
	contract_digest: string
	violations:      [...string]
	if verdict == "allow" {
		violations: []
	}
}

#PaneSpec: {
	role:       "editor" | "agent" | "shell"
	unit_type:  "scope" // Keeps PTY attached to WezTerm local domain
	slice:      #SliceName
	memory_max: #MemLimit
	osc_7501:   bool
	bin:        string
	args:       [...string]
}

#Plant: {
	wezterm: {
		mux_domain:       "local"
		enable_tab_bar:   false
		osc_7501_hook:    "program-status-changed"
		attention_states: ["blocked", "error"]
		attention_file:   "$XDG_RUNTIME_DIR/wezterm-attention.json"
		keybind_launcher: "just --choose"
	}

	panes: {
		editor: #PaneSpec & {
			role:       "editor"
			slice:      "app-nvim.slice"
			memory_max: "2G"
			osc_7501:   false
			bin:        "nvim"
			args:       ["--listen", #SockPath]
		}
		agent: #PaneSpec & {
			role:       "agent"
			slice:      "app-agy-cli.slice"
			memory_max: "2G"
			osc_7501:   true
			bin:        "agy"
			args:       ["--connect", "http://127.0.0.1:4400"]
		}
	}

	services: {
		agy_server: {
			unit_type:   "service"
			slice:       "app-agy-server.slice"
			listen_addr: "127.0.0.1:4400"
			otlp_export: "http://127.0.0.1:4318"
		}
		telemetryd: {
			unit_type:           "service"
			slice:               "app-telemetry.slice"
			memory_high:         "64M"
			memory_max:          "128M"
			grpc_uds:            #SockPath
			otlp_ingest:         "http://127.0.0.1:4318"
			capture_raw_prompts: false
			quarantine_drop_attr: "agy.synthetic.hypothesis"
			xdg_config_dir:      "$XDG_CONFIG_HOME/telemetryd"
		}
	}
}

#ShadowPromotionGate: {
	rule_id:                  string
	min_soak_samples:         int & >=100
	observed_samples:         int & >=min_soak_samples
	real_traffic_false_pos:   0
	hypotheses_run:           int & >=1
	hypotheses_matched:       hypotheses_run
	synthetic_leaked_to_prod: 0
	eligible_for_promotion:   true
}

#ObserverController: {
	runtime: "rust"
	slice:   "app-telemetry.slice"
	bridge:  #CueToolchain
	watchdogs: {
		max_turns_per_worker: int & <=25
		max_respawns:         int & <=2
		require_cue_verdict:  true
	}
	weaver: {
		pipeline_mode:     "rust_native" // cargo +nightly -Zscript retired
		live_check_shadow: true
		synthetic_emitter: true
		promotion_gate:    #ShadowPromotionGate
	}
}

#Actuators: {
	allowed_commands: [
		"app2unit",
		"wezterm cli",
		"nvim --remote",
		"agy-server-rpc",
	]
	fuzzel_dmenu_actions: [
		"jump-blocked-pane",
		"spawn-project-pair",
		"open-in-nvim",
	]
}

#WorkstationContract: {
	schema_version: "1.0.0-edge"
	plant:          #Plant
	controller:     #ObserverController
	actuators:      #Actuators
}
```
