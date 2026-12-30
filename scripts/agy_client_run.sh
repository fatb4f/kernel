#!/usr/bin/env bash
# Stateless Antigravity CLI client runner invoked by agy-client@<id>.service.
set -euo pipefail

UNIT_ID="${1:-}"
if [ -z "$UNIT_ID" ]; then
	echo "Usage: $0 <unit_id>" >&2
	exit 2
fi

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
REPO_DIR="${KERNEL_REPO_DIR:-$ROOT_DIR}"

RUNTIME_BASE="${XDG_RUNTIME_DIR:-/tmp}"
STATE_BASE="${XDG_STATE_HOME:-$HOME/.local/state}"
RUNTIME_DIR="${AGY_RELAY_RUNTIME_DIR:-${RUNTIME_BASE}/agy-relay}"
STATE_DIR="${AGY_RELAY_STATE_DIR:-${STATE_BASE}/agy-relay}"
JOBS_DIR="${RUNTIME_DIR}/jobs"
LOGS_DIR="${STATE_DIR}/logs"

JOB_ENV="${JOBS_DIR}/${UNIT_ID}.env"
JOB_PROMPT="${JOBS_DIR}/${UNIT_ID}.prompt"

umask 077
mkdir -p "$LOGS_DIR"

cleanup() {
	rm -f "$JOB_ENV" "$JOB_PROMPT"
}
trap cleanup EXIT

if [ -f "$JOB_ENV" ]; then
	# shellcheck source=/dev/null
	source "$JOB_ENV"
fi

if [ ! -f "$JOB_PROMPT" ]; then
	echo "ERROR: missing staged prompt file ${JOB_PROMPT}" >&2
	exit 1
fi

if ! command -v agy >/dev/null 2>&1; then
	echo "ERROR: agy binary not found on PATH" >&2
	exit 1
fi

# Verify shared agy-server is reachable before attaching client.
if ! agy server status >/dev/null 2>&1; then
	echo "ERROR: shared agy server is not running (agy server status failed)" >&2
	exit 1
fi

# Fail-safe default: stay in non-mutating plan mode unless explicitly approved.
CLI_MODE="${AGY_CLIENT_MODE:-plan}"
if [ "${RELAY_TARGET_MODE:-plan}" = "mutating" ]; then
	if [ -n "${RELAY_APPROVED_BY:-}" ]; then
		CLI_MODE="${AGY_CLIENT_MUTATING_MODE:-accept-edits}"
	else
		echo "ERROR: refusing mutating target_mode without RELAY_APPROVED_BY" >&2
		exit 1
	fi
fi

PROMPT_TEXT="$(cat "$JOB_PROMPT")"
LOG_FILE="${LOGS_DIR}/${UNIT_ID}.log"

AGY_ARGS=(
	--server
	--mode "$CLI_MODE"
	--output-format text
)

if [ -n "${AGY_CLIENT_MODEL:-}" ]; then
	AGY_ARGS+=(--model "$AGY_CLIENT_MODEL")
fi

cd "$REPO_DIR"
printf '[agy-client %s] Starting %s (mode=%s, hop=%s/%s, handoff=%s)\n' \
	"$(date -Iseconds)" "$UNIT_ID" "$CLI_MODE" \
	"${RELAY_HOP_COUNT:-?}" "${RELAY_MAX_HOPS:-?}" "${RELAY_HANDOFF_URI:-none}"

exec agy "${AGY_ARGS[@]}" -p "$PROMPT_TEXT" >"$LOG_FILE" 2>&1
