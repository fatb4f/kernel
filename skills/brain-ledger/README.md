# `brain-ledger` Skill Specification (Public Boundary Mirror)

This document defines the public contract for the active **`brain-ledger`** skill declared in `kernel/projections/gemini/gemini_projection.cue` (`#GeminiSkillSpec`). All actual conversation threads, digests, and inbox artifacts remain strictly **Drive-only** and are never committed to Git.

## Metadata Parity (`kernel/projections/gemini/gemini_projection.cue`)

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
   - Every new thread summary, handoff, or structured artifact is stored as raw `application/json` conforming to `kernel/contracts/brain_ledger_schema.cue` (`#BrainLedgerEntry`) with RFC3339 `time.Time` timestamps and SemConv attributes matching `semconv/model/brain_ledger.yaml` (`brain.namespace`, `brain.project`, `observer.domain`, `cue.contract_rev`).
   - Naming convention (3-pillar Drive layout):
     - `brains/gemini/threads/<thread_id>--<slug>/{summary|handoff|artifact}_<YYYYMMDD-HHMM>.json`
     - `brains/kernel/threads/<thread_id>--<slug>/{summary|handoff|artifact}_<YYYYMMDD-HHMM>.json`
     - `brains/agy/threads/<thread_id>--<slug>/{summary|handoff|artifact}_<YYYYMMDD-HHMM>.json`
2. **On-Demand Markdown Rendering:**
   - Human-readable `.md` rolling digests (`brains/agy/digests/rolling_digest_latest.md`, `brains/host/digests/telemetry_digest_latest.md`) and GitHub Discussion/Issue bodies are derived views rendered on demand via Weaver Jinja2 templates (`semconv/templates/brain_ledger_v1.md.j2`, `github_discussion.md.j2`, `notebook_digest.md.j2`).
3. **Strict Single-Writer & Read-Only Boundaries:**
   - **Git-mirrored pillar (`/kernel/`):** Strictly **read-only** in Google Drive (`contracts/`, `specs/`, `projections/`, `cue.mod/module.cue`, `CONTRACTS.sha256`). Never write `*_v1.1.0.*` or Google Doc copies into `/kernel/`; all contract changes flow through signed Git PRs/commits (`gittuf`) and one-way `rclone copy --drive-skip-gdocs --tpslimit 4`.
   - **`brains/agy/`:** Strictly read-only for cloud Gemini sessions; written exclusively by local `agy` / `observerd-sync`.
   - **`brains/gemini/` & `brains/kernel/`:** Append-only JSON writes by cloud Gemini (`brains/kernel/threads/*.json` feeds the `go-github` conversation-centric pipeline with `mutateKernelOnSync: false`).
   - **`projects/`:** Drive-only, human-only private case workspaces, never committed to Git.
4. **Closed-Loop Handoff Intake:**
   - Cloud proposals land in `brains/gemini/threads/<thread_id>--<slug>/handoff_<YYYYMMDD-HHMM>.json` (`status: "handoff"`, `target_brain: "agy"`).
   - Local `agy` pulls them on-demand via `SessionStart` (`scripts/agy_session_start_intake.sh`) or stateless client rotation (`scripts/agy_relay.sh`), validating incoming JSON fail-closed against `#BrainLedgerEntry` before execution.
