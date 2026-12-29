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

# Full offline CI parity gate
ci: vet lint-scripts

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
