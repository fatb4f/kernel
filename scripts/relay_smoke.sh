#!/usr/bin/env bash
# Offline deterministic smoke tests for scripts/agy_relay.sh and scripts/agy_session_start_intake.sh.
# Uses isolated temp runtime/state dirs and never touches live Drive or systemd user state.
set -euo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

TMP_ROOT="$(mktemp -d)"
DUMMY_PID=""
HOLDER_PID=""
cleanup() {
	[ -n "$DUMMY_PID" ] && kill -KILL "$DUMMY_PID" 2>/dev/null || true
	[ -n "$HOLDER_PID" ] && kill -KILL "$HOLDER_PID" 2>/dev/null || true
	rm -rf "$TMP_ROOT"
}
trap cleanup EXIT

export AGY_RELAY_RUNTIME_DIR="${TMP_ROOT}/runtime"
export AGY_RELAY_STATE_DIR="${TMP_ROOT}/state"
export RELAY_SKIP_RCLONE=1
export RELAY_SKIP_SYSTEMCTL=1
export RELAY_CLEAN_WAIT_SEC=1
export RELAY_TERM_GRACE_SEC=1

HEAD_SHA="$(git rev-parse HEAD)"

echo "==> [1/7] Reject malformed sentinel without .json suffix into quarantine"
mkdir -p "${AGY_RELAY_RUNTIME_DIR}/outbox"
printf '{"schema_version":"relay.v1","old_pid":0}\n' > "${AGY_RELAY_RUNTIME_DIR}/outbox/relay.ready"
bash scripts/agy_relay.sh dispatch
[ "$(find "${AGY_RELAY_STATE_DIR}/quarantine" -name '*.json' | wc -l)" -eq 1 ]

echo "==> [2/7] Circuit breaker halts hop_count == max_hops cleanly"
bash scripts/agy_relay.sh emit \
	--old-pid 999999 \
	--handoff-uri "brain://agy/c_smoke/handoff_1.md" \
	--git-head "$HEAD_SHA" \
	--hop-count 3 \
	--max-hops 3 \
	--reason "turn_limit"
bash scripts/agy_relay.sh dispatch
[ "$(find "${AGY_RELAY_STATE_DIR}/halted" -name '*.json' | wc -l)" -eq 1 ]

echo "==> [3/7] Human confirmation gate pauses phase_boundary/mutating sentinel"
bash scripts/agy_relay.sh emit \
	--old-pid 999999 \
	--handoff-uri "brain://gemini/c_smoke/handoff_phase2.md" \
	--git-head "$HEAD_SHA" \
	--hop-count 0 \
	--max-hops 3 \
	--reason "phase_boundary" \
	--target-mode "mutating"
bash scripts/agy_relay.sh dispatch
PENDING_FILE="$(find "${AGY_RELAY_STATE_DIR}/pending-approval" -name '*.json' | head -n 1)"
[ -n "$PENDING_FILE" ]
PENDING_ID="$(basename "$PENDING_FILE" .json)"

echo "==> [4/7] Approve pending sentinel and dispatch cleanly with graceful teardown"
sleep 30 &
DUMMY_PID="$!"
# Patch pending sentinel old_pid to our live dummy process for teardown verification
jq --argjson pid "$DUMMY_PID" '.old_pid = $pid' "$PENDING_FILE" > "${PENDING_FILE}.tmp"
mv -f "${PENDING_FILE}.tmp" "$PENDING_FILE"

bash scripts/agy_relay.sh approve "$PENDING_ID"
RELAY_ALLOW_TEST_PROC="sleep" bash scripts/agy_relay.sh dispatch
sleep 0.2
if kill -0 "$DUMMY_PID" 2>/dev/null; then
	echo "ERROR: dummy old_pid ${DUMMY_PID} was not torn down" >&2
	exit 1
fi
DUMMY_PID=""
[ "$(find "${AGY_RELAY_STATE_DIR}/processed" -name '*.json' | wc -l)" -eq 1 ]
[ "$(find "${AGY_RELAY_RUNTIME_DIR}/jobs" -name '*.prompt' | wc -l)" -eq 1 ]

echo "==> [5/7] Coalesced-trigger guard detects second queued sentinel"
rm -f "${AGY_RELAY_RUNTIME_DIR}/.retrigger_requested"
bash scripts/agy_relay.sh emit \
	--old-pid 999999 \
	--handoff-uri "brain://agy/c_smoke/handoff_a.md" \
	--git-head "$HEAD_SHA" \
	--hop-count 0 \
	--max-hops 3 \
	--reason "compaction_preempt" \
	--client-id "smoke-a"
sleep 0.05
bash scripts/agy_relay.sh emit \
	--old-pid 999999 \
	--handoff-uri "brain://kernel/c_smoke/handoff_b.json" \
	--git-head "$HEAD_SHA" \
	--hop-count 0 \
	--max-hops 3 \
	--reason "compaction_preempt" \
	--client-id "smoke-b"
bash scripts/agy_relay.sh dispatch
[ -f "${AGY_RELAY_RUNTIME_DIR}/.retrigger_requested" ]
[ "$(find "${AGY_RELAY_RUNTIME_DIR}/outbox" -maxdepth 1 -type f ! -name '.*' | wc -l)" -eq 1 ]
# Drain the second sentinel
rm -f "${AGY_RELAY_RUNTIME_DIR}/.retrigger_requested"
bash scripts/agy_relay.sh dispatch
[ ! -f "${AGY_RELAY_RUNTIME_DIR}/.retrigger_requested" ]
[ "$(find "${AGY_RELAY_STATE_DIR}/processed" -name '*.json' | wc -l)" -eq 3 ]

echo "==> [6/7] Workspace flock mutex blocks concurrent dispatch"
(
	exec 9>"${AGY_RELAY_RUNTIME_DIR}/workspace.lock"
	flock 9
	sleep 3
) &
HOLDER_PID="$!"
sleep 0.2
bash scripts/agy_relay.sh emit \
	--old-pid 999999 \
	--handoff-uri "brain://agy/c_smoke/handoff_lock.md" \
	--git-head "$HEAD_SHA" \
	--hop-count 0 \
	--max-hops 3 \
	--reason "manual_rotate"
if RELAY_LOCK_TIMEOUT_SEC=1 bash scripts/agy_relay.sh dispatch >/dev/null 2>&1; then
	echo "ERROR: dispatch unexpectedly acquired held workspace lock" >&2
	exit 1
fi
kill -TERM "$HOLDER_PID" 2>/dev/null || true
wait "$HOLDER_PID" 2>/dev/null || true
HOLDER_PID=""
# Sentinel should have been requeued cleanly and now dispatch succeeds
bash scripts/agy_relay.sh dispatch
[ "$(find "${AGY_RELAY_STATE_DIR}/processed" -name '*.json' | wc -l)" -eq 4 ]

echo "==> [7/7] SessionStart intake hook emits strict protojson (gemini legacy + kernel bus .json)"
out_offline="$(printf '{}' | AGY_INTAKE_DRY_RUN=1 bash scripts/agy_session_start_intake.sh)"
[ "$out_offline" = "{}" ]
printf 'c_example0001--kernel-handoff-smoke/handoff_20261229-1900.json\nc_example0001--kernel-handoff-smoke/handoff_20261229-1630.md\nkernel|c_example0002--canonical-agy-workspace-shared-brain/artifact_20270101-124026_agy_proposal.json\n' > "${AGY_RELAY_STATE_DIR}/session_intake_cache.txt"
out_cached="$(printf '{}' | AGY_INTAKE_TTL_SEC=3600 bash scripts/agy_session_start_intake.sh)"
printf '%s\n' "$out_cached" | jq -e '.injectSteps[0].systemMessage.systemMessage | contains("brain://gemini/c_example0001/handoff_20261229-1900.json") and contains("brain://gemini/c_example0001/handoff_20261229-1630.md") and contains("brain://kernel/c_example0002/artifact_20270101-124026_agy_proposal.json")' >/dev/null

echo "ALL RELAY SMOKE TESTS PASSED"
