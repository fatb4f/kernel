# Portable `systemd --user` Units (Pre-`observerd` Relay & Event-Driven Sync)

These portable user units provide zero-polling local triggers (`inotify` via `.path`) and bounded stateless `agy` client rotation until Phase 2 `observerd` replaces the watcher and relay script while reusing [kernel/contracts/relay_contract.cue](../../kernel/contracts/relay_contract.cue) unchanged.

## Units

| Unit | Role |
| :--- | :--- |
| `app-agy-server.slice` | Memory-bounded slice (`MemoryHigh=4G`, `MemoryMax=6G`) for the shared `agy` server. |
| `app-agy-cli.slice` | Memory-bounded slice (`MemoryHigh=1536M`, `MemoryMax=2G`) for templated stateless `agy` clients. |
| `agy-server.service` | Clean-room standalone unit (`agy server run`). On hosts already running `antigravity-cli-daemon.service` (`agy remote-control serve`), `just install-systemd` aliases `agy-server.service -> antigravity-cli-daemon.service` and attaches a `Slice=app-agy-server.slice` drop-in so Remote Control remains intact without lock conflicts. |
| `kernel-git-sync.path` / `.service` | Watches `.git/refs/heads`, `.git/logs/refs/heads/main`, and `.git/packed-refs` (catching Git atomic ref lockfile renames; debounced `TriggerLimitIntervalSec=30s`, `TriggerLimitBurst=2`), deduplicates by `refs/heads/main` SHA, and runs `just sync-drive && just verify-drive-parity` under a `flock` lock. |
| `agy-relay.path` / `agy-relay-dispatch.service` | Watches `%t/agy-relay/outbox` (`DirectoryNotEmpty=`, debounced `TriggerLimitIntervalSec=30s`, `TriggerLimitBurst=3`) and invokes `scripts/agy_relay.sh dispatch`. |
| `agy-client@.service` | Stateless client instance (`BindsTo=agy-server.service`, `After=agy-server.service`, `Slice=app-agy-cli.slice`, `Restart=no`) executing `scripts/agy_client_run.sh %i`. |
| `agy-relay.tmpfiles.conf` | Optional `~/.config/user-tmpfiles.d/agy-relay.conf` ensuring `%t/agy-relay/{outbox,inflight,jobs}` exist with `0700` on login. |

## Host-Local Overrides

All tracked units use systemd specifiers (`%h`, `%t`, `%E`, `%S`) and contain zero host-specific paths or Drive IDs. To customize a host (e.g., alternate checkout path, `RCLONE_REMOTE`, `AGY_CLIENT_MODE`, or `AGY_CLIENT_MODEL`), create `~/.config/agy-relay/env` (`chmod 600`):

```bash
# Example ~/.config/agy-relay/env (never committed)
# KERNEL_REPO_DIR=/path/to/kernel
# RCLONE_REMOTE=gdrive-kernel:
# AGY_CLIENT_MODE=plan
# AGY_CLIENT_MODEL=
# RELAY_CLEAN_WAIT_SEC=10
# RELAY_TERM_GRACE_SEC=10
```

## Quick Start

```bash
just verify-systemd
just install-systemd
systemctl --user enable --now kernel-git-sync.path agy-relay.path
just relay-status
```
