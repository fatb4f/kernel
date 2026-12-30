# Rate-Limited One-Way Google Drive Mirror (`rclone`)

This repository uses **`rclone`** with a personal Google Cloud OAuth Client ID and explicit transaction pacing to mirror validated Git contracts and blueprints **one-way (Git -> Drive)** without tripping shared-project Drive API `403 RATE_LIMIT_EXCEEDED` quotas.

## 1. Create a Personal Desktop OAuth Client (Google Cloud Console)

1. Create or select a personal Google Cloud project and enable **Google Drive API**.
2. Configure **Google Auth Platform -> Audience** (External, add your account under Test users).
3. Create a **Desktop app** OAuth client under **Clients** and note the `Client ID` and `Client Secret`.

## 2. Configure the Scoped `gdrive-kernel:` Remote

Pin the remote strictly to your `/External Observer Adaptive Feedback Controller/` folder using `root_folder_id` so `rclone` cannot access anything outside that tree:

```bash
rclone config create gdrive-kernel drive \
  client_id="<YOUR_CLIENT_ID>" \
  client_secret="<YOUR_CLIENT_SECRET>" \
  scope="drive" \
  root_folder_id="<DRIVE_ROOT_FOLDER_ID>" \
  pacer_min_sleep="100ms" \
  pacer_burst="50"

chmod 600 ~/.config/rclone/rclone.conf
```

## 3. Mirror & Verify

```bash
just sync-drive-dry
just sync-drive
just verify-drive-parity
```

### Guardrails Built Into `scripts/sync_drive.sh`
- **Strict allowlist (3-pillar Drive layout):** `ops/rclone/mirror-filter.txt` mirrors `kernel/` into `<REMOTE>kernel/`, and `scripts/sync_drive.sh` mirrors Git-root `cue.mod/module.cue` and `CONTRACTS.sha256` via explicit `rclone copyto` into `<REMOTE>kernel/cue.mod/module.cue` and `<REMOTE>kernel/CONTRACTS.sha256`. Drive-only pillars (`brains/`, `projects/`) are never modified.
- **Fail-closed:** Refuses to upload unless `scripts/vet_all.sh` and `CONTRACTS.sha256` pass.
- **Rate-limit hardened:** `--tpslimit 4 --tpslimit-burst 8 --drive-pacer-min-sleep 100ms --drive-pacer-burst 50 --fast-list --drive-skip-gdocs`.
- **Byte-for-byte parity:** `--verify` reads back each mirrored plain-text file via `rclone cat --drive-skip-gdocs` and checks its SHA-256 hash against `CONTRACTS.sha256`.

## 4. Optional GitHub Actions Mirroring

`.github/workflows/sync-drive.yml` is disabled by default. To enable automated mirroring on push to `main`:
1. Add your `rclone.conf` contents as an encrypted repository secret named `RCLONE_CONF`.
2. Set the repository variable `ENABLE_DRIVE_SYNC` to `true`.
