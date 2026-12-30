# Phase 2 Frozen Wire Contract: `observerd` <-> `agy-cue-bridge` & CLI UDS Protocol

This document freezes the cross-module wire contracts between the Rust `observerd` workspace, the stateless Go `agy-cue-bridge` sidecar (`cuelang.org/go@master` / `cue edge` + `go-gemara`), and the OTel Weaver V2 semantic conventions (`semconv/`).

## 1. `observerd-guard` <-> `agy-cue-bridge` (JSON-RPC 2.0 over NDJSON)

- **Transports:**
  - `stdio` (default when supervised by `observerd-guard`): one compact JSON object per newline (`\n`) on stdin/stdout; diagnostics strictly on stderr.
  - Unix Domain Socket (optional): `--transport uds --socket $XDG_RUNTIME_DIR/agy-cue-bridge.sock` with strict `0600` file permissions.
- **Hard Latency & Fail-Closed Invariant:**
  - Every request is evaluated under `eval_timeout_ms <= 150` (`kernel/projections/host/plant_contract.cue`).
  - Any timeout `> 150ms`, EOF, malformed JSON, JSON-RPC error, or non-zero child exit MUST be coerced by `observerd-guard` into `verdict: "deny"` with `gemara.enforcement.action = "deny"`.

### Request / Response Envelope (JSON-RPC 2.0)

```json
{"jsonrpc":"2.0","id":1,"method":"cue.v1.Health","params":{}}
{"jsonrpc":"2.0","id":1,"result":{"cue_channel":"edge","edge_rev":"95018159ac01","contract_digest":"...","gemara_policy_id":"kernel-osps-baseline-policy"}}
```

### Methods

#### 1.1 `cue.v1.Health`
- **Params:** `{}`
- **Result:**
  ```json
  {
    "cue_channel": "edge",
    "edge_rev": "95018159ac01",
    "contract_digest": "<sha256 of CONTRACTS.sha256>",
    "gemara_policy_id": "kernel-osps-baseline-policy"
  }
  ```

#### 1.2 `cue.v1.VetTransition`
- **Params:**
  ```json
  {
    "fsm": "worker_watchdog | relay_dispatch | pre_tool_guard",
    "current_state": "string",
    "proposed_action": "string",
    "telemetry_snapshot": { "...": "arbitrary structured snapshot or #RelayReady payload" },
    "gemara_control_id": "OSPS-AC-03 (optional)"
  }
  ```
- **Evaluation Rules:**
  - When `fsm == "relay_dispatch"`, unify `telemetry_snapshot` strictly against `observerkernel.#RelayDispatchGate` (`kernel/contracts/relay_contract.cue`).
  - When `fsm == "worker_watchdog"`, enforce `kernel/projections/host/plant_contract.cue` bounds (`turns <= 25`, `respawns <= 2`, `eval_timeout_ms <= 150`, `capture_raw_prompts == false`).
  - When `fsm == "pre_tool_guard"`, reject destructive git/fs actions or raw secret/prompt exfiltration; require explicit approval for `control_gated` actions.
  - Unknown `fsm` or evaluation error MUST fail closed (`verdict: "deny"`).
- **Result:**
  ```json
  {
    "verdict": "allow | deny",
    "contract_digest": "<sha256>",
    "violations": ["..."],
    "enforcement_log": {
      "policy_id": "kernel-osps-baseline-policy",
      "control_id": "OSPS-AC-03",
      "action": "allow | deny",
      "result": "passed | failed",
      "timestamp": "RFC3339",
      "gemara": { "...": "go-gemara Layer 6 EnforcementLog payload" }
    }
  }
  ```
  *(Invariant from `host.#CueBridgeVerdict`: when `verdict == "allow"`, `violations` MUST be `[]`.)*

#### 1.3 `cue.v1.EvalPromotion`
- **Params:**
  ```json
  {
    "rule_id": "host.context.compaction_drift",
    "min_soak_samples": 100,
    "soak_samples": 150,
    "fp_count": 0,
    "hypotheses_run": 2,
    "hypotheses_matched": 2,
    "leaked_synthetic": 0,
    "gemara_control_id": "OSPS-QA-06 (optional)"
  }
  ```
- **Evaluation Rules:**
  - Unifies strictly against `observerkernel.#ShadowPromotionGate` (`kernel/contracts/kernel_contract.cue`): `minSoakSamples >= 100`, `observedSamples >= minSoakSamples`, `realTrafficFalsePos == 0`, `hypothesesRun >= 1`, `hypothesesMatched == hypothesesRun`, `syntheticLeakedToProd == 0`.
- **Result:**
  ```json
  {
    "eligible": true,
    "contract_digest": "<sha256>",
    "violations": [],
    "evaluation_log": {
      "policy_id": "kernel-osps-baseline-policy",
      "control_id": "OSPS-QA-06",
      "assessment_requirement_id": "OSPS-QA-06.01",
      "result": "passed | failed",
      "timestamp": "RFC3339",
      "gemara": { "...": "go-gemara Layer 5 EvaluationLog payload" }
    }
  }
  ```

#### 1.4 `cue.v1.ExportConfig`
- **Params:**
  ```json
  {
    "target": "plant | host_projection | gemini_projection | relay_contract",
    "format": "json | yaml"
  }
  ```
- **Result:**
  ```json
  {
    "content": "<rendered config>",
    "sha256": "<hex sha256 of content>"
  }
  ```

---

## 2. Telemetry & SemConv Alignment (`semconv/`)

- Every `agy-cue-bridge` verdict span (`cue.bridge.vet_transition`, `cue.bridge.eval_promotion`) and `observerd-weaver` live-check finding emits:
  - `gemara.policy.id`
  - `gemara.control.id`
  - `gemara.assessment_requirement.id`
  - `gemara.evaluation.result` (`passed | failed | needs_review | not_applicable`)
  - `gemara.enforcement.action` (`allow | deny | shadow_audit | quarantine_drop`)
- **Quarantine Invariant:** Any span with `agy.synthetic.hypothesis == true` is evaluated by `observerd-weaver` and dropped by `observerd-redact` before `observerd-store` persistence (`syntheticLeakedToProd == 0`).
- **Anti-Recursion Invariant:** Any span with `telemetry.source == "weaver.live_check"` is ignored by all `observerd-weaver` rules.
- **Redaction Invariant:** `capture_raw_prompts: false`; all `#DefaultRedactedKeys` (`gen_ai.prompt`, `gen_ai.completion`, `auth.token`, `authorization`, `password`, `api_key`, `pii.raw`) are scrubbed before storage or export.

---

## 3. `observerd` Multi-Mode CLI <-> Daemon UDS Protocol

- **Socket:** `$XDG_RUNTIME_DIR/observerd.sock` (mode `0600`).
- **Framing:** Single-line NDJSON request -> single-line NDJSON response (`< 5ms` round-trip target on `statusline`).
- **Request Shapes:**
  - `{"op":"statusline"}` -> `{"ok":true,"text":"observerd: ok | turns=0/25 | drops=0 | soak=0","quarantine_drops":0,"blocked_panes":0,"turns":0}`
  - `{"op":"hook","event":"pre-tool|post-tool|stop","payload":{...}}` -> `{"ok":true,"decision":"allow|deny|continue|stop","reason":"..."}`
  - `{"op":"digest","out_path":"..."}` -> `{"ok":true,"markdown":"...","events_summarized":0}`
  - `{"op":"render-md","request":{...}}` -> `{"ok":true,"markdown":"...","template":"..."}`
  - `{"op":"health"}` -> `{"ok":true,"status":"running","bridge_healthy":true,"quarantine_drops":0}`
