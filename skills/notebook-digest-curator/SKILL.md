---
name: notebook-digest-curator
description: Curates bounded rolling Markdown digests (<= 300 sources per Notebook) from canonical brain.v1 JSON snapshots via Weaver Jinja2 templates, runs cross-brain drift reviews, and drafts candidate #SyntheticHypothesis tests.
version: 1.1.0-edge
actuation_scope: gdrive_ledger_only
invocation:
  - "/"
  - "@"
stackable: true
---

# Notebook Digest Curator (`notebook-digest-curator`)

Outer-loop curation skill keeping Gemini Notebooks bounded (`<= 300` sources per Notebook) while feeding high-signal rolling Markdown digests and drift hypotheses back to the local workstation through fail-closed handoffs.

## Scope & Guardrails
- **Zero host actuation:** Never invoke host actuators or edit Git-mirrored `/kernel/` specs directly in Drive.
- **Read-only mirror respect:** Treat `brains/agy/` and the Git-mirrored `/kernel/` pillar as strictly read-only from cloud Gemini sessions.
- **Source cap discipline (`<= 300`):** Always overwrite fixed-name rolling digests (`brains/agy/digests/rolling_digest_latest.md`, `brains/host/digests/telemetry_digest_latest.md`, `brains/android-edge/digests/edge_digest_latest.md`) instead of adding unbounded dated files as Notebook sources.

## Procedure

1. **Collect Canonical JSON Inputs:**
   - Gather recent `summary_*.json` and `handoff_*.json` entries conforming to `kernel/contracts/brain_ledger_schema.cue` (`#BrainLedgerEntry`) across `brains/agy/threads/`, `brains/gemini/threads/`, and `brains/kernel/threads/`.
   - Confirm all inputs carry valid RFC3339 `updated_at` timestamps and contain zero `#DefaultRedactedKeys` secrets or raw prompts.
2. **Render Bounded Markdown via Weaver Jinja2:**
   - Build a `#MarkdownRenderRequest` targeting `semconv/templates/notebook_digest.md.j2` (`max_sources <= 300`, `redact_keys: #DefaultRedactedKeys`) via `observerd render-md` or `cue.v1.RenderMarkdown`.
   - Keep each Notebook corpus aligned to its `#GeminiNotebookDomainPack` (`kernel/projections/gemini/gemini_projection.cue`), ensuring `containsChats: false` whenever `shareable: true`.
3. **Run Drift Review & Hypothesis Synthesis:**
   - Compare rendered rolling digests against mirrored `kernel/specs/kernel_blueprint.md`, `kernel/specs/daemon_consolidation_blueprint.md`, and `kernel/projections/host/workstation_blueprint.md`.
   - Identify telemetry blind spots, rule drift, or compaction/TTFT regressions.
   - Draft candidate `#SyntheticHypothesis` payloads (`agy.synthetic.hypothesis: true`, explicit `must_fire` or `must_ignore` expectation, targeting a declared `#PolicyRule.id`).
4. **Emit Closed-Loop Handoff (`application/json`):**
   - Publish proposals strictly to `brains/gemini/threads/<thread_id>--<slug>/handoff_<YYYYMMDD-HHMM>.json` conforming to `#BrainLedgerEntry` (`status: "handoff"`, `target_brain: "agy"`).
   - Never promote a candidate rule directly to `mode: "enforce"`; all proposed rules enter `mode: "shadow"` and must pass `#ShadowPromotionGate` + human confirmation via PR.
