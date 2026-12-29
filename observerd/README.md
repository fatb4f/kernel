# `observerd/` — Unified Rust External Observer Daemon Workspace (Phase 2)

Reserved directory for the single Rust Cargo workspace implementing the 8 crates specified in `kernel/daemon_consolidation_contract.cue`:

- `observerd-ingest` (OTLP `:4318`, hook UDS, WezTerm `osc_7501`, quota polling, leaf ingress)
- `observerd-redact` (streaming secret/prompt redaction, `agy.synthetic.hypothesis` quarantine drop, anti-recursion filter)
- `observerd-weaver` (embedded Rust-native OTel Weaver V2 `live-check` validation of Gemara-tagged telemetry, synthetic hypothesis emitter, `#ShadowPromotionGate` soak tracker)
- `observerd-context` (KV-cache attribution, TTFT/turn watchdogs, reversible compaction, SHA-256 `/handoff`)
- `observerd-guard` (supervised Go `agy-cue-bridge` over `stdio` `<= 150ms`, fail-closed PreToolUse guardrails)
- `observerd-store` (SQLite WAL + FTS5 + Litestream + local NATS JetStream leaf bus)
- `observerd-actuate` (fail-closed actuator dispatcher, stateless A2UI 1.0 presenter `:4319`, `< 5ms` statusline)
- `observerd-sync` (DuckDB rolling digest generator + rate-limited `rclone` sync)

## Phase 2 Supply-Chain & Telemetry Hardening Targets
- **Vulnerability Scanning:** Run `osv-scanner` in CI over `Cargo.lock` and Go dependencies.
- **SBOM & Graph Ingestion:** Generate CycloneDX / SPDX SBOMs on release builds for ingestion into GUAC.
- **SLSA L3 & Sigstore Cosign:** Sign release binaries, SBOMs, and container/archive artifacts with keyless Sigstore Cosign + SLSA L3 provenance attestations.
- **Weaver `live-check` Gate:** Validate all emitted `gemara.*` and `agy.*` spans/metrics against `semconv/` before promoting any rule from `mode: "shadow"` to `mode: "enforce"`.
