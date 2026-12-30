#!/usr/bin/env bash
# Event-driven one-way Git -> Google Drive contract mirror triggered by kernel-git-sync.path.
# Deduplicates triggers by refs/heads/main SHA under a flock mutex and fails closed via just sync-drive.
set -euo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
REPO_DIR="${KERNEL_REPO_DIR:-$ROOT_DIR}"

RUNTIME_BASE="${XDG_RUNTIME_DIR:-/tmp}"
STATE_BASE="${XDG_STATE_HOME:-$HOME/.local/state}"
RUNTIME_DIR="${AGY_RELAY_RUNTIME_DIR:-${RUNTIME_BASE}/agy-relay}"
STATE_DIR="${AGY_RELAY_STATE_DIR:-${STATE_BASE}/agy-relay}"
LOCK_FILE="${RUNTIME_DIR}/git-sync.lock"
SHA_FILE="${STATE_DIR}/last_synced_main.sha"

FORCE=0
if [ "${1:-}" = "--force" ]; then
	FORCE=1
fi

umask 077
mkdir -p "$RUNTIME_DIR" "$STATE_DIR"

exec 9>"$LOCK_FILE"
if ! flock -w 60 9; then
	echo "ERROR: timed out waiting for ${LOCK_FILE}" >&2
	exit 1
fi

cd "$REPO_DIR"
current_main="$(git rev-parse refs/heads/main)"
last_synced=""
if [ -f "$SHA_FILE" ]; then
	last_synced="$(cat "$SHA_FILE" 2>/dev/null || true)"
fi

if [ "$FORCE" -ne 1 ] && [ -n "$last_synced" ] && [ "$current_main" = "$last_synced" ]; then
	echo "SKIP: refs/heads/main (${current_main:0:12}) already synced and verified"
	exit 0
fi

echo "==> Syncing refs/heads/main (${current_main:0:12}) one-way to Google Drive"
just sync-drive
just verify-drive-parity

tmp_sha="${SHA_FILE}.$$.tmp"
printf '%s\n' "$current_main" > "$tmp_sha"
mv -f "$tmp_sha" "$SHA_FILE"
echo "OK: synced and verified main=${current_main}"
