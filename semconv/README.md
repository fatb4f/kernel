# `semconv/` — OpenTelemetry Weaver V2 Semantic Conventions & Gemara Alignment

This directory houses the **OpenTelemetry Weaver V2** (`definition_manifest/2.0`, `definition/2`) semantic convention registry for the External Observer Adaptive Feedback Controller, aligning runtime telemetry with **OpenSSF Gemara** Layer 2/3/5/6 control, evaluation, and enforcement models.

## Gemara <-> OTel Semantic Convention Mapping

| OTel Attribute (`semconv/model/gemara_kernel.yaml`) | Gemara Layer & Concept | Purpose |
| :--- | :--- | :--- |
| `gemara.policy.id` | Layer 3 (`#Policy.metadata.id`) | Ties every evaluated event or verdict to its governing Layer 3 policy (e.g. `kernel-osps-baseline-policy`). |
| `gemara.control.id` | Layer 2 Control Catalog | Identifies the control family/ID being evaluated or enforced (e.g. `OSPS-AC-03`, `OSPS-BR-06`, `OSPS-QA-06`). |
| `gemara.assessment_requirement.id` | Layer 2 Assessment Requirement | Identifies the exact requirement checked by an automated evaluator or Weaver `live-check` rule. |
| `gemara.evaluation.result` | Layer 5 Evaluation Log | Bounded enum (`passed`, `failed`, `needs_review`, `not_applicable`) emitted on every shadow or enforced check. |
| `gemara.enforcement.action` | Layer 6 Enforcement Log | Bounded enum (`allow`, `deny`, `shadow_audit`, `quarantine_drop`) emitted by `agy-cue-bridge` / `observerd`. |
| `agy.synthetic.hypothesis` | Adversarial Shadow Quarantine | Boolean marker forcing `observerd-redact` to drop synthetic probes before production sinks (`syntheticLeakedToProd: 0`). |
| `agy.hypothesis.id` | `#SyntheticHypothesis.id` | Correlates synthetic probe telemetry back to its CUE-defined hypothesis ID. |
| `telemetry.source` | Anti-Recursion Guard | All projected rules short-circuit on `telemetry.source != "weaver.live_check"`. |

## Brain Ledger Semantic Conventions (`semconv/model/brain_ledger.yaml`)

Aligned 1-to-1 with `kernel/brain_ledger_schema.cue` (`v1.1.0-edge`), defining bounded enums and strings for `brain.namespace`, `brain.project`, `brain.thread.id`, `brain.slug`, `brain.category`, `brain.status`, `brain.target`, `observer.domain`, and `cue.contract_rev`. Weaver Jinja2 Markdown templates (`*.md.j2`) are scheduled for Phase 2 Wave 1 alongside `observerd render-md` / `cue.v1.RenderMarkdown`.

## Validation & Phase 2 Rego Projection Pipeline

1. **Static Registry Validation (Phase 1 — active locally with `weaver 0.30.0`):**
   ```bash
   weaver registry check --future -r semconv/
   ```
2. **CUE/Gemara-Projected Rego Policies (Phase 2):**
   - Project `#PolicyRule` definitions from `kernel/` + `projections/` + `policy/kernel-policy.yaml` into Rego policies consumed by Weaver.
   - Enforce anti-recursion (`telemetry.source != "weaver.live_check"`), `#DefaultRedactedKeys` scrubbing, and `gemara.*` tag presence on every verdict span.
3. **Live Shadow Auditing (`weaver registry live-check`, Phase 2):**
   - Stream live OTLP telemetry (`127.0.0.1:4318`) and synthetic `#SyntheticHypothesis` probes into `observerd-weaver` (`weaver registry live-check -r semconv/`).
   - Track soak samples (`>= 100`), real-traffic false positives (`0`), synthetic recall (`100%`), and quarantine leaks (`0`) before calling `cue.v1.EvalPromotion`.
