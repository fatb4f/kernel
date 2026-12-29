# AGENTS.md — `github.com/fatb4f/kernel` Governance & Git/Drive Boundary

## 1. Source-of-Truth Invariants
- **Git is the single source of truth** for `cue.mod/module.cue`, `kernel/`, `projections/host/`, `projections/gemini/`, `host-brain/plant_contract.cue`, `host-brain/workstation_blueprint.md`, `policy/kernel-policy.yaml`, `semconv/`, and `CONTRACTS.sha256`.
- **Google Drive is strictly Drive-only** for `agy-brain/`, `gemini-brain/`, `references/` (large assimilated summaries), `host-brain/telemetry_digest_latest.md`, and private case files. Never commit Drive-only runtime logs, personal case files, or real Drive folder IDs to this public repository.
- **One-way sync only (Git -> Drive):** Never edit `.cue` contracts or blueprints in Google Drive. Always edit in Git, run `just digest && just ci`, merge via PR, and mirror one-way with `just sync-drive && just verify-drive-parity`.

## 2. Toolchain & Validation Gate
- Primary CUE toolchain: **`cue edge`** (`cuelang.org/go/cmd/cue@master`, `language.version: "v0.19.0"`).
- Per-workspace `agy-admin` guard overlay (`.agents/agy-admin.cue`) is validated independently by `agy-admin policy check` (embedded CUE `v0.18.1`) and enforces `gdriveMode: "readonly-only"` post-cutover.
- Always run `just ci` before committing or mirroring. It verifies:
  1. `cue fmt --check`
  2. `cue vet -c ./kernel ./projections/host ./projections/gemini ./host-brain ./tests/fixtures/positive`
  3. `cue vet -c -d '#Policy' github.com/gemaraproj/gemara@v1 policy/kernel-policy.yaml`
  4. All adversarial fixtures in `tests/fixtures/negative/*.cue` fail closed
  5. `CONTRACTS.sha256` deterministic digest parity
  6. `weaver registry check --future -r semconv/` (when `weaver` is installed) and `agy-admin policy check`
  7. `shellcheck scripts/*.sh`

## 3. Public Hygiene & Security
- Keep all GitHub Actions pinned to full 40-character commit SHAs with top-level `permissions: {}`.
- Never place personal names, emails, private repository names, local home directory paths, or real Google Drive folder IDs in tracked files.
