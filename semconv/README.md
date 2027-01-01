# `semconv/` — OpenTelemetry Weaver V2 Semantic Conventions, Rego Policies & Markdown Templates

This directory houses the **OpenTelemetry Weaver V2** (`definition_manifest/2.0`, `definition/2`) semantic convention registry, fail-closed `after_resolution` Rego policies, and Jinja2 Markdown rendering templates for the External Observer Adaptive Feedback Controller (`github.com/fatb4f/kernel`), aligning runtime telemetry with **OpenSSF Gemara** Layer 2/3/5/6 control, evaluation, and enforcement models.

## 1. Gemara & Bridge Attributes (`semconv/model/gemara_kernel.yaml`)

| OTel Attribute | Type / Scope | Purpose |
| :--- | :--- | :--- |
| `gemara.policy.id` | `string` (Layer 3 `#Policy.metadata.id`) | Ties every evaluated event or verdict to its governing Layer 3 policy (e.g. `kernel-osps-baseline-policy`). |
| `gemara.control.id` | `string` (Layer 2 Control Catalog) | Identifies the control family/ID being evaluated or enforced (e.g. `OSPS-AC-03`, `OSPS-BR-06`, `OSPS-QA-06`). |
| `gemara.assessment_requirement.id` | `string` (Layer 2 Assessment Requirement) | Identifies the exact requirement checked by an automated evaluator or Weaver `live-check` rule. |
| `gemara.evaluation.result` | `enum` (`passed`, `failed`, `needs_review`, `not_applicable`) | Standardized Gemara Layer 5 Evaluation Log outcome attached to OTel telemetry. |
| `gemara.enforcement.action` | `enum` (`allow`, `deny`, `shadow_audit`, `quarantine_drop`) | Standardized Gemara Layer 6 Enforcement Log action emitted by `agy-cue-bridge` or `observerd`. |
| `agy.synthetic.hypothesis` | `boolean` (Quarantine Guard) | Marks adversarial synthetic probes that `observerd-redact` MUST drop before storage/export (`syntheticLeakedToProd == 0`). |
| `agy.hypothesis.id` | `string` (`#SyntheticHypothesis.id`) | Correlates synthetic probe telemetry back to its CUE-defined hypothesis ID. |
| `telemetry.source` | `string` (Anti-Recursion Guard) | Origin marker used for anti-recursion short-circuiting (`telemetry.source != "weaver.live_check"`). |
| `cue.eval.duration_ms` | `double` | Wall-clock CUE edge evaluation latency in milliseconds (`eval_timeout_ms <= 150`). |
| `cue.bridge.fsm` | `enum` (`worker_watchdog`, `relay_dispatch`, `pre_tool_guard`) | Finite state machine domain validated by `cue.v1.VetTransition`. |
| `cue.bridge.contract_digest` | `string` | Deterministic SHA-256 hex digest of `CONTRACTS.sha256` bound to the active contract pack. |
| `cue.bridge.verdict` | `enum` (`allow`, `deny`) | Fail-closed verdict matching `plant.#CueBridgeVerdict.verdict`. |
| `cue.bridge.eligible` | `boolean` | Indicates `#ShadowPromotionGate` eligibility in `cue.v1.EvalPromotion`. |
| `cue.bridge.violation_count` | `int` | Count of CUE unification violations (`0` whenever `cue.bridge.verdict == "allow"`). |
| `observerd.rule.id` | `string` | Stable identifier matching `#PolicyRule.id` / `#ShadowPromotionGate.ruleId`. |
| `observerd.rule.mode` | `enum` (`shadow`, `enforce`) | Active policy rule mode matching `observerkernel.#PolicyRule.mode`. |

## 2. Spans & Metrics (`semconv/model/gemara_kernel.yaml`)

### Spans

| Span Type | Kind | Required Attributes | Purpose |
| :--- | :--- | :--- | :--- |
| `cue.bridge.vet_transition` | `server` | `gemara.policy.id`, `gemara.control.id`, `gemara.assessment_requirement.id`, `gemara.evaluation.result`, `gemara.enforcement.action`, `telemetry.source`, `cue.bridge.fsm`, `cue.bridge.contract_digest`, `cue.bridge.verdict` | Records fail-closed `cue.v1.VetTransition` verdicts and Gemara Layer 6 enforcement outcomes (plus recommended `cue.eval.duration_ms`, `cue.bridge.violation_count` and conditionally required `agy.synthetic.hypothesis` / `agy.hypothesis.id`). |
| `cue.bridge.eval_promotion` | `server` | `gemara.policy.id`, `gemara.control.id`, `gemara.assessment_requirement.id`, `gemara.evaluation.result`, `gemara.enforcement.action`, `telemetry.source`, `observerd.rule.id`, `cue.bridge.contract_digest`, `cue.bridge.eligible` | Records fail-closed `cue.v1.EvalPromotion` `#ShadowPromotionGate` evaluations and Gemara Layer 5 outcomes (plus recommended `cue.eval.duration_ms`, `cue.bridge.violation_count`). |

### Metrics

| Metric Name | Instrument | Unit | Required / Key Attributes | Purpose |
| :--- | :--- | :--- | :--- | :--- |
| `observerd.redact.quarantine_drops` | `counter` | `{span}` | `agy.synthetic.hypothesis`, `gemara.enforcement.action`, `telemetry.source` (recommended: `agy.hypothesis.id`) | Tracks synthetic hypothesis spans dropped at the `observerd-redact` quarantine sink (`syntheticLeakedToProd == 0`). |
| `observerd.weaver.shadow_soak_samples` | `counter` | `{sample}` | `observerd.rule.id`, `observerd.rule.mode`, `gemara.evaluation.result`, `telemetry.source` (recommended: `gemara.control.id`) | Tracks non-synthetic live telemetry observations accumulated toward `#ShadowPromotionGate` (`>= 100` soak samples). |

## 3. Brain Ledger & Workspace Binding Semantic Conventions (`semconv/model/brain_ledger.yaml`)

Aligned 1-to-1 with `kernel/contracts/brain_ledger_schema.cue` and `kernel/contracts/workspace_binding_schema.cue` (`v1.1.0-edge`), defining bounded enums and strings for `brain.namespace`, `brain.project`, `brain.thread.id`, `brain.slug`, `brain.category`, `brain.status`, `brain.target`, `observer.domain`, `cue.contract_rev`, `brain.schema_version` (`brain.v1`, `brain.workspace.v1`, `brain.workspace_manifest.v1`), `brain.author` (`gemini`, `agy`, `host`, `human`), `review.turn_kind` (`proposal`, `review`, `rebuttal`, `decision`, `summary`), `review.verdict` (`approve`, `converged`, `needs_revision`, `block`, `abstain`), `review.round` (`int`, `1..2`), `agy.surface` (`cli`, `ide`, `desktop`, `web`, `cloud`), and `brain.github.kind` (`discussion`, `issue`, `rfc`).

## 4. Fail-Closed Rego Policies (`semconv/policies/kernel_invariants.rego`)

Evaluated automatically by Weaver `after_resolution` across both default resolved (V1 view) and `--v2` materialized views:

| Policy Violation ID | Enforced Invariant |
| :--- | :--- |
| `kernel_forbidden_redacted_attribute` | Rejects any attribute matching `observerkernel.#DefaultRedactedKeys` (`gen_ai.prompt`, `gen_ai.completion`, `auth.token`, `authorization`, `password`, `api_key`, `pii.raw`, case-insensitive) from being defined in the SemConv registry. |
| `kernel_cue_bridge_missing_required_attribute` | Requires every span in `cue.bridge.*` to declare `gemara.policy.id`, `gemara.control.id`, `gemara.assessment_requirement.id`, `gemara.evaluation.result`, `gemara.enforcement.action`, and `telemetry.source` with `requirement_level: required`. |
| `kernel_missing_quarantine_attribute` | Requires `agy.synthetic.hypothesis` (`boolean`) to be declared so synthetic quarantine isolation is always schema-backed. |
| `kernel_missing_antirecursion_attribute` | Requires `telemetry.source` (`string`) to be declared so Weaver live-check anti-recursion (`telemetry.source != "weaver.live_check"`) is always schema-backed. |

## 5. Weaver Jinja2 Markdown Templates (`semconv/templates/`)

Aligned with `observerkernel.#BrainLedgerEntry` and `observerkernel.#MarkdownRenderRequest` (`kernel/brain_ledger_schema.cue`) for on-demand rendering via `observerd render-md` (MiniJinja) or `weaver registry generate`:

| Template | Input | Output & Invariants |
| :--- | :--- | :--- |
| `semconv/templates/brain_ledger_v1.md.j2` | Single `brain.v1` JSON snapshot (`#BrainLedgerEntry`) | Clean Markdown document with YAML frontmatter, Context & Goal, Decisions & Outputs, Cross-References & Artifacts, Next Actions, and redacted SemConv attributes. |
| `semconv/templates/github_discussion.md.j2` | `kernel-brain` JSON snapshot (`#BrainLedgerEntry` + optional `#GitHubConversationTarget`) | GitHub Flavored Markdown body for `go-github` Discussions/Issues/RFCs with machine-readable idempotency header comment and strict `#DefaultRedactedKeys` scrubbing. |
| `semconv/templates/notebook_digest.md.j2` | Bounded list of `brain.v1` JSON snapshots | Compact rolling Markdown digest for NotebookLM enforcing the `<= 300` source cap (`#OuterNotebookObserver.maxSources`), cap-truncation notice, index table, and `#DefaultRedactedKeys` scrubbing. |

## 6. Validation Gate & Live Shadow Pipeline

1. **Static Registry + Rego Policy Gate (`weaver 0.30.0`):**
   ```bash
   weaver registry check --future -r semconv/ -p semconv/policies/
   weaver registry check --future --v2 -r semconv/ -p semconv/policies/
   ```
2. **Live Shadow Auditing (`weaver registry live-check`):**
   - Stream live OTLP telemetry (`127.0.0.1:4318`) and synthetic `#SyntheticHypothesis` probes into `observerd-weaver` (`weaver registry live-check -r semconv/`).
   - Enforce anti-recursion (`telemetry.source != "weaver.live_check"`), drop synthetic spans at `observerd-redact` (`observerd.redact.quarantine_drops`), and track soak samples (`observerd.weaver.shadow_soak_samples >= 100`, `FP == 0`, `recall == 100%`, `leak == 0`) before calling `cue.v1.EvalPromotion`.
