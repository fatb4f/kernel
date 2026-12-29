---
schema_version: "brain.v1"
brain: "host"
slug: "external-observer-kernel-blueprint"
title: "External Observer Adaptive Feedback Controller — Kernel Blueprint"
project: "kernel"
category: "engineering"
status: "active"
updated_at: "2026-12-29T15:55:00-05:00"
target_brain: "both"
refs:
  - uri: "brain://host/workstation_blueprint.md"
    rel: "relates_to"
    note: "Host workstation plant instantiated from this kernel"
  - uri: "brain://host/plant_contract.cue"
    rel: "relates_to"
    note: "Host workstation CUE contract"
  - uri: "brain://gemini/c_4c4bfa84ac8a60f1/summary_20261229-0452.md"
    rel: "implements"
    note: "Distills adversarial shadow telemetry and multi-system domain architecture"
artifacts:
  - "kernel_contract.cue"
  - "kernel_blueprint.md"
---

# External Observer Adaptive Feedback Controller — Kernel Blueprint

The **External Observer Adaptive Feedback Controller** is a reusable, domain-agnostic control kernel designed to observe, validate, and safely guide complex multi-system plants—whether a local AI-assisted developer workstation (`projections/host`), a multi-venue hospitality operation (`projections/hospitality-ops-example`), or an evidence/records pipeline (`projections/case-ledger-example`).

## 1. Core Architectural Thesis

A reliable AI-assisted system separates **fast deterministic safety** from **slow semantic reasoning**. Every plant built on this kernel shares the same three-layer data plane and three-loop control plane, swapping only the domain-specific CUE contract pack (`projections/<domain>/`).

## 2. Three-Layer Invariant Separation

1. **Sideband Telemetry & Contract Auditor (`OTel + Weaver V2 live-check + CUE/Gemara-projected Rego`):**
   - Zero-gain auditor (never mutates plant state).
   - Enforces schema validity, enum bounds, `#DefaultRedactedKeys` redaction, Gemara Layer 2/3 control tags (`gemara.*`), and intra-event invariants.
   - Prevents recursion by tagging findings with `telemetry.source = "weaver.live_check"` and short-circuiting on it in all projected rules.
2. **Append-Only Event Bus (`NATS JetStream` leaf/hub or `Kafka/Redpanda`):**
   - Ordered durability, replay, and optional edge-to-cloud live mirroring.
   - Carries OTel `trace_id` on every event so operational telemetry and domain facts remain correlated.
3. **Materialized ACID + BI Store (`Postgres / SQLite + Litestream` + `DuckDB`):**
   - Enforces cross-event stateful atomicity: idempotency keys across restarts, conservation invariants, and point-in-time joins.

## 3. Enforcement Split by Source-of-Truth Ownership

- **External uncontrolled emitters** (POS/fiscal feeds, bank feeds, black-box SaaS/ERPs): **Append-only ingress + eventual reconciliation** into a zero-LLM **Daily Exception Queue**. Never drop real-world facts at ingress and never mutate external air-gapped systems.
- **Internal controlled commands** (workstation actuators, journal drafts, supplier POs, stock adjustments): **Strict pre-commit CUE + ACID enforcement** via proposal-first confirmation surfaces.

## 4. Adversarial Shadow Ratchet

Newly seeded rules or inferred schemas never enter enforcement directly:

1. New rules enter in `mode: "shadow"` (Weaver `improvement` / audit only), excluded from watchdog trip counters.
2. CUE auto-generates `#SyntheticHypothesis` adversarial probes (`must_fire` and `must_ignore`) tagged with `agy.synthetic.hypothesis = true` and dropped at the quarantine sink after `live-check` evaluation.
3. Promotion to `mode: "enforce"` requires passing `#ShadowPromotionGate`: `>= 100` soak samples, `0` real-traffic false positives, `100%` synthetic recall, and `0` quarantine leaks.

## 5. Three-Loop Control Architecture

- **Inner Loop (Autonomous, Zero-UI, Zero-LLM, Fail-Closed):** Rust/Go watchdog probes the telemetry daemon (`otlp_canary`, `live_check_drift`, `heartbeat`, `queue_backpressure`) with hysteresis/cooldowns and consults a stateless `cue edge` evaluator bridge (`<= 150ms`, `fail_closed: true`) before any actuator fires.
- **Supervisory Loop (A2UI 1.0, Human-in-the-Loop, Zero-LLM Hot Path):** Stateless presenter pushes deterministic state diffs and Daily Exception Queue items. Interactive remediation uses `callAgentFunction` bound to `#A2UIRpcBinding` (`confirm: true` mandatory for all `control_gated` actions).
- **Outer Semantic Observer Loop (Gemini Notebooks over Drive Ledger):** Zero-actuation, checkpointed micro-batch reflection over `/External Observer Adaptive Feedback Controller/` rolling Markdown digests and blueprints (`<= 300` sources/notebook; NotebookLM consumes `.md` blueprints and `rolling_digest_latest.md`, while Gemini Drive tools read both `.cue` and `.md`). Produces Mind Maps, cross-brain drift analyses, and candidate `#SyntheticHypothesis` / CUE refinements fed back via `handoff_*.md` for human and inner-loop admission.

## 6. Source-of-Truth & One-Way Drive Mirror Topology

Git (`github.com/fatb4f/kernel`) is the canonical source of truth for executable `.cue` contracts, generic projections, workstation specs, and `CONTRACTS.sha256`. A rate-limited one-way `rclone` mirror pushes clean read-only plain-text copies into Google Drive while leaving Drive-only folders untouched:

```text
/External Observer Adaptive Feedback Controller/
├── kernel/              # One-way Git -> Drive mirror (kernel_contract.cue, blueprints)
├── projections/         # One-way Git -> Drive mirror (host/, gemini/; private projections stay in private repos)
├── host-brain/          # Git -> Drive mirror for plant_contract.cue & workstation_blueprint.md; Drive-only telemetry_digest_latest.md
├── CONTRACTS.sha256     # One-way Git -> Drive SHA-256 digest manifest (SLSA-attested in CI)
├── references/          # Drive-only assimilated ecosystem catalogs & platform guides
├── agy-brain/           # Drive-only Antigravity (agy) thread snapshots & rolling_digest_latest.md
├── gemini-brain/        # Drive-only Gemini thread snapshots & browser-export inbox
└── Private Case Files/  # Drive-only sensitive human_only records (never committed to Git)
```
