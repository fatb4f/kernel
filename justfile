set shell := ["bash", "-euo", "pipefail", "-c"]

# List available recipes
default:
    @just --list

# Format all CUE files canonically
fmt:
    find kernel projections host-brain tests/fixtures -name '*.cue' -print0 | xargs -0 cue fmt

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
