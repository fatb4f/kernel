# `brain-ledger` Skill Specification (Public Boundary Mirror)

This document defines the public contract for the active **`brain-ledger`** skill declared in `projections/gemini/gemini_projection.cue` (`#GeminiSkillSpec`). All actual conversation threads, digests, and inbox artifacts remain strictly **Drive-only** and are never committed to Git.

## Metadata Parity (`projections/gemini/gemini_projection.cue`)

| Field | Value |
| :--- | :--- |
| `name` | `brain-ledger` |
| `status` | `active` |
| `bundleFormat` | `skill_md` |
| `invocation` | `["/", "@", "auto"]` |
| `stackable` | `true` |
| `actuationScope` | `gdrive_ledger_only` |

## Canonical Ledger Format (`v1.1.0-edge`)

1. **Raw `application/json` Snapshots (Zero Google Docs Auto-Conversion):**
   - Every new thread summary, handoff, or structured artifact is stored as raw `application/json` conforming to `kernel/brain_ledger_schema.cue` (`#BrainLedgerEntry`) with RFC3339 `time.Time` timestamps and SemConv attributes matching `semconv/model/brain_ledger.yaml` (`brain.namespace`, `brain.project`, `observer.domain`, `cue.contract_rev`).
   - Naming convention:
     - `gemini-brain/threads/<thread_id>--<slug>/{summary|handoff|artifact}_<YYYYMMDD-HHMM>.json`
     - `kernel-brain/threads/<thread_id>--<slug>/{summary|handoff|artifact}_<YYYYMMDD-HHMM>.json`
     - `agy-brain/threads/<thread_id>--<slug>/{summary|handoff|artifact}_<YYYYMMDD-HHMM>.json`
2. **On-Demand Markdown Rendering:**
   - Human-readable `.md` rolling digests and GitHub Discussion/Issue bodies are derived views rendered on demand via Weaver Jinja2 templates (`semconv/templates/brain_ledger_v1.md.j2`, `github_discussion.md.j2`, `notebook_digest.md.j2`).
3. **Strict Single-Writer & Read-Only Boundaries:**
   - **Git-mirrored folders (`/kernel/`, `/projections/`, `/host-brain/` contracts, `CONTRACTS.sha256`):** Strictly **read-only** in Google Drive. Never write `*_v1.1.0.*` or Google Doc copies into mirrored contract directories; all contract changes flow through signed Git PRs/commits (`gittuf`) and one-way `rclone copy --drive-skip-gdocs --tpslimit 4`.
   - **`agy-brain/`:** Strictly read-only for cloud Gemini sessions; written exclusively by local `agy` / `observerd-sync`.
   - **`gemini-brain/` & `kernel-brain/`:** Append-only JSON writes by cloud Gemini (`kernel-brain/threads/*.json` feeds the `go-github` conversation-centric pipeline with `mutateKernelOnSync: false`).
   - **`Private Case Files/`:** Drive-only, human-only, never committed to Git.
4. **Closed-Loop Handoff Intake:**
   - Cloud proposals land in `gemini-brain/threads/<thread_id>--<slug>/handoff_<YYYYMMDD-HHMM>.json` (`status: "handoff"`, `target_brain: "agy"`).
   - Local `agy` pulls them on-demand via `SessionStart` (`scripts/agy_session_start_intake.sh`) or stateless client rotation (`scripts/agy_relay.sh`), validating incoming JSON fail-closed against `#BrainLedgerEntry` before execution.
