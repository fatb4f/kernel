---
schema_version: "brain.v1"
brain: "host"
slug: "host-projection-blueprint"
title: "External Observer Kernel — Host Workstation Projection Blueprint"
project: "kernel"
category: "engineering"
status: "active"
updated_at: "2026-12-29T15:55:00-05:00"
target_brain: "both"
refs:
  - uri: "brain://host/plant_contract.cue"
    rel: "implements"
    note: "Concrete host plant contract projected onto observerkernel.#ObserverKernel"
  - uri: "brain://host/workstation_blueprint.md"
    rel: "implements"
    note: "Workstation slice, pane, and actuator topology"
  - uri: "brain://gemini/c_7f0d2a8a072204d2"
    rel: "relates_to"
    note: "Kernel schematization, Drive refactor, and Notebook assimilation thread"
artifacts:
  - "host_projection.cue"
  - "host_projection_blueprint.md"
---

# External Observer Kernel — Host Workstation Projection Blueprint

## 1. Purpose & Kernel Isomorphism

This blueprint projects the domain-agnostic **External Observer Adaptive Feedback Controller** kernel (`kernel/contracts/kernel_contract.cue`) onto the local Linux (`systemd --user`) workstation running Antigravity (`agy`), WezTerm, Neovim, `telemetryd`, and `agy-cue-bridge`.

Every kernel plane maps 1-to-1 onto a concrete host component with strict isolation between the **inner fail-closed control loop** (Rust + CUE edge, `<= 150ms`, zero LLM), the **supervisory A2UI 1.0 surface** (stateless presenter + Fuzzel), and the **outer semantic observer** (Gemini Notebook over checkpointed rolling Drive digests, zero actuation).

| Kernel Plane | Host Projection Component | Isolation / Slice | Latency & Trust Boundary |
| :--- | :--- | :--- | :--- |
| **Emitters** | `agy-server`, `agy` CLI panes, `agy-admin` (`go-git-otel`, `go-github-otel`, `go-gh-telemetry`, `cue-go-api-telemetry`, `weaver-telemetry`), WezTerm `osc_7501`, `nvim --listen` | `app-agy-server.slice`, `app-agy-cli.slice`, `app-nvim.slice` | OTLP -> `127.0.0.1:4318`; `capture_raw_prompts: false`; external GitHub APIs read-only |
| **Telemetry Plane** | `telemetryd` + Rust-native OTel Weaver V2 `live-check` | `app-telemetry.slice` (`64M` high / `128M` max) | Zero-gain auditor; drops `agy.synthetic.hypothesis` from prod sinks; ignores `telemetry.source == "weaver.live_check"` |
| **Event Bus** | Local `nats-server` (JetStream leaf node) | `app-telemetry.slice` | Append-only ingress, replayable streams, `trace_id` required |
| **Materialized Store** | SQLite + Litestream (ACID) + DuckDB (BI / digest generator) | `app-telemetry.slice` | Idempotency-key enforced; emits rolling Markdown digests for Drive sync |
| **Inner Watchdog Loop** | Rust `observer-controller` supervising stateless Go `agy-cue-bridge` (`cue edge`) | `app-telemetry.slice` | `stdio` (or `0600` UDS `$XDG_RUNTIME_DIR/agy-cue-bridge.sock`), `10..150ms` timeout, `fail_closed: true`, `max_turns <= 25`, `max_respawns <= 2` |
| **Supervisory A2UI Loop** | `agent-view-server` (A2UI 1.0) + Fuzzel dmenu actions | `app-telemetry.slice` | Zero hot-path LLM; read-only observers (`Health`, `ExportConfig`, `jump-blocked-pane`, `open-in-nvim`) vs. human-confirmed gated actions (`VetTransition`, `EvalPromotion`, `spawn-project-pair`) |
| **Outer Semantic Observer** | Gemini Notebook (`External Observer Kernel — Host Projection`) | Cloud (Drive-synced) | Zero actuation; checkpointed micro-batch refresh over rolling Markdown digests (`<= 300` sources); outputs Mind Maps, drift reviews, candidate `#SyntheticHypothesis` & handoff proposals |

## 2. Git-First & Mirrored Shared Drive Topology (3-Pillar Layout)

`github.com/fatb4f/kernel` owns `cue.mod/module.cue`, `CONTRACTS.sha256`, and `kernel/` (`contracts/`, `specs/`, `projections/{host,gemini}/`). A rate-limited one-way `rclone` mirror pushes validated plain-text files into Drive `/kernel/`:

```text
/External Observer Adaptive Feedback Controller/
├── kernel/               # 100% one-way Git -> Drive mirror (read-only on Drive)
│   ├── CONTRACTS.sha256
│   ├── cue.mod/module.cue
│   ├── contracts/        # kernel_contract.cue, brain_ledger_schema.cue, daemon_consolidation_contract.cue, relay_contract.cue
│   ├── specs/            # kernel_blueprint.md, daemon_consolidation_blueprint.md, bridge-protocol.md
│   └── projections/
│       ├── host/         # host_projection.cue, host_projection_blueprint.md, plant_contract.cue, workstation_blueprint.md
│       └── gemini/       # gemini_projection.cue, gemini_projection_blueprint.md
├── brains/               # Drive-only live agent memory, digests & references (never in Git)
│   ├── agy/              # threads/ + digests/rolling_digest_latest.md
│   ├── gemini/           # threads/ + inbox/processed/
│   ├── kernel/           # threads/ (go-github 1:1 discussion pipeline)
│   ├── host/             # digests/telemetry_digest_latest.md
│   └── references/       # Drive-only raw .md ecosystem catalogs & platform guides
└── projects/             # Drive-only sensitive human_only records (never in Git)
```

## 3. Dataflow & Feedback Ratchet

1. **Ingress & Redaction:** `agy-server` (`127.0.0.1:4400`), `agy` CLI panes, `agy-admin` telemetry libraries, and WezTerm `osc_7501` attention events (`$XDG_RUNTIME_DIR/wezterm-attention.json`) emit into `telemetryd` (`127.0.0.1:4318`). Raw prompts and secrets are redacted before storage.
2. **Adversarial Shadow Mode:** New or seeded rules start in `mode: "shadow"`. The Rust `observer-controller` injects `#SyntheticHypothesis` payloads tagged with `agy.synthetic.hypothesis: true`. `telemetryd` evaluates them via Weaver V2 `live-check` and drops them at the quarantine boundary (`syntheticLeakedToProd: 0`).
3. **CUE Gate (`<= 150ms`, Fail-Closed):** Promotion of any rule from `shadow` to `enforce`, or any worker state transition, requires `cue.v1.EvalPromotion` or `cue.v1.VetTransition` through `agy-cue-bridge` (`cuelang.org/go@master`). Any timeout or evaluation error fails closed.
4. **Rolling Digest -> Gemini Notebook Loop:** A `systemd --user` timer runs DuckDB over the local SQLite/JetStream projection to overwrite two bounded rolling Markdown digests (`brains/agy/digests/rolling_digest_latest.md` and `brains/host/digests/telemetry_digest_latest.md`) and syncs them via `rclone` to Google Drive. This stays well below the 300-source Notebook cap while keeping the outer observer fresh for Mind Maps, drift audits, and candidate rule synthesis.

## 4. Next Implementation Steps (Host / AGY Handoff)

- Validate `kernel/projections/host/` (`host_projection.cue` + `plant_contract.cue`) alongside `kernel/contracts/` via `just ci` on `cue edge`.
- Wire `systemd --user` units for `telemetryd.service`, `observer-controller.service`, `nats-server.service`, `agent-view-server.service`, and the `rclone` + DuckDB rolling-digest timer.
- Build `agy-cue-bridge` (`github.com/gemaraproj/go-gemara` + `cuelang.org/go@master`) and `observerd` (`observerd-ingest` through `observerd-sync`) in Phase 2.
