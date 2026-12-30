---
schema_version: "brain.v1"
brain: "host"
slug: "daemon-consolidation-blueprint"
title: "External Observer Kernel — Multi-Domain Registry & Single Rust Daemon (observerd) Blueprint (v1.1.0-edge)"
project: "kernel"
category: "engineering"
status: "active"
updated_at: "2026-12-29T19:06:00-05:00"
target_brain: "both"
refs:
  - uri: "brain://host/plant_contract.cue"
    rel: "implements"
    note: "Host systemd slices, cue edge bridge, storage policy, and OTLP ports"
  - uri: "brain://gemini/c_7f0d2a8a072204d2"
    rel: "continues"
    note: "Kernel schematization, plugin curation, and consolidation thread"
  - uri: "brain://kernel/c_9fa022a049ae9152/summary_20261229-1856.json"
    rel: "implements"
    note: "VCS boundary, Gemara vs Weaver split, kernel-brain, and canonical JSON+SemConv ledger"
artifacts:
  - "daemon_consolidation_contract.cue"
  - "daemon_consolidation_blueprint.md"
---

# External Observer Kernel — Multi-Domain Registry & Single Rust Daemon (`observerd`) Blueprint (v1.1.0-edge)

## 1. Domains Matching the Kernel

Every domain below is an isomorphic projection of `kernel/contracts/kernel_contract.cue` (`observerkernel.#ObserverKernel`): external emitters remain append-only and read-only, internal mutations pass fail-closed CUE/human gates, and Gemini Notebooks serve as the zero-actuation outer semantic observer.

| Domain ID | Kind | Projection Path | Inner Loop Owner | Gemara Export | Actuation Boundary | Primary Emitters |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **`host-workstation-observer`** | `workstation` | `/kernel/projections/host/` *(active)* | `observerd` (Rust) | No (CI L3 only) | Fail-closed `cue edge` (`<= 150ms`) | `agy-server`, `agy` CLI panes, `agy-admin` OTel producers, WezTerm `osc_7501`, Neovim RPC |
| **`android-edge-node`** | `mobile_edge` | `/kernel/projections/android-edge/` | `hachineo_leaf` (Android ARM64) | No | Read-only edge sync (no remote host actuation without CUE + human confirm) | `chenshi723/hachineo` (`agy` CLI + 329 Termux tools + Android 16+ Work Island) |
| **`hospitality-ops-example`** | `business_ops` | `/kernel/projections/hospitality-ops-example/` | `observerd` (Rust) | Yes (L5/L6) | Fail-closed `cue edge` + Daily Exception Queue | External POS/inventory/scheduling feeds (read-only), internal pricing/ops commands |
| **`case-ledger-example`** | `case_ledger` | `/kernel/projections/case-ledger-example/` | None (human-only) | Optional (L5/L7) | Human-only review & filing (Drive-only, never Git) | `projects/`, manual portal OCR, timeline evidence |
| **`personal-brain-ledger`** | `knowledge_mesh` | `/kernel/` *(active)* | `observerd` (Rust) | No | Canonical JSON + CUE/SemConv validation | `brains/agy`, `brains/gemini`, `brains/kernel`, `brains/host`, rolling Drive digests |

## 2. Upstream Projects Consolidated & Referenced

Rather than running 15–20 independent Node.js/Python sidecars, hooks, and statuslines that compete for RAM, drift in config, or inject CDP into Electron, `observerd` **absorbs the deterministic hot-path mechanisms** of the curated upstream ecosystem into one Rust binary and leaves only thin skill/workflow packs outside:

- **Sensing, Quotas & Live Telemetry:** `Ostrakon` (lifecycle hook export), `Antigravity Limit Notifier` (`systemd --user` `agy usage --json` floor alerts), `AGY Vitals` (Zig/local read-only telemetry), `Antigravity Status Monitor` (hang detection), `Antigravity Status Bar` (SQLite/Protobuf context ticks).
- **Context, Cache & Compression:** `ContextRadar` (Rust 3-way cold-cache attribution + gated `/compact`), `AGY Relay` (5-way KV-cache attribution + 20K budget audit), `Compaction Guard` (260k/300k TTFT cliff + SHA-256 revision-pinned `/handoff`), `TokenOps` (cache-expiry resume guard), `outfold` & `Antigravity Context Mode` (lossless/smart tool-output compression).
- **Guardrails, Security & Undo:** `agy-guard` (PreToolUse blocker + SHA-256 pre-write snapshots), `CC Safety Net` (destructive git/fs & secret-file blocker), `Env Shield` (offline secret scanner + `.aiexclude`), `Ora` (19-class CaptureOnce log firewall), `Agent Primitives (ap)` (Rust AST + WAL undo).
- **Memory & Local Bus:** `Horon` (graph lessons wired to PreToolUse hooks), `agy-memory` (SessionStart snapshots + FTS5 + CAS Markdown), `Claude Note` (fail-closed local Markdown memory), `AgentMeshMessenger` (local SQLite WAL message bus + fail-closed route gates).
- **CLI UX & Host Hygiene:** `Neuromancer` / `AGY HUD` / `gravity-hud` (terminal statusline), `Antigravity Action Launchpad` (two-step confirmation guardrails), `AGY Multi-Session Kit` (directory-scoped `agyr` + mutex lease), `antigravity-nix` (Nix Flake pinning), `agy-hq` (always-on Linux proactive scheduling).
- **Kept External (Non-Daemon):** `chenshi723/hachineo` (Android ARM64 mobile workstation), `Verre` / `Multigravity` (optional remote ACP/mobile companions), `Conductor` / `SRE Extension` / `Elephant-Goldfish Model` / `Haqi` (pure `SKILL.md` & critic subagent packs in `agy`), `Google Workspace Suite`, `cc-suite` / `IDE & AI Rules Sync`, `Antigravity Meta Plugin Kit` / `Skill Forge`, and `n8n` (external business-ops workflow automation).

## 3. Core Objectives, Responsibilities & Functions

### Core Objectives

1. **Single-Binary Memory & Latency Discipline:** Fit the entire inner observer, OTLP collector, Weaver `live-check`, context watchdog, and local store inside `app-telemetry.slice` (`64M` high / `128M` max) with `<= 150ms` fail-closed CUE verdicts and zero LLM tokens on the hot path.
2. **Strict Privacy & Anti-Recursion:** Enforce `capture_raw_prompts: false`, redact secrets/tokens before persistence, drop `agy.synthetic.hypothesis` spans at the quarantine boundary (`syntheticLeakedToProd: 0`), and ignore `telemetry.source == "weaver.live_check"`.
3. **One Canonical Policy Ratchet:** Every new or seeded rule starts in `mode: "shadow"`, soaks `>= 100` real samples with `0` false positives and `100%` synthetic hypothesis recall, and promotes only via `cue.v1.EvalPromotion`.
4. **Zero-Actuation Outer Semantic Reflection:** Keep Gemini and Gemini Notebooks strictly read-only over bounded Jinja2-rendered rolling Drive digests (`<= 300` sources), converting their Mind Maps, drift audits, and proposals into `brains/gemini/threads/handoff_*.json` artifacts conforming to `kernel/contracts/brain_ledger_schema.cue` that must still pass `agy-cue-bridge` + human confirmation before touching the host.
5. **Weaver Hot Path vs. Optional Gemara Rollup:** Keep Layer 4 watchdog operations strictly inside `observerd-weaver` + `agy-cue-bridge` (`gemara_hot_path: false`). Emit optional OpenSSF Gemara Layer 5/6 logs at `observerd-sync` / CI boundaries.
6. **Dedicated `brains/kernel/threads/` -> `go-github` Pipeline:** Kernel design discussions live in `brains/kernel/threads/<thread_id>--<slug>/*.json` without mutating frozen `/kernel/` specs (`mutateKernelOnSync: false`), feeding `go-github` Discussions/Issues/RFCs 1:1.

### Subsystem Responsibilities (Single Cargo Workspace -> `observerd`)

| Crate | Core Responsibility | Replaces | Interface |
| :--- | :--- | :--- | :--- |
| **`observerd-ingest`** | OTLP (`127.0.0.1:4318`), `agy` hook events, WezTerm `osc_7501` watcher, `agy usage --json` quota poller, HachiNeo Tailscale/NATS leaf ingress | `Ostrakon`, `Limit Notifier`, `Status Monitor`, `AGY Vitals` | `127.0.0.1:4318`, `$XDG_RUNTIME_DIR/observerd.sock` |
| **`observerd-redact`** | Streaming secret/prompt scrubbing, quarantine drop (`agy.synthetic.hypothesis`), anti-recursion filter | `Env Shield`, `Ora` firewall | In-process pipeline |
| **`observerd-weaver`** | Embedded Rust-native OTel Weaver V2 `live-check`, SemConv Jinja2 renderer, synthetic hypothesis emitter, `#ShadowPromotionGate` tracker | Standalone Weaver scripts | `cue.v1.EvalPromotion`, `cue.v1.RenderMarkdown` |
| **`observerd-context`** | 5-way KV-cache attribution, 260k/300k TTFT & `max_turns <= 25` watchdogs, lossless tool-output compaction, SHA-256 `/handoff` | `ContextRadar`, `AGY Relay`, `Compaction Guard`, `TokenOps`, `outfold` | `observerd hook post-tool`, `observerd mcp-stdio` |
| **`observerd-guard`** | Supervises stateless Go `agy-cue-bridge` (`cue edge`, `stdio`, `<= 150ms`); PreToolUse destructive git/fs/secret blocker + SHA-256 pre-write snapshots + Horon lesson checks | `agy-guard`, `CC Safety Net`, `Horon` guards, `ap` undo | `observerd hook pre-tool`, `cue.v1.VetTransition` |
| **`observerd-store`** | SQLite WAL + FTS5 + canonical `brain.v1` JSON store + Litestream backup + embedded/local NATS JetStream leaf bus | `agy-memory`, `Claude Note`, `AgentMeshMessenger` | `observerd mcp-stdio`, `nats://127.0.0.1:4222` |
| **`observerd-actuate`** | Fail-closed actuator execution (`app2unit`, `wezterm cli`, `nvim --remote`, `agy-server-rpc`, `fuzzel`), stateless A2UI 1.0 presenter (`127.0.0.1:4319`), sub-5ms CLI statusline | `Neuromancer`, `AGY HUD`, `gravity-hud`, `Action Launchpad` | `http://127.0.0.1:4319/a2ui`, `observerd statusline` |
| **`observerd-sync`** | DuckDB rollup compiling canonical JSON into Weaver Jinja2 `.md` digests, one-way Git->Drive mirrors, optional Gemara L5/L6 exports, and `brains/kernel` -> `go-github` feeds | `Daily Work Summary`, local NotebookLM indexers | `observerd digest`, `observerd render-md`, `brain-ledger-digest.timer` |

## 4. Consolidation Pattern: One Rust Binary + One Stateless Go Sidecar

- **Multi-Mode Binary (`observerd`):** Rather than spawning Python/Node interpreters on every `agy` hook or terminal prompt refresh, `observerd` runs as one long-lived `systemd --user` service (`observerd daemon`) exposing a `0600` Unix Domain Socket (`$XDG_RUNTIME_DIR/observerd.sock`). Thin CLI subcommands (`observerd hook pre-tool`, `observerd hook post-tool`, `observerd statusline`, `observerd mcp-stdio`, `observerd digest`) connect to that socket in `< 5ms` with near-zero RSS overhead.
- **Why `agy-cue-bridge` stays a supervised Go child (`stdio`):** CUE's canonical `cue edge` evaluator lives in `cuelang.org/go@master`. Running `agy-cue-bridge` as a stateless child process over `stdio` (zero listening ports, automatic lifecycle coupling with `observerd`, hard `150ms` timeout -> `deny`) gives 100% CUE spec parity without reimplementing CUE in Rust.

## 5. End-to-End Consolidation Across All 5 Surfaces

1. **Host (Linux `systemd --user` + WezTerm + Neovim + Fuzzel):** Plant panes run inside isolated `app2unit` scopes (`app-nvim.slice`, `app-agy-cli.slice`). WezTerm writes `osc_7501` blocked/error states to `$XDG_RUNTIME_DIR/wezterm-attention.json`; `observerd` reads them, renders status in `observerd statusline` and A2UI 1.0 (`:4319`), and exposes Fuzzel dmenu actions (`jump-blocked-pane`, `spawn-project-pair`, `open-in-nvim`).
2. **AGY (`agy-server :4400` + `agy` CLI):** Sends OTLP to `observerd` (`:4318`), calls `observerd hook pre-tool|post-tool|stop` for fail-closed guardrails and context/compaction hygiene, and attaches `observerd mcp-stdio` for FTS5 memory/lesson recall. Thin skill packs (`Conductor`, `SRE Extension`, `Elephant-Goldfish Model`) stay in `agy` with zero daemon overlap.
3. **Android (`chenshi723/hachineo`):** Runs unmodified `agy` CLI + 329 Termux tools + Android 16+ Work Island with zero third-party telemetry. Connects back as a portable leaf node via Tailscale -> `observerd` NATS JetStream leaf (when online) or syncs `android-edge/edge_digest_latest.md` directly into the Google Drive ledger (when offline).
4. **Google Drive Ledger (`/External Observer Adaptive Feedback Controller`):** Uses a clean 3-pillar layout: `/kernel/` (100% one-way Git -> Drive read-only mirror including `CONTRACTS.sha256` and `cue.mod/module.cue`), `/brains/` (Drive-only append-only cross-brain ledger: `agy/`, `gemini/`, `kernel/`, `host/digests/`, `references/`), and `/projects/` (strictly Drive-only private case workspaces). `observerd digest` + `rclone` periodically updates fixed-name rolling Markdown digests so source counts stay compact and deterministic.
5. **Gemini, Gemini Notebooks & Mind Maps:**
   - **Gemini Agent** uses `brain-ledger` (plus an optional read-only Custom Remote MCP endpoint exposed by `observerd` over Tailscale/OAuth) to inspect state, author domain projections, and write `handoff_*.json` proposals into `brains/gemini/threads/`.
   - **Gemini Notebooks** (`External Observer Kernel — Host Projection`, plus one Notebook per domain projection) assimilate the `.md` blueprints and bounded rolling Markdown digests (`<= 300` sources; Gemini Drive tools read both `.cue` and `.md`) to generate **Mind Maps**, Audio/Video Overviews, and candidate `#SyntheticHypothesis` tests.
   - **Closed Feedback Return:** Insights from Gemini / Notebooks / Mind Maps never actuate the host directly; they land as `brains/gemini/threads/handoff_*.json` -> `observerd-sync` pulls them locally -> `observerd-guard` vets proposed rules via `agy-cue-bridge` in `mode: "shadow"` -> after `#ShadowPromotionGate` passes and you confirm, `agy` / `observerd` promotes them into active enforcement via PR.
