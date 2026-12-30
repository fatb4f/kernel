---
name: kernel-contract-reviewer
description: Read-only audit of proposed CUE contracts, domain projections, #ShadowPromotionGate math, #RelayReady/#RelayDispatchGate sentinels, #BrainLedgerEntry JSON schemas, Weaver V2 Rego policies, and public repository hygiene.
version: 1.1.0-edge
actuation_scope: readonly_review
invocation:
  - "/"
  - "@"
stackable: true
---

# Kernel Contract Reviewer (`kernel-contract-reviewer`)

Read-only review skill for auditing proposed changes to `github.com/fatb4f/kernel` and downstream domain projections before PR merge or `#ShadowPromotionGate` promotion.

## Scope & Guardrails
- **Strictly read-only:** Never mutate Git branches, Drive-mirrored contracts, or host runtime state. Return structured review findings or stage a proposal via `gemini-brain/threads/handoff_<YYYYMMDD-HHMM>.json` (`target_brain: "agy"`).
- **Source of Truth:** Treat Git (`github.com/fatb4f/kernel`) as canonical for `kernel/`, `projections/{host,gemini}/`, `host-brain/{plant_contract.cue,relay_contract.cue,workstation_blueprint.md}`, `policy/`, `semconv/`, and `CONTRACTS.sha256`.

## Audit Checklist

1. **CUE Edge & Module Packaging (`cue.mod/module.cue`):**
   - Verify `language.version: "v0.19.0"` (`cue edge`) and proper cross-package imports (`package host` / `package gemini` importing `github.com/fatb4f/kernel/kernel:observerkernel`).
   - Confirm no Phase 1/1.5 structures were dropped (`#PolicyRule.gemaraControlId?`, `host_runtime_bindings`, `#GeminiCustomizeLabsCatalog`).
   - Confirm canonical filenames are upgraded in-place (never version-suffixed duplicates like `*_v1.1.0.cue`).
2. **Adversarial Shadow Ratchet (`#ShadowPromotionGate`):**
   - Every seeded rule starts in `mode: "shadow"` with `antiRecursionGuard: "telemetry.source != \"weaver.live_check\""`.
   - Promotion to `mode: "enforce"` requires `minSoakSamples >= 100`, `observedSamples >= minSoakSamples`, `realTrafficFalsePos == 0`, `hypothesesRun >= 1`, `hypothesesMatched == hypothesesRun`, and `syntheticLeakedToProd == 0`.
3. **Gemara vs. Weaver Layer Split:**
   - Verify `gemaraProjection.hotPathAllowed == false` and `gemara_hot_path == false` (Layer 4 watchdogs stay inside `observerd` + OTel Weaver V2 `<= 150ms`; Gemara L2–3/L5–7 stays at `observerd-sync` / CI / audit boundaries).
   - Verify `semconv/policies/kernel_invariants.rego` enforces forbidden `#DefaultRedactedKeys`, required `gemara.*` attributes on `cue.bridge.*` spans, `agy.synthetic.hypothesis` (boolean), and `telemetry.source` (string).
4. **Relay & Ledger Contracts:**
   - Verify `#RelayReady` / `#RelayDispatchGate` (`host-brain/relay_contract.cue`): `hop_count < max_hops`, `mutating`/`phase_boundary` requires `requires_human_confirm: true` + `approved_by`/`approved_at`, sanitized `brain://` `.json`/`.md` URIs only.
   - Verify `#BrainLedgerEntry` (`kernel/brain_ledger_schema.cue`): RFC3339 `time.Time` timestamps, canonical `application/json`, `codeWorkspaceFs: "local_posix"`, and `mutateKernelOnSync: false`.
5. **Public Hygiene & Supply-Chain Integrity:**
   - Zero local home paths, personal emails, private business/case names (only `hospitality-ops-example`, `case-ledger-example`, `Private Case Files/`), or Google Drive folder IDs in tracked files.
   - All GitHub Actions pinned to full 40-character commit SHAs with top-level `permissions: {}`.
   - `CONTRACTS.sha256` updated via `just digest` and `just ci-phase2` green.
