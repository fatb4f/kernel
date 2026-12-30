#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

REMOTE="${RCLONE_REMOTE:-gdrive-kernel:}"
FILTER_FILE="ops/rclone/mirror-filter.txt"
MODE="dry-run"

case "${1:-}" in
	""|--dry-run)
		MODE="dry-run"
		;;
	--apply)
		MODE="apply"
		;;
	--verify)
		MODE="verify"
		;;
	*)
		echo "Usage: $0 [--dry-run | --apply | --verify]" >&2
		exit 2
		;;
esac

RCLONE_COMMON_FLAGS=(
	--drive-skip-gdocs
	--tpslimit 4
	--tpslimit-burst 8
	--drive-pacer-min-sleep 100ms
	--drive-pacer-burst 50
	--retries 5
	--low-level-retries 10
	--retries-sleep 5s
)

# Map Git-relative canonical paths to the 3-pillar Drive layout under <REMOTE>kernel/.
# Keeps cue.mod/ and CONTRACTS.sha256 at Git root while keeping Drive root strictly 3 folders (kernel/, brains/, projects/).
remote_path_for_local() {
	local rel_path="$1"
	case "$rel_path" in
		kernel/*)
			printf '%s\n' "$rel_path"
			;;
		cue.mod/module.cue|CONTRACTS.sha256)
			printf 'kernel/%s\n' "$rel_path"
			;;
		*)
			echo "ERROR: unmapped canonical mirror path: ${rel_path}" >&2
			return 1
			;;
	esac
}

if [ "$MODE" = "verify" ]; then
	echo "==> Verifying SHA-256 parity between CONTRACTS.sha256 and ${REMOTE}kernel/"
	python3 scripts/contract_digest.py --check
	failed=0
	while read -r expected_hash rel_path; do
		[ -z "$expected_hash" ] && continue
		remote_rel="$(remote_path_for_local "$rel_path")"
		remote_hash="$(rclone cat "${REMOTE}${remote_rel}" "${RCLONE_COMMON_FLAGS[@]}" | sha256sum | awk '{print $1}')"
		if [ "$remote_hash" != "$expected_hash" ]; then
			echo "MISMATCH: ${rel_path} -> ${remote_rel} (local=${expected_hash} remote=${remote_hash})" >&2
			failed=1
		else
			echo "  MATCH: ${rel_path} -> ${remote_rel} (${remote_hash:0:12}...)"
		fi
	done < CONTRACTS.sha256

	# Also verify CONTRACTS.sha256 itself matches at <REMOTE>kernel/CONTRACTS.sha256
	local_manifest_hash="$(sha256sum CONTRACTS.sha256 | awk '{print $1}')"
	remote_manifest_rel="$(remote_path_for_local "CONTRACTS.sha256")"
	remote_manifest_hash="$(rclone cat "${REMOTE}${remote_manifest_rel}" "${RCLONE_COMMON_FLAGS[@]}" | sha256sum | awk '{print $1}')"
	if [ "$remote_manifest_hash" != "$local_manifest_hash" ]; then
		echo "MISMATCH: CONTRACTS.sha256 -> ${remote_manifest_rel} (local=${local_manifest_hash} remote=${remote_manifest_hash})" >&2
		failed=1
	else
		echo "  MATCH: CONTRACTS.sha256 -> ${remote_manifest_rel} (${remote_manifest_hash:0:12}...)"
	fi

	if [ "$failed" -ne 0 ]; then
		exit 1
	fi
	echo "OK: 100% SHA-256 parity confirmed on ${REMOTE}kernel/"
	exit 0
fi

# Fail-closed: never mirror unvetted or drifted contracts
echo "==> Running fail-closed validation gate before Drive mirror"
bash scripts/vet_all.sh

COPY_FLAGS=(
	"${RCLONE_COMMON_FLAGS[@]}"
	--filter-from "$FILTER_FILE"
	--fast-list
	--transfers 4
	--checkers 4
	--checksum
	--stats-one-line
	--verbose
)

COPYTO_FLAGS=(
	"${RCLONE_COMMON_FLAGS[@]}"
	--checksum
	--stats-one-line
	--verbose
)

EXTRA_FLAGS=()
if [ "$MODE" = "dry-run" ]; then
	echo "==> Dry-run one-way Git -> Drive mirror to ${REMOTE}kernel/"
	EXTRA_FLAGS=(--dry-run)
else
	echo "==> Applying one-way Git -> Drive mirror to ${REMOTE}kernel/"
fi

rclone copy kernel/ "${REMOTE}kernel/" "${COPY_FLAGS[@]}" "${EXTRA_FLAGS[@]}"
rclone copyto cue.mod/module.cue "${REMOTE}kernel/cue.mod/module.cue" "${COPYTO_FLAGS[@]}" "${EXTRA_FLAGS[@]}"
rclone copyto CONTRACTS.sha256 "${REMOTE}kernel/CONTRACTS.sha256" "${COPYTO_FLAGS[@]}" "${EXTRA_FLAGS[@]}"
