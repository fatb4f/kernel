#!/usr/bin/env bash
# On-demand Antigravity SessionStart hook: checks gdrive-kernel:brains/{gemini,kernel}/threads/
# strictly read-only via rclone (zero background polling) and reports recent handoff/artifact turns.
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
MAX_ITEMS="${AGY_INTAKE_MAX_ITEMS:-8}"
DRY_RUN="${AGY_INTAKE_DRY_RUN:-0}"

emit_empty() {
	printf '{}\n'
	exit 0
}

scan_dir() {
	local brain="$1"
	local remote_sub="$2"
	local pattern="$3"
	local out_file="$4"
	local raw_file="${out_file}.raw"
	if ! timeout 10s rclone lsf "${RCLONE_REMOTE}${remote_sub}" \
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
		--low-level-retries 3 > "$raw_file" 2>/dev/null; then
		rm -f "$raw_file" 2>/dev/null || true
		: > "$out_file"
		return 1
	fi
	if grep -E "$pattern" "$raw_file" \
		| awk -F'|' -v b="$brain" 'NF>=2 { ts=$1; sub(/^[^|]+\|/, ""); sub(/\.md\.md$/, ".md"); print ts "|" b "|" $0 }' > "$out_file"; then
		:
	else
		: > "$out_file"
	fi
	rm -f "$raw_file" 2>/dev/null || true
	return 0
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
	tmp_gemini="${CACHE_FILE}.$$.gemini"
	tmp_kernel="${CACHE_FILE}.$$.kernel"
	tmp_cache="${CACHE_FILE}.$$.tmp"
	ok_gemini=0
	ok_kernel=0
	scan_dir "gemini" "brains/gemini/threads/" '\|(.*/)?handoff_[^/]+\.(json|md(\.md)?)$' "$tmp_gemini" && ok_gemini=1
	scan_dir "kernel" "brains/kernel/threads/" '\|(.*/)?(artifact|handoff)_[^/]+\.json$' "$tmp_kernel" && ok_kernel=1
	if [ "$ok_gemini" -eq 0 ] && [ "$ok_kernel" -eq 0 ]; then
		rm -f "$tmp_gemini" "$tmp_kernel" "$tmp_cache" 2>/dev/null || true
		emit_empty
	fi
	cat "$tmp_gemini" "$tmp_kernel" 2>/dev/null \
		| sort -r \
		| cut -d'|' -f2- \
		| head -n "$MAX_ITEMS" > "$tmp_cache"
	rm -f "$tmp_gemini" "$tmp_kernel" 2>/dev/null || true
	mv -f "$tmp_cache" "$CACHE_FILE" 2>/dev/null || rm -f "$tmp_cache"
fi

if [ ! -s "$CACHE_FILE" ]; then
	emit_empty
fi

handoff_lines=""
while IFS= read -r entry; do
	[ -z "$entry" ] && continue
	if [[ "$entry" == *"|"* ]]; then
		brain="${entry%%|*}"
		rel_path="${entry#*|}"
	else
		brain="gemini"
		rel_path="$entry"
	fi
	[ -z "$rel_path" ] && continue
	thread_dir="${rel_path%%/*}"
	thread_id="${thread_dir%%--*}"
	file_name="${rel_path##*/}"
	handoff_lines+="- brain://${brain}/${thread_id}/${file_name}"$'\n'
done < "$CACHE_FILE"

if [ -z "$handoff_lines" ]; then
	emit_empty
fi

msg="$(printf 'Recent Drive handoffs discovered via on-demand rclone intake (brains/{gemini,kernel}/threads/, last %s):\n%sUse rclone cat --drive-skip-gdocs for canonical .json (#BrainLedgerEntry / #CrossBrainTurn) or --drive-export-formats md for legacy Google Docs; respect gdriveMode: readonly-only.' "$MAX_AGE" "$handoff_lines")"

jq -n --arg msg "$msg" '{injectSteps: [{systemMessage: {systemMessage: $msg}}]}'
exit 0
