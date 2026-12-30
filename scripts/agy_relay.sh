#!/usr/bin/env bash
# Stateless agy client relay dispatcher, emitter, approval gate, and status tool (pre-observerd).
# Validates relay.ready sentinels fail-closed against kernel/contracts/relay_contract.cue (#RelayReady / #RelayDispatchGate).
set -euo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
REPO_DIR="${KERNEL_REPO_DIR:-$ROOT_DIR}"

RUNTIME_BASE="${XDG_RUNTIME_DIR:-/tmp}"
STATE_BASE="${XDG_STATE_HOME:-$HOME/.local/state}"
RUNTIME_DIR="${AGY_RELAY_RUNTIME_DIR:-${RUNTIME_BASE}/agy-relay}"
STATE_DIR="${AGY_RELAY_STATE_DIR:-${STATE_BASE}/agy-relay}"

OUTBOX_DIR="${RUNTIME_DIR}/outbox"
INFLIGHT_DIR="${RUNTIME_DIR}/inflight"
JOBS_DIR="${RUNTIME_DIR}/jobs"
LOCK_FILE="${RUNTIME_DIR}/workspace.lock"

PROCESSED_DIR="${STATE_DIR}/processed"
HALTED_DIR="${STATE_DIR}/halted"
PENDING_DIR="${STATE_DIR}/pending-approval"
QUARANTINE_DIR="${STATE_DIR}/quarantine"
INBOX_DIR="${STATE_DIR}/inbox"
AGY_OUTBOX_DIR="${STATE_DIR}/agy-brain-outbox"
LOGS_DIR="${STATE_DIR}/logs"

RCLONE_REMOTE="${RCLONE_REMOTE:-gdrive-kernel:}"
RELAY_LOCK_TIMEOUT_SEC="${RELAY_LOCK_TIMEOUT_SEC:-60}"
RELAY_CLEAN_WAIT_SEC="${RELAY_CLEAN_WAIT_SEC:-10}"
RELAY_TERM_GRACE_SEC="${RELAY_TERM_GRACE_SEC:-10}"
RELAY_DRY_RUN="${RELAY_DRY_RUN:-0}"
RELAY_SKIP_RCLONE="${RELAY_SKIP_RCLONE:-0}"
RELAY_SKIP_SYSTEMCTL="${RELAY_SKIP_SYSTEMCTL:-0}"
RELAY_ALLOW_HEAD_DRIFT="${RELAY_ALLOW_HEAD_DRIFT:-0}"
RELAY_ALLOW_TEST_PROC="${RELAY_ALLOW_TEST_PROC:-}"

RCLONE_COMMON_FLAGS=(
	--tpslimit 4
	--tpslimit-burst 8
	--drive-pacer-min-sleep 100ms
	--drive-pacer-burst 50
	--retries 5
	--low-level-retries 10
	--retries-sleep 5s
)

log() {
	printf '[agy-relay %s] %s\n' "$(date -Iseconds)" "$*"
}

warn() {
	printf '[agy-relay %s] WARN: %s\n' "$(date -Iseconds)" "$*" >&2
}

notify_user() {
	local urgency="$1"
	local title="$2"
	local body="$3"
	if [ "$RELAY_DRY_RUN" = "1" ] || [ "$RELAY_SKIP_SYSTEMCTL" = "1" ]; then
		return 0
	fi
	if command -v notify-send >/dev/null 2>&1; then
		notify-send -u "$urgency" -a "agy-relay" "$title" "$body" >/dev/null 2>&1 || true
	fi
}

ensure_dirs() {
	umask 077
	mkdir -p \
		"$OUTBOX_DIR" "$INFLIGHT_DIR" "$JOBS_DIR" \
		"$PROCESSED_DIR" "$HALTED_DIR" "$PENDING_DIR" \
		"$QUARANTINE_DIR" "$INBOX_DIR" "$AGY_OUTBOX_DIR" "$LOGS_DIR"
}

find_oldest_sentinel() {
	# Ignore hidden dotfiles so temp-file writes before atomic mv are never consumed mid-write.
	find "$OUTBOX_DIR" -maxdepth 1 -type f ! -name '.*' -printf '%T@ %f\n' 2>/dev/null \
		| sort -n \
		| head -n 1 \
		| awk '{$1=""; sub(/^ /, ""); print}'
}

has_queued_sentinels() {
	local next
	next="$(find_oldest_sentinel)"
	[ -n "$next" ]
}

schedule_retrigger_if_more() {
	if ! has_queued_sentinels; then
		return 0
	fi
	log "Additional sentinel(s) queued in ${OUTBOX_DIR}; scheduling coalesced-trigger follow-up"
	if [ "$RELAY_SKIP_SYSTEMCTL" = "1" ]; then
		: > "${RUNTIME_DIR}/.retrigger_requested"
		return 0
	fi
	# Inside an active Type=oneshot service, a synchronous `systemctl start` on self is coalesced
	# into a no-op; use a 1s transient timer so systemd runs a fresh dispatch once this invocation exits.
	if command -v systemd-run >/dev/null 2>&1; then
		systemd-run --user --no-block --collect --on-active=1s \
			--description="Re-trigger agy-relay-dispatch for queued sentinel" \
			systemctl --user start --no-block agy-relay-dispatch.service >/dev/null 2>&1 \
			|| systemctl --user start --no-block agy-relay-dispatch.service >/dev/null 2>&1 \
			|| true
	else
		systemctl --user start --no-block agy-relay-dispatch.service >/dev/null 2>&1 || true
	fi
}

cue_vet_sentinel() {
	local schema_def="$1"
	local sentinel_path="$2"
	local err_file="$3"
	(
		cd "$REPO_DIR"
		cue vet -c -d "$schema_def" ./kernel/contracts json: "$sentinel_path"
	) >"$err_file" 2>&1
}

is_self_or_ancestor() {
	local target_pid="$1"
	local cur="$$"
	local parent
	while [ -n "$cur" ] && [ "$cur" -gt 1 ]; do
		if [ "$cur" -eq "$target_pid" ]; then
			return 0
		fi
		parent="$(awk '/^PPid:/ {print $2}' "/proc/${cur}/status" 2>/dev/null || true)"
		if [ -z "$parent" ] || [ "$parent" -eq "$cur" ]; then
			break
		fi
		cur="$parent"
	done
	return 1
}

pid_matches_allowed_client() {
	local target_pid="$1"
	local proc_uid my_uid comm cmdline
	if [ ! -d "/proc/${target_pid}" ]; then
		return 1
	fi
	proc_uid="$(stat -c '%u' "/proc/${target_pid}" 2>/dev/null || true)"
	my_uid="$(id -u)"
	if [ -z "$proc_uid" ] || [ "$proc_uid" != "$my_uid" ]; then
		return 1
	fi
	if is_self_or_ancestor "$target_pid"; then
		return 1
	fi
	comm="$(cat "/proc/${target_pid}/comm" 2>/dev/null || true)"
	cmdline="$(tr '\0' ' ' < "/proc/${target_pid}/cmdline" 2>/dev/null || true)"

	if [ -n "$RELAY_ALLOW_TEST_PROC" ]; then
		if [ "$comm" = "$RELAY_ALLOW_TEST_PROC" ]; then
			return 0
		fi
		return 1
	fi

	case "$comm" in
		agy|agy-cli|agy_client_run*)
			return 0
			;;
	esac
	if [[ "$cmdline" == *"agy_client_run.sh"* ]] || [[ "$cmdline" == *"/agy "* ]] || [[ "$cmdline" == "agy "* ]]; then
		# Never tear down the shared server daemon itself.
		if [[ "$cmdline" == *"remote-control serve"* ]] || [[ "$cmdline" == *" server run"* ]] || [[ "$cmdline" == *" server start"* ]]; then
			return 1
		fi
		return 0
	fi
	return 1
}

wait_for_pid_exit() {
	local target_pid="$1"
	local max_sec="$2"
	local ticks=$((max_sec * 4))
	local i=0
	while [ "$i" -lt "$ticks" ]; do
		if ! kill -0 "$target_pid" 2>/dev/null; then
			return 0
		fi
		sleep 0.25
		i=$((i + 1))
	done
	! kill -0 "$target_pid" 2>/dev/null
}

graceful_teardown_old_pid() {
	local old_pid="$1"
	if ! kill -0 "$old_pid" 2>/dev/null; then
		log "old_pid=${old_pid} already exited cleanly"
		return 0
	fi
	if ! pid_matches_allowed_client "$old_pid"; then
		warn "Refusing to signal old_pid=${old_pid}: PID is not an owned agy client (or is shared server/ancestor)"
		return 0
	fi

	log "Waiting up to ${RELAY_CLEAN_WAIT_SEC}s for old_pid=${old_pid} to exit cleanly"
	if wait_for_pid_exit "$old_pid" "$RELAY_CLEAN_WAIT_SEC"; then
		log "old_pid=${old_pid} exited cleanly"
		return 0
	fi

	log "Sending SIGTERM to old_pid=${old_pid} (grace ${RELAY_TERM_GRACE_SEC}s)"
	kill -TERM "$old_pid" 2>/dev/null || true
	if wait_for_pid_exit "$old_pid" "$RELAY_TERM_GRACE_SEC"; then
		log "old_pid=${old_pid} exited after SIGTERM"
		return 0
	fi

	warn "old_pid=${old_pid} did not exit after SIGTERM; sending SIGKILL fallback"
	kill -KILL "$old_pid" 2>/dev/null || true
	wait_for_pid_exit "$old_pid" 2 || true
}

sync_drive_for_relay() {
	local handoff_uri="$1"
	local local_handoff_out="$2"

	if [ "$RELAY_SKIP_RCLONE" = "1" ] || [ "$RELAY_DRY_RUN" = "1" ]; then
		log "Skipping live rclone sync (dry-run/test mode)"
		return 0
	fi

	if ! command -v rclone >/dev/null 2>&1; then
		warn "rclone not found on PATH; cannot sync ${RCLONE_REMOTE}"
		return 1
	fi

	# 1. Scoped write: ONLY push staged thread snapshots to brains/agy/threads/ (never mirrored contract paths).
	if [ -n "$(find "$AGY_OUTBOX_DIR" -mindepth 1 -maxdepth 2 -type f 2>/dev/null | head -n 1)" ]; then
		log "Syncing staged agy thread snapshots to ${RCLONE_REMOTE}brains/agy/threads/"
		rclone copy "$AGY_OUTBOX_DIR" "${RCLONE_REMOTE}brains/agy/threads/" \
			--drive-skip-gdocs \
			--fast-list \
			--checksum \
			"${RCLONE_COMMON_FLAGS[@]}"
	fi

	# 2. Read-only fetch of referenced handoff when targeting gemini/kernel/agy brain URIs.
	local rest brain_name sub_path remote_root remote_dir file_base target_file
	rest="${handoff_uri#brain://}"
	brain_name="${rest%%/*}"
	sub_path="${rest#*/}"
	case "$brain_name" in
		gemini) remote_root="brains/gemini/threads" ;;
		kernel) remote_root="brains/kernel/threads" ;;
		agy)    remote_root="brains/agy/threads" ;;
		*)      return 0 ;;
	esac

	local thread_prefix="${sub_path%%/*}"
	file_base="${sub_path##*/}"
	if [ -z "$thread_prefix" ] || [ -z "$file_base" ] || [ "$thread_prefix" = "$file_base" ]; then
		return 0
	fi

	# Resolve slugged folder prefix (e.g. c_example0001 -> c_example0001--...)
	remote_dir="$(rclone lsf "${RCLONE_REMOTE}${remote_root}/" --dirs-only "${RCLONE_COMMON_FLAGS[@]}" 2>/dev/null \
		| grep -E "^${thread_prefix}(--|/)?" | head -n 1 | sed 's:/$::' || true)"
	if [ -z "$remote_dir" ]; then
		log "No matching Drive thread folder found for ${handoff_uri}; proceeding with URI reference"
		return 0
	fi

	target_file="${INBOX_DIR}/${remote_dir}__${file_base}"
	if [[ "$file_base" == *.json ]]; then
		if rclone cat "${RCLONE_REMOTE}${remote_root}/${remote_dir}/${file_base}" \
			--drive-skip-gdocs "${RCLONE_COMMON_FLAGS[@]}" > "${target_file}.tmp" 2>/dev/null; then
			local vet_err="${target_file}.cue.err"
			if (cd "$REPO_DIR" && cue vet -c -d '#BrainLedgerEntry' ./kernel/contracts json: "${target_file}.tmp") >"$vet_err" 2>&1; then
				rm -f "$vet_err"
				mv -f "${target_file}.tmp" "$target_file"
				printf '%s\n' "$target_file" > "$local_handoff_out"
				log "Fetched and CUE-vetted JSON handoff to ${target_file}"
			else
				warn "Fetched JSON handoff ${handoff_uri} failed #BrainLedgerEntry validation:"
				cat "$vet_err" >&2
				rm -f "${target_file}.tmp" "$vet_err"
				return 1
			fi
		else
			rm -f "${target_file}.tmp"
			log "Could not fetch JSON handoff ${handoff_uri} directly; replacement client will use URI"
		fi
		return 0
	fi

	# Legacy .md handoff: try plain text first, then Google Doc Markdown export if stored as native Doc.
	if rclone cat "${RCLONE_REMOTE}${remote_root}/${remote_dir}/${file_base}" \
		--drive-skip-gdocs "${RCLONE_COMMON_FLAGS[@]}" > "${target_file}.tmp" 2>/dev/null; then
		mv -f "${target_file}.tmp" "$target_file"
		printf '%s\n' "$target_file" > "$local_handoff_out"
		log "Fetched plain handoff to ${target_file}"
	elif rclone cat "${RCLONE_REMOTE}${remote_root}/${remote_dir}/${file_base}.md" \
		--drive-export-formats md "${RCLONE_COMMON_FLAGS[@]}" > "${target_file}.tmp" 2>/dev/null; then
		mv -f "${target_file}.tmp" "$target_file"
		printf '%s\n' "$target_file" > "$local_handoff_out"
		log "Exported Google Doc handoff to ${target_file}"
	else
		rm -f "${target_file}.tmp"
		log "Could not fetch ${handoff_uri} directly; replacement client will use URI"
	fi
}

sanitize_unit_id() {
	printf '%s' "$1" | tr -c 'A-Za-z0-9._-' '-' | sed 's/^-*//; s/-*$//' | cut -c1-48
}

cmd_dispatch() {
	ensure_dirs
	trap 'schedule_retrigger_if_more' EXIT

	local next_name
	next_name="$(find_oldest_sentinel)"
	if [ -z "$next_name" ]; then
		log "Outbox ${OUTBOX_DIR} is empty; nothing to dispatch"
		return 0
	fi

	local job_id
	job_id="relay-$(date -u +%Y%m%dT%H%M%SZ)-$$"
	local claimed="${INFLIGHT_DIR}/${job_id}.json"

	if ! mv -- "${OUTBOX_DIR}/${next_name}" "$claimed" 2>/dev/null; then
		log "Sentinel ${next_name} already claimed by another invocation"
		return 0
	fi
	chmod 0600 "$claimed" 2>/dev/null || true
	log "Claimed sentinel ${next_name} -> ${claimed}"

	# 1. Fail-closed wire schema validation (#RelayReady)
	local err_file="${INFLIGHT_DIR}/${job_id}.cue.err"
	if ! cue_vet_sentinel '#RelayReady' "$claimed" "$err_file"; then
		warn "Sentinel failed #RelayReady CUE validation; moving to quarantine"
		cat "$err_file" >&2
		mv -f "$claimed" "${QUARANTINE_DIR}/${job_id}.json"
		mv -f "$err_file" "${QUARANTINE_DIR}/${job_id}.err"
		notify_user critical "AGY Relay Quarantined" "Invalid relay.ready schema (${job_id}); inspect ${QUARANTINE_DIR}/${job_id}.err"
		return 0
	fi
	rm -f "$err_file"

	# 2. Extract validated fields via jq
	local old_pid handoff_uri git_head hop_count max_hops reason requires_human_confirm
	local target_mode client_id approved_by approved_at
	old_pid="$(jq -r '.old_pid' "$claimed")"
	handoff_uri="$(jq -r '.handoff_uri' "$claimed")"
	git_head="$(jq -r '.git_head' "$claimed")"
	hop_count="$(jq -r '.hop_count' "$claimed")"
	max_hops="$(jq -r '.max_hops' "$claimed")"
	reason="$(jq -r '.reason' "$claimed")"
	requires_human_confirm="$(jq -r '.requires_human_confirm' "$claimed")"
	target_mode="$(jq -r '.target_mode // "plan"' "$claimed")"
	client_id="$(jq -r '.client_id // ""' "$claimed")"
	approved_by="$(jq -r '.approved_by // ""' "$claimed")"
	approved_at="$(jq -r '.approved_at // ""' "$claimed")"

	# 3. Circuit breaker: hop_count < max_hops
	if [ "$hop_count" -ge "$max_hops" ]; then
		warn "Circuit breaker tripped: hop_count=${hop_count} >= max_hops=${max_hops} (${job_id})"
		mv -f "$claimed" "${HALTED_DIR}/${job_id}.json"
		notify_user critical "AGY Relay Circuit Breaker" "Halted at hop ${hop_count}/${max_hops} for ${handoff_uri}"
		return 0
	fi

	# 4. Human confirmation gate (requires_human_confirm == true without recorded approval)
	if [ "$requires_human_confirm" = "true" ] && { [ -z "$approved_by" ] || [ -z "$approved_at" ]; }; then
		log "Human confirmation required (${reason}, mode=${target_mode}); pausing at ${PENDING_DIR}/${job_id}.json"
		mv -f "$claimed" "${PENDING_DIR}/${job_id}.json"
		notify_user normal "AGY Relay Approval Needed" "Run 'just relay-approve ${job_id}' after reviewing ${handoff_uri}"
		return 0
	fi

	# 5. Final fail-closed CUE admission check (#RelayDispatchGate)
	if ! cue_vet_sentinel '#RelayDispatchGate' "$claimed" "$err_file"; then
		warn "Sentinel rejected by #RelayDispatchGate; moving to quarantine"
		cat "$err_file" >&2
		mv -f "$claimed" "${QUARANTINE_DIR}/${job_id}.json"
		mv -f "$err_file" "${QUARANTINE_DIR}/${job_id}.err"
		notify_user critical "AGY Relay Denied" "Failed #RelayDispatchGate (${job_id})"
		return 0
	fi
	rm -f "$err_file"

	# 6. Acquire exclusive workspace mutex (flock) so two clients never mutate repo concurrently
	exec 9>"$LOCK_FILE"
	if ! flock -w "$RELAY_LOCK_TIMEOUT_SEC" 9; then
		warn "Timed out after ${RELAY_LOCK_TIMEOUT_SEC}s waiting for workspace mutex ${LOCK_FILE}; requeuing sentinel"
		mv -f "$claimed" "${OUTBOX_DIR}/${next_name}"
		exec 9>&-
		return 1
	fi

	# 7. Verify Git HEAD matches sentinel (fail-closed against unexpected repo drift)
	if [ "$RELAY_ALLOW_HEAD_DRIFT" != "1" ]; then
		local current_head
		current_head="$(git -C "$REPO_DIR" rev-parse HEAD)"
		if [ "$current_head" != "$git_head" ]; then
			warn "Git HEAD drift detected: sentinel=${git_head} repo=${current_head}; quarantining ${job_id}"
			printf 'git_head mismatch: sentinel=%s repo=%s\n' "$git_head" "$current_head" > "${QUARANTINE_DIR}/${job_id}.err"
			mv -f "$claimed" "${QUARANTINE_DIR}/${job_id}.json"
			flock -u 9
			exec 9>&-
			notify_user critical "AGY Relay Drift Blocked" "git_head mismatch on ${job_id}; check quarantine"
			return 0
		fi
	fi

	# 8. Gracefully tear down old_pid before syncing & spawning replacement client
	graceful_teardown_old_pid "$old_pid"

	# 9. Synchronous rclone sync (gdrive-kernel:, --tpslimit 4) before starting replacement client
	local local_handoff_marker="${INFLIGHT_DIR}/${job_id}.handoff_path"
	rm -f "$local_handoff_marker"
	if ! sync_drive_for_relay "$handoff_uri" "$local_handoff_marker"; then
		warn "Synchronous rclone sync failed for ${job_id}; halting cleanly without spawning client"
		mv -f "$claimed" "${HALTED_DIR}/${job_id}.json"
		rm -f "$local_handoff_marker"
		flock -u 9
		exec 9>&-
		return 1
	fi
	local local_handoff_path=""
	if [ -f "$local_handoff_marker" ]; then
		local_handoff_path="$(cat "$local_handoff_marker")"
		rm -f "$local_handoff_marker"
	fi

	# 10. Stage job environment + bootstrap prompt and start agy-client@<id>.service
	local next_hop=$((hop_count + 1))
	local unit_id
	if [ -n "$client_id" ]; then
		unit_id="$(sanitize_unit_id "${client_id}-h${next_hop}")"
	else
		unit_id="$(sanitize_unit_id "${job_id}-h${next_hop}")"
	fi

	local job_env="${JOBS_DIR}/${unit_id}.env"
	local job_prompt="${JOBS_DIR}/${unit_id}.prompt"
	{
		printf 'RELAY_JOB_ID=%q\n' "$unit_id"
		printf 'RELAY_HANDOFF_URI=%q\n' "$handoff_uri"
		printf 'RELAY_GIT_HEAD=%q\n' "$git_head"
		printf 'RELAY_HOP_COUNT=%q\n' "$next_hop"
		printf 'RELAY_MAX_HOPS=%q\n' "$max_hops"
		printf 'RELAY_REASON=%q\n' "$reason"
		printf 'RELAY_TARGET_MODE=%q\n' "$target_mode"
		printf 'RELAY_APPROVED_BY=%q\n' "$approved_by"
		printf 'RELAY_LOCAL_HANDOFF_PATH=%q\n' "$local_handoff_path"
	} > "${job_env}.tmp"
	chmod 0600 "${job_env}.tmp"
	mv -f "${job_env}.tmp" "$job_env"

	{
		printf 'Stateless relay hop %s/%s (reason: %s, git_head: %s).\n' "$next_hop" "$max_hops" "$reason" "$git_head"
		printf 'Continue from handoff URI: %s\n' "$handoff_uri"
		if [ -n "$local_handoff_path" ] && [ -f "$local_handoff_path" ]; then
			printf 'A local read-only copy was staged at: %s\n' "$local_handoff_path"
		fi
		printf 'Respect AGENTS.md and .agents/agy-admin.cue (gdriveMode: readonly-only).\n'
	} > "${job_prompt}.tmp"
	chmod 0600 "${job_prompt}.tmp"
	mv -f "${job_prompt}.tmp" "$job_prompt"

	if [ "$RELAY_SKIP_SYSTEMCTL" = "1" ] || [ "$RELAY_DRY_RUN" = "1" ]; then
		log "Dry-run/test mode: would start agy-client@${unit_id}.service"
	else
		log "Starting replacement client unit: agy-client@${unit_id}.service"
		systemctl --user start --no-block "agy-client@${unit_id}.service"
	fi

	mv -f "$claimed" "${PROCESSED_DIR}/${unit_id}.json"
	log "Dispatched ${unit_id} (hop ${hop_count}->${next_hop}/${max_hops}, mode=${target_mode})"

	flock -u 9
	exec 9>&-
}

cmd_emit() {
	ensure_dirs

	local old_pid="${PPID:-$$}"
	local handoff_uri=""
	local git_head=""
	local hop_count="0"
	local max_hops="3"
	local reason="manual_rotate"
	local target_mode="plan"
	local requires_human_confirm="false"
	local client_id=""

	while [ "$#" -gt 0 ]; do
		case "$1" in
			--old-pid)                old_pid="$2"; shift 2 ;;
			--handoff-uri)            handoff_uri="$2"; shift 2 ;;
			--git-head)               git_head="$2"; shift 2 ;;
			--hop-count)              hop_count="$2"; shift 2 ;;
			--max-hops)               max_hops="$2"; shift 2 ;;
			--reason)                 reason="$2"; shift 2 ;;
			--target-mode)            target_mode="$2"; shift 2 ;;
			--requires-human-confirm) requires_human_confirm="$2"; shift 2 ;;
			--client-id)              client_id="$2"; shift 2 ;;
			*)
				echo "Unknown emit flag: $1" >&2
				exit 2
				;;
		esac
	done

	if [ -z "$handoff_uri" ]; then
		echo "ERROR: --handoff-uri is required" >&2
		exit 2
	fi
	if [ -z "$git_head" ]; then
		git_head="$(git -C "$REPO_DIR" rev-parse HEAD)"
	fi
	if [ "$target_mode" = "mutating" ] || [ "$reason" = "phase_boundary" ]; then
		requires_human_confirm="true"
	fi

	local created_at
	created_at="$(date -Iseconds)"
	local tmp_file="${OUTBOX_DIR}/.relay.ready.$$.tmp"
	local final_name
	final_name="$(date -u +%Y%m%dT%H%M%SZ)-$$.relay.ready.json"

	jq -n \
		--arg schema_version "relay.v1" \
		--argjson old_pid "$old_pid" \
		--arg handoff_uri "$handoff_uri" \
		--arg git_head "$git_head" \
		--argjson hop_count "$hop_count" \
		--argjson max_hops "$max_hops" \
		--arg reason "$reason" \
		--arg target_mode "$target_mode" \
		--argjson requires_human_confirm "$requires_human_confirm" \
		--arg created_at "$created_at" \
		--arg client_id "$client_id" \
		'{
			schema_version: $schema_version,
			old_pid: $old_pid,
			handoff_uri: $handoff_uri,
			git_head: $git_head,
			hop_count: $hop_count,
			max_hops: $max_hops,
			reason: $reason,
			target_mode: $target_mode,
			requires_human_confirm: $requires_human_confirm,
			created_at: $created_at
		} + (if $client_id != "" then {client_id: $client_id} else {} end)' > "$tmp_file"

	chmod 0600 "$tmp_file"
	local err_file="${OUTBOX_DIR}/.relay.ready.$$.err"
	if ! cue_vet_sentinel '#RelayReady' "$tmp_file" "$err_file"; then
		cat "$err_file" >&2
		rm -f "$tmp_file" "$err_file"
		echo "ERROR: emitted sentinel failed #RelayReady validation" >&2
		exit 1
	fi
	rm -f "$err_file"

	mv -f "$tmp_file" "${OUTBOX_DIR}/${final_name}"
	log "Atomically emitted ${OUTBOX_DIR}/${final_name}"
}

cmd_approve() {
	ensure_dirs
	local job_id="${1:-}"
	if [ -z "$job_id" ]; then
		echo "Usage: $0 approve <job_id>" >&2
		exit 2
	fi

	local pending_file="${PENDING_DIR}/${job_id}.json"
	if [ ! -f "$pending_file" ]; then
		echo "ERROR: no pending approval sentinel at ${pending_file}" >&2
		exit 1
	fi

	local approver="${USER:-operator}"
	local approved_at
	approved_at="$(date -Iseconds)"
	local tmp_file="${OUTBOX_DIR}/.${job_id}.approved.$$.tmp"
	local err_file="${OUTBOX_DIR}/.${job_id}.approved.$$.err"

	jq \
		--arg approved_by "$approver" \
		--arg approved_at "$approved_at" \
		'. + {approved_by: $approved_by, approved_at: $approved_at}' \
		"$pending_file" > "$tmp_file"
	chmod 0600 "$tmp_file"

	if ! cue_vet_sentinel '#RelayDispatchGate' "$tmp_file" "$err_file"; then
		cat "$err_file" >&2
		rm -f "$tmp_file" "$err_file"
		echo "ERROR: approved sentinel still fails #RelayDispatchGate" >&2
		exit 1
	fi
	rm -f "$err_file"

	mv -f "$tmp_file" "${OUTBOX_DIR}/${job_id}.approved.relay.ready.json"
	rm -f "$pending_file"
	log "Approved ${job_id} as ${approver}; re-queued into ${OUTBOX_DIR}"
}

count_files() {
	local dir="$1"
	if [ ! -d "$dir" ]; then
		printf '0'
		return
	fi
	find "$dir" -maxdepth 1 -type f ! -name '.*' | wc -l | tr -d ' '
}

cmd_status() {
	ensure_dirs
	printf '=== AGY Relay Directories ===\n'
	printf '  outbox:           %s (%s queued)\n' "$OUTBOX_DIR" "$(count_files "$OUTBOX_DIR")"
	printf '  inflight:         %s (%s active)\n' "$INFLIGHT_DIR" "$(count_files "$INFLIGHT_DIR")"
	printf '  pending-approval: %s (%s waiting)\n' "$PENDING_DIR" "$(count_files "$PENDING_DIR")"
	printf '  halted:           %s (%s circuit-broken)\n' "$HALTED_DIR" "$(count_files "$HALTED_DIR")"
	printf '  quarantine:       %s (%s rejected)\n' "$QUARANTINE_DIR" "$(count_files "$QUARANTINE_DIR")"
	printf '  processed:        %s (%s completed)\n' "$PROCESSED_DIR" "$(count_files "$PROCESSED_DIR")"
	if [ -f "${STATE_DIR}/last_synced_main.sha" ]; then
		printf '  last_synced_main: %s\n' "$(cat "${STATE_DIR}/last_synced_main.sha")"
	fi

	if [ "$(count_files "$PENDING_DIR")" -gt 0 ]; then
		printf '\nPending approvals:\n'
		find "$PENDING_DIR" -maxdepth 1 -type f -name '*.json' -printf '  %f\n' | sed 's/\.json$//'
	fi

	if [ "$RELAY_SKIP_SYSTEMCTL" != "1" ] && command -v systemctl >/dev/null 2>&1; then
		printf '\n=== systemd --user Units ===\n'
		for u in agy-server.service kernel-git-sync.path agy-relay.path; do
			printf '  %-24s enabled=%-10s active=%s\n' \
				"$u" \
				"$(systemctl --user is-enabled "$u" 2>/dev/null || true)" \
				"$(systemctl --user is-active "$u" 2>/dev/null || true)"
		done
		printf '\nActive agy-client@ instances:\n'
		systemctl --user list-units 'agy-client@*.service' --no-legend --no-pager 2>/dev/null || true
	fi
}

usage() {
	cat >&2 <<'EOF'
Usage: agy_relay.sh <dispatch | emit | approve | status> [args...]
EOF
	exit 2
}

SUBCMD="${1:-dispatch}"
if [ "$#" -gt 0 ]; then
	shift
fi

case "$SUBCMD" in
	dispatch) cmd_dispatch "$@" ;;
	emit)     cmd_emit "$@" ;;
	approve)  cmd_approve "$@" ;;
	status)   cmd_status "$@" ;;
	*)        usage ;;
esac
