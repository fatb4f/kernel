set shell := ["bash", "-euo", "pipefail", "-c"]

# List available recipes
default:
    @just --list

# Format all CUE files canonically
fmt:
    find kernel tests/fixtures -name '*.cue' -print0 | xargs -0 cue fmt

# Regenerate deterministic CONTRACTS.sha256 manifest
digest:
    python3 scripts/contract_digest.py --write

# Verify CONTRACTS.sha256 matches canonical tracked contracts and blueprints
check-digest:
    python3 scripts/contract_digest.py --check

# Run full CUE edge, Gemara Layer 3 policy, negative fixtures, digest, and optional Weaver/agy-admin checks
vet:
    bash scripts/vet_all.sh

# Lint shell scripts with shellcheck
lint-scripts:
    shellcheck scripts/*.sh

# Run offline deterministic smoke tests for the stateless agy client relay
relay-smoke:
    bash scripts/relay_smoke.sh

# Full offline CI parity gate
ci: vet lint-scripts relay-smoke

# Alias for 4-verb baseline compatibility (status, check, diagnose, fmt)
check: ci

# Concise repository, worktree, and contract digest status (4-verb baseline)
status:
    git status -sb
    git worktree list
    just check-digest

# Run host toolchain, policy overlay, and OTel SemConv diagnostics (4-verb baseline)
diagnose:
    agy-admin doctor --surface=auto --json --workspace .
    just check-semconv

# Run Go agy-cue-bridge vet, race-enabled unit tests, and build all binaries
test-bridge:
    cd agy-cue-bridge && go vet ./... && go test -race -count=1 ./... && go build ./...

# Run Rust observerd format, strict clippy, and unit/integration tests
test-observerd:
    cd observerd && cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace

# Build real agy-cue-bridge and run full cross-binary Go + Rust E2E suite
test-e2e-bridge:
    tmpbin="$(mktemp -d)/agy-cue-bridge"; trap 'rm -rf "$(dirname "$tmpbin")"' EXIT; (cd agy-cue-bridge && go build -o "$tmpbin" ./cmd/agy-cue-bridge) && (cd observerd && AGY_CUE_BRIDGE_BIN="$tmpbin" cargo test --workspace)

# Validate OTel Weaver V2 semconv registry & Rego policies (default + --v2)
check-semconv:
    weaver registry check --future -r semconv/ -p semconv/policies/
    weaver registry check --future --v2 -r semconv/ -p semconv/policies/

# Full Phase 2 local verification gate (contracts + bridge + observerd fmt/clippy + cross-binary E2E + semconv)
ci-phase2: ci test-bridge test-observerd test-e2e-bridge check-semconv

# Verify portable systemd --user unit syntax (local Linux host)
verify-systemd:
    systemd-analyze --user verify ops/systemd/*.slice ops/systemd/*.service ops/systemd/*.path

# Install/link portable systemd --user units into ~/.config/systemd/user/
install-systemd:
    bash scripts/install_systemd.sh

# Install/link and enable kernel-git-sync.path + agy-relay.path
enable-systemd:
    bash scripts/install_systemd.sh --enable

# Show stateless relay queue, approval backlog, and systemd unit status
relay-status:
    bash scripts/agy_relay.sh status

# Approve a pending human-confirmation relay sentinel by job_id
relay-approve job_id:
    bash scripts/agy_relay.sh approve "{{job_id}}"

# Preview one-way Git -> Drive rclone mirror without modifying Drive
sync-drive-dry:
    bash scripts/sync_drive.sh --dry-run

# Apply fail-closed, rate-limited one-way Git -> Drive rclone mirror
sync-drive: ci
    bash scripts/sync_drive.sh --apply

# Verify 100% SHA-256 parity between CONTRACTS.sha256 and Drive mirrors
verify-drive-parity:
    bash scripts/sync_drive.sh --verify

# Verify gittuf path-level signed Git policy on main
gittuf-verify:
    gittuf verify-ref main --verbose
