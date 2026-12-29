# `agy-cue-bridge/` — Stateless Go `cue edge` Evaluator Sidecar (Phase 2)

Reserved directory for the stateless Go evaluator binary (`agy-cue-bridge`) built against `cuelang.org/go@master` (`cue edge`).

## Planned Responsibilities
- **Zero Mutable State / Zero Actuation:** Loads compiled/embedded CUE modules from `github.com/fatb4f/kernel`, evaluates proposed transitions (`cue.v1.VetTransition`) and shadow promotion gates (`cue.v1.EvalPromotion`), and returns fail-closed verdicts within `<= 150ms` over `stdio` or `0600` UDS (`$XDG_RUNTIME_DIR/agy-cue-bridge.sock`).
- **Gemara Layer 5 & Layer 6 Logs (`github.com/gemaraproj/go-gemara`):**
  - Emit standardized **Gemara Layer 5 Evaluation Logs** for `#ShadowPromotionGate` soak evaluations and `cue.v1.EvalPromotion` checks.
  - Emit standardized **Gemara Layer 6 Enforcement Logs** for `#CueBridgeVerdict` (`allow` / `deny`) decisions.
  - Correlate every log and OTLP span via the Weaver-checked `semconv/` attributes (`gemara.policy.id`, `gemara.control.id`, `gemara.assessment_requirement.id`, `gemara.evaluation.result`, `gemara.enforcement.action`).
- **Digest Pinning:** Expose `cue.v1.Health` reporting `edge_rev` and the active `CONTRACTS.sha256` digest on daemon startup.
