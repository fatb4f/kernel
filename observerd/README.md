# `observerd/` — Unified Rust External Observer Daemon Workspace (Phase 2)

Single Rust Cargo workspace (`edition = "2024"`, `resolver = "3"`, `unsafe_code = "deny"`) implementing the 8 library crates and multi-mode CLI binary specified in [`kernel/daemon_consolidation_contract.cue`](../kernel/daemon_consolidation_contract.cue).

## Workspace Crates

| Crate | Path | Responsibility |
| --- | --- | --- |
| `observerd-ingest` | `crates/observerd-ingest` | Loopback OTLP HTTP/JSON (`127.0.0.1:4318`) receiver, strict `0600` UDS NDJSON control server (`$XDG_RUNTIME_DIR/observerd.sock`), and WezTerm `wezterm-attention.json` reader. |
| `observerd-redact` | `crates/observerd-redact` | Streaming scrubber enforcing `capture_raw_prompts: false` and `#DefaultRedactedKeys`, hard quarantine drop on `agy.synthetic.hypothesis == true`, and anti-recursion detection for `telemetry.source == "weaver.live_check"`. |
| `observerd-weaver` | `crates/observerd-weaver` | Weaver V2 (`definition/2`) SemConv awareness, anti-recursive live-check evaluator, `#SyntheticHypothesis` emitter, `#ShadowPromotionGate` soak tracker, and redacted Markdown renderer (`observerd render-md`). |
| `observerd-context` | `crates/observerd-context` | Turn-count watchdog (`max_turns <= 25`), 5-way KV-cache cold-break attribution, 260k/300k TTFT tracker, and SHA-256 revision-pinned handoff metadata helper (`observerd hook post-tool`). |
| `observerd-guard` | `crates/observerd-guard` | Supervised `agy-cue-bridge` JSON-RPC 2.0 `stdio` client with a hard `<= 150ms` timeout (coercing any timeout/EOF/malformed JSON/exit to fail-closed `verdict: "deny"` with `gemara.enforcement.action = "deny"`) + deterministic `observerd hook pre-tool` destructive git/fs/secret blocker. |
| `observerd-store` | `crates/observerd-store` | Bundled SQLite WAL + FTS5 local ledger (`events`, `shadow_soak`, `lessons`) with idempotency keys, `trace_id` correlation, and defense-in-depth rejection of `agy.synthetic.hypothesis == true`. |
| `observerd-actuate` | `crates/observerd-actuate` | Sub-5ms `observerd statusline` formatter, observe-only/dry-run Slice 1 actuator boundary, and read-only A2UI 1.0 status HTTP endpoint (`127.0.0.1:4319/a2ui`). |
| `observerd-sync` | `crates/observerd-sync` | Bounded, redacted rolling Markdown digest generator (`observerd digest`) and rate-limited dry-run safe `rclone` sync seam. |
| `observerd` (bin) | `bin/observerd` | Single multi-mode binary exposing all 8 CLI entrypoints. |

## Build, Lint & Test

```bash
cd observerd
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

### Optional Live `agy-cue-bridge` Integration Test

When the stateless Go `agy-cue-bridge` binary is built, run the full cross-language end-to-end test (`cue.v1.Health`, `cue.v1.VetTransition`, `cue.v1.EvalPromotion`):

```bash
cd observerd
AGY_CUE_BRIDGE_BIN=../agy-cue-bridge/agy-cue-bridge \
  cargo test --workspace optional_live_agy_cue_bridge_e2e -- --nocapture
```

## Multi-Mode CLI Usage

```bash
# 1. Start unified daemon (loopback OTLP :4318, read-only A2UI :4319, 0600 UDS)
observerd daemon \
  --otlp-addr 127.0.0.1:4318 \
  --a2ui-addr 127.0.0.1:4319 \
  --socket "$XDG_RUNTIME_DIR/observerd.sock" \
  --semconv-dir ../semconv

# 2. Fail-closed PreToolUse guard (reads JSON from stdin or --payload; exits 2 on deny)
observerd hook pre-tool --payload '{"tool_name":"run_command","command":"git status"}'

# 3. PostToolUse turn watchdog + KV-cache + SHA-256 handoff metadata
observerd hook post-tool --payload '{"session_id":"s1","context_tokens":42000,"ttft_ms":900}'

# 4. Session stop hook
observerd hook stop --payload '{"session_id":"s1"}'

# 5. Sub-5ms CLI statusline (synchronous UDS round-trip, no Tokio startup)
observerd statusline

# 6. Minimal read-only MCP stdio server (get_rolling_digest, get_shadow_gate_status, get_quota_and_attention)
observerd mcp-stdio

# 7. Bounded redacted rolling Markdown digest
observerd digest --out /tmp/rolling_digest.md

# 8. On-demand safe redacted Markdown rendering from #MarkdownRenderRequest JSON
observerd render-md --request ./render_request.json
```

## Phase 2 Supply-Chain & Telemetry Hardening Targets
- **Vulnerability Scanning:** Run `osv-scanner` in CI over `Cargo.lock` and Go dependencies.
- **SBOM & Graph Ingestion:** Generate CycloneDX / SPDX SBOMs on release builds for ingestion into GUAC.
- **SLSA L3 & Sigstore Cosign:** Sign release binaries, SBOMs, and container/archive artifacts with keyless Sigstore Cosign + SLSA L3 provenance attestations.
- **Weaver `live-check` Gate:** Validate all emitted `gemara.*` and `agy.*` spans/metrics against `semconv/` before promoting any rule from `mode: "shadow"` to `mode: "enforce"`.
