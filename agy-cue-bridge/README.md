# `agy-cue-bridge/` — Stateless Go `cue edge` Evaluator Sidecar (Phase 2)

Stateless Go evaluator sidecar built against `cuelang.org/go` (`cue edge`, `language.version: "v0.19.0"`) and `github.com/gemaraproj/go-gemara` (`v0.13.0`).

Implements the frozen Phase 2 NDJSON JSON-RPC 2.0 wire contract defined in [`kernel/specs/bridge-protocol.md`](../kernel/specs/bridge-protocol.md).

## Capabilities

- **Zero Mutable State / Zero Actuation:** Pre-loads and caches compiled CUE instances (`./kernel/contracts`, `./kernel/projections/host`, `./kernel/projections/gemini`) at startup and pins `contract_digest` to the SHA-256 of `CONTRACTS.sha256`.
- **Hard Latency & Fail-Closed Ceiling:** Evaluates every RPC inside `context.WithTimeout` capped to `10..150ms` (`kernel/projections/host/plant_contract.cue`). Any timeout, unknown FSM, or CUE evaluation failure fails closed with `verdict: "deny"` (or `eligible: false`).
- **JSON-RPC 2.0 Methods (`stdio` or `0600` UDS):**
  - `cue.v1.Health` — reports `cue_channel: "edge"`, `edge_rev`, `contract_digest`, and `gemara_policy_id`.
  - `cue.v1.VetTransition` — evaluates `relay_dispatch` (`observerkernel.#RelayDispatchGate`), `worker_watchdog` (`turns <= 25`, `respawns <= 2`, `eval_timeout_ms <= 150`, `capture_raw_prompts == false`), and `pre_tool_guard` (blocks destructive git/fs commands, `#DefaultRedactedKeys` secret/prompt keys, and unapproved `control_gated` actions).
  - `cue.v1.EvalPromotion` — unifies strictly against `observerkernel.#ShadowPromotionGate` (`minSoakSamples >= 100`, `observedSamples >= minSoakSamples`, `realTrafficFalsePos == 0`, `hypothesesRun >= 1`, `hypothesesMatched == hypothesesRun`, `syntheticLeakedToProd == 0`).
  - `cue.v1.ExportConfig` — exports `plant`, `host_projection`, `gemini_projection`, or `relay_contract` as `json` or `yaml` with `sha256`.
- **Gemara Layer 5 & Layer 6 Logs (`go-gemara`):**
  - `cue.v1.EvalPromotion` emits a real `gemara.EvaluationLog` (Layer 5).
  - `cue.v1.VetTransition` emits a real `gemara.EnforcementLog` (Layer 6).
- **Optional Non-Blocking OTLP/HTTP JSON Spans:** When `--otlp-endpoint` is set (e.g. `http://127.0.0.1:4318`), asynchronously posts `cue.bridge.vet_transition` and `cue.bridge.eval_promotion` spans carrying `gemara.policy.id`, `gemara.control.id`, `gemara.assessment_requirement.id`, `gemara.evaluation.result`, and `gemara.enforcement.action` without blocking the hot evaluation path or emitting redacted keys.

## Build, Run & Test

```bash
cd agy-cue-bridge

# Vet and run full race-enabled test suite
go vet ./...
go test -race -v ./...

# Build binary
go build ./cmd/agy-cue-bridge
```

### Stdio Transport (Default)

```bash
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"cue.v1.Health","params":{}}' \
  | ./agy-cue-bridge --contracts-dir ..
```

### Unix Domain Socket Transport (`0600`)

```bash
./agy-cue-bridge \
  --transport uds \
  --socket "${XDG_RUNTIME_DIR}/agy-cue-bridge.sock" \
  --contracts-dir .. \
  --timeout-ms 150 \
  --otlp-endpoint http://127.0.0.1:4318
```

### CLI Flags

| Flag | Default | Description |
| --- | --- | --- |
| `--transport` | `stdio` | Transport mode: `stdio` or `uds` |
| `--socket` | `$XDG_RUNTIME_DIR/agy-cue-bridge.sock` | UDS path when `--transport=uds` (strictly `0600`, cleans stale sockets) |
| `--contracts-dir` | auto (`.` or `..`) | Kernel repo root containing `CONTRACTS.sha256` and `cue.mod/module.cue` |
| `--timeout-ms` | `150` | Per-RPC evaluation timeout in ms (clamped to `10..150`) |
| `--otlp-endpoint` | `""` (disabled) | Optional non-blocking OTLP HTTP/JSON traces endpoint (e.g. `http://127.0.0.1:4318`) |
| `--policy-id` | `kernel-osps-baseline-policy` | Gemara Layer 3 policy ID |
