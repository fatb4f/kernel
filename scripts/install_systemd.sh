#!/usr/bin/env bash
# Install/link portable systemd --user units for External Observer Kernel relay & Git->Drive sync.
set -euo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
UNIT_SRC="${ROOT_DIR}/ops/systemd"

CONFIG_HOME="${XDG_CONFIG_HOME:-$HOME/.config}"
RUNTIME_BASE="${XDG_RUNTIME_DIR:-/tmp}"
STATE_BASE="${XDG_STATE_HOME:-$HOME/.local/state}"

USER_UNIT_DIR="${CONFIG_HOME}/systemd/user"
TMPFILES_DIR="${CONFIG_HOME}/user-tmpfiles.d"
RUNTIME_DIR="${AGY_RELAY_RUNTIME_DIR:-${RUNTIME_BASE}/agy-relay}"
STATE_DIR="${AGY_RELAY_STATE_DIR:-${STATE_BASE}/agy-relay}"

ENABLE_UNITS=0
if [ "${1:-}" = "--enable" ]; then
	ENABLE_UNITS=1
fi

umask 077
mkdir -p \
	"$USER_UNIT_DIR" \
	"$TMPFILES_DIR" \
	"${RUNTIME_DIR}/outbox" \
	"${RUNTIME_DIR}/inflight" \
	"${RUNTIME_DIR}/jobs" \
	"${STATE_DIR}/processed" \
	"${STATE_DIR}/halted" \
	"${STATE_DIR}/pending-approval" \
	"${STATE_DIR}/quarantine" \
	"${STATE_DIR}/inbox" \
	"${STATE_DIR}/agy-brain-outbox" \
	"${STATE_DIR}/logs"

UNITS=(
	app-agy-server.slice
	app-agy-cli.slice
	kernel-git-sync.path
	kernel-git-sync.service
	agy-relay.path
	agy-relay-dispatch.service
	agy-client@.service
)

for unit in "${UNITS[@]}"; do
	ln -sfn "${UNIT_SRC}/${unit}" "${USER_UNIT_DIR}/${unit}"
	echo "  linked: ${USER_UNIT_DIR}/${unit} -> ${UNIT_SRC}/${unit}"
done

ln -sfn "${UNIT_SRC}/agy-relay.tmpfiles.conf" "${TMPFILES_DIR}/agy-relay.conf"
echo "  linked: ${TMPFILES_DIR}/agy-relay.conf -> ${UNIT_SRC}/agy-relay.tmpfiles.conf"

# Reconcile agy-server.service without conflicting with an existing antigravity-cli-daemon.service.
if [ -f "${USER_UNIT_DIR}/antigravity-cli-daemon.service" ] || systemctl --user cat antigravity-cli-daemon.service >/dev/null 2>&1; then
	ln -sfn "antigravity-cli-daemon.service" "${USER_UNIT_DIR}/agy-server.service"
	echo "  aliased: ${USER_UNIT_DIR}/agy-server.service -> antigravity-cli-daemon.service (preserving remote-control daemon)"

	DROPIN_DIR="${USER_UNIT_DIR}/antigravity-cli-daemon.service.d"
	mkdir -p "$DROPIN_DIR"
	cat > "${DROPIN_DIR}/10-app-agy-server-slice.conf" <<'EOF'
[Service]
Slice=app-agy-server.slice
EOF
	chmod 0644 "${DROPIN_DIR}/10-app-agy-server-slice.conf"
	echo "  wrote drop-in: ${DROPIN_DIR}/10-app-agy-server-slice.conf (effective on next daemon restart)"
else
	ln -sfn "${UNIT_SRC}/agy-server.service" "${USER_UNIT_DIR}/agy-server.service"
	echo "  linked: ${USER_UNIT_DIR}/agy-server.service -> ${UNIT_SRC}/agy-server.service"
fi

systemctl --user daemon-reload
echo "OK: systemd --user daemon reloaded"

if [ "$ENABLE_UNITS" -eq 1 ]; then
	systemctl --user enable --now kernel-git-sync.path agy-relay.path
	echo "OK: enabled and started kernel-git-sync.path and agy-relay.path"
fi
