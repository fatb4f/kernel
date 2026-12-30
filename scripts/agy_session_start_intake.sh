#!/usr/bin/env bash
# On-demand Antigravity SessionStart hook: checks gdrive-kernel:brains/gemini/threads/
# strictly read-only via rclone (zero background polling) and reports recent handoff_*.md files.
# Always exits 0 with strict Antigravity protojson on stdout (fails open cleanly when offline).
set -uo pipefail

# Drain stdin payload from Antigravity hook runner.
cat >/dev/null || true

STATE_BASE="${XDG_STATE_HOME:-$HOME/.local/state}"
STATE_DIR="${AGY_RELAY_STATE_DIR:-${STATE_BASE}/agy-relay}"
CACHE_FILE="${STATE_DIR}/session_intake_cache.txt"
RCLONE_REMOTE="${RCLONE_REMOTE:-gdrive-kernel:}"
TTL_SEC="${AGY_INTAKE_TTL_SEC:-120}"
MAX_AGE="${AGY_INTAKE_MAX_AGE:-14d}"
DRY_RUN="${AGY_INTAKE_DRY_RUN:-0}"

emit_empty() {
	printf '{}\n'
	exit 0
}

if ! command -v jq >/dev/null 2>&1; then
	emit_empty
fi

umask 077
mkdir -p "$STATE_DIR" 2>/dev/null || emit_empty

now_epoch="$(date +%s)"
use_cache=0
if [ -f "$CACHE_FILE" ]; then
	cache_mtime="$(stat -c '%Y' "$CACHE_FILE" 2>/dev/null || echo 0)"
	if [ $((now_epoch - cache_mtime)) -lt "$TTL_SEC" ]; then
		use_cache=1
	fi
fi

if [ "$use_cache" -eq 0 ]; then
	if [ "$DRY_RUN" = "1" ] || ! command -v rclone >/dev/null 2>&1; then
		emit_empty
	fi
	tmp_cache="${CACHE_FILE}.$$.tmp"
	if timeout 10s rclone lsf "${RCLONE_REMOTE}brains/gemini/threads/" \
		--recursive \
		--files-only \
		--format tp \
		--separator '|' \
		--drive-export-formats md \
		--max-age "$MAX_AGE" \
		--tpslimit 4 \
		--tpslimit-burst 8 \
		--drive-pacer-min-sleep 100ms \
		--retries 2 \
		--low-level-retries 3 2>/dev/null \
		| grep -E '\|(.*/)?handoff_[^/]+\.(json|md(\.md)?)$' \
		| sort -r \
		| cut -d'|' -f2- \
		| sed 's/\.md\.md$/.md/' \
		| head -n 5 > "$tmp_cache"; then
		mv -f "$tmp_cache" "$CACHE_FILE" 2>/dev/null || rm -f "$tmp_cache"
	else
		rm -f "$tmp_cache" 2>/dev/null || true
		emit_empty
	fi
fi

if [ ! -s "$CACHE_FILE" ]; then
	emit_empty
fi

handoff_lines=""
while IFS= read -r rel_path; do
	[ -z "$rel_path" ] && continue
	thread_dir="${rel_path%%/*}"
	thread_id="${thread_dir%%--*}"
	file_name="${rel_path##*/}"
	handoff_lines+="- brain://gemini/${thread_id}/${file_name}"$'\n'
done < "$CACHE_FILE"

if [ -z "$handoff_lines" ]; then
	emit_empty
fi

msg="$(printf 'Recent Drive handoffs discovered via on-demand rclone intake (brains/gemini/threads/, last %s):\n%sUse rclone cat --drive-skip-gdocs for canonical .json (#BrainLedgerEntry) or --drive-export-formats md for legacy Google Docs; respect gdriveMode: readonly-only.' "$MAX_AGE" "$handoff_lines")"

jq -n --arg msg "$msg" '{injectSteps: [{systemMessage: {systemMessage: $msg}}]}'
exit 0
