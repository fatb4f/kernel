---
schema_version: "brain.v1"
brain: "gemini"
slug: "gemini-customize-labs-projection-blueprint"
title: "External Observer Kernel — Gemini Customize, Labs & Notebooks Projection Blueprint"
project: "kernel"
category: "engineering"
status: "active"
updated_at: "2026-12-29T15:55:00-05:00"
target_brain: "both"
refs:
  - uri: "brain://gemini/c_7f0d2a8a072204d2"
    rel: "continues"
    note: "Kernel schematization, observerd consolidation, and Gemini Customize/Labs projection"
  - uri: "brain://host/plant_contract.cue"
    rel: "relates_to"
    note: "Host plant boundary that Gemini cloud never directly actuates"
artifacts:
  - "gemini_projection.cue"
  - "gemini_projection_blueprint.md"
---

# External Observer Kernel — Gemini Customize, Labs & Notebooks Projection Blueprint

## 1. Role in the Five-Surface Control Loop

Gemini **Customize**, **Labs**, and **Notebooks** form the **zero-actuation outer semantic observer** of the External Observer Adaptive Feedback Controller. They never sit on the `<= 150ms` inner control path and never mutate the local Linux workstation directly. Instead, they read bounded rolling Drive digests, Git-mirrored blueprints/contracts, and optional read-only remote MCP telemetry from `observerd`, synthesize cross-domain structure (via **Mind Maps**, **Audio/Video Overviews**, and **Visual Layout / Dynamic View**), and return structured proposals as `brains/gemini/threads/handoff_*.json` artifacts that enter Git via PR and pass `agy-cue-bridge` in shadow mode before human-confirmed `agy` execution.

## 2. Product-to-Kernel Mapping

| Gemini Surface | Product / Feature | Kernel Role | Guardrails & Limits |
| :--- | :--- | :--- | :--- |
| **Customize -> Skills** | `SKILL.md` bundles (single file, folder, or `.zip` up to 100 MB; `/` or `@` inline, stackable, up to 100 active; replaces Gems & retired Opal/Labs Gems) | **Reusable Outer-Loop Policy & Workflow Modules** (`brain-ledger` active; planned: `kernel-contract-reviewer`, `notebook-digest-curator`, `domain-projector`) | Ledger-only writes (`brains/gemini/threads/` & `brains/kernel/threads/`); mirrored `/kernel/` and `/brains/agy/` are strictly **read-only** in Drive (edit contracts in Git via PR). |
| **Customize -> Connectors** | Native **Google Workspace** + **Custom Remote MCP Server** (`gemini.google.com/customize/connectors` -> `+ Custom`, `https://` + OAuth 2.0) | **Durable Ledger Access + Live Read-Only Host Telemetry Bridge** (`observerd-mcp-ro`) | Custom MCP exposes **only** read-only tools (`get_rolling_digest`, `get_shadow_gate_status`, `get_quota_and_attention`); zero shell/write/actuator tools. |
| **Customize -> Discover (Plugins)** | Pre-packaged Workspace / productivity plugin bundles | **Advisory & External SaaS Drafting** | Strictly non-actuating for local host plant. |
| **Gemini Notebooks** | Standalone strict-grounding mode & Gemini-app hybrid mode (up to 500 notebooks, 300 sources/notebook; private when chats attached) | **Checkpointed Micro-Batch Semantic Observer** — one Notebook per domain projection (`Host`, `Hospitality Ops`, `Android Edge`, `Case Ledger`) | Bounded fixed-name rolling `.md` blueprints and digests prevent source sprawl past 300 (NotebookLM ingests `.md` sources natively while Gemini Drive tools read both `.cue` and `.md`); **Mind Maps** visualize cross-domain drift & emitter topologies. |
| **Gemini Labs** | **Visual Layout**, **Dynamic View** (web-first under Tools menu; rotating lifecycle; Opal & Gems made by Labs retired 2026-11-17 -> Skills) | **Ephemeral Supervisory Visualization Lens** | Zero durable state: treat Labs views as transient inspection lenses and persist every decision or artifact back to the Drive ledger. |

## 3. Bridging `observerd` (Rust Daemon) <-> Gemini Customize & Labs

1. **Durable Micro-Batch Path (Default, Zero Inbound Ports):** Git -> Drive one-way mirroring (`rclone copy` with `--filter-from ops/rclone/mirror-filter.txt` plus `rclone copyto` for `cue.mod/module.cue` & `CONTRACTS.sha256`, `--tpslimit 4`) keeps Drive `/kernel/` synchronized read-only, while `observerd-sync` runs DuckDB on a `systemd --user` timer (`brain-ledger-digest.timer`) to overwrite bounded rolling Markdown digests (`brains/agy/digests/rolling_digest_latest.md`, `brains/host/digests/telemetry_digest_latest.md`, `brains/android-edge/digests/edge_digest_latest.md`).
2. **Optional Live Read-Only MCP Path (`Customize -> Connectors -> + Custom`):** Expose a minimal read-only Streamable HTTP MCP handler (`observerd mcp-http-ro`) behind an OAuth2-authenticated HTTPS reverse proxy (e.g., Tailscale Funnel + OAuth proxy) returning only redacted metrics, soak-gate counters, quota floors, and blocked-pane states.
3. **Closed-Loop Return Path:** Any architectural drift finding, Mind Map synthesis, or candidate `#SyntheticHypothesis` produced in Gemini / Notebooks is written by `brain-ledger` into `brains/gemini/threads/<thread_id>--<slug>/handoff_<YYYYMMDD-HHMM>.json`. Promoted rules enter `github.com/fatb4f/kernel` via PR -> validated by `just ci` -> vetted by `observerd-guard` + `agy-cue-bridge` in `mode: "shadow"` -> promoted after `#ShadowPromotionGate` passes (`>= 100` samples, `FP=0`, `Leak=0`) and human confirmation.
