# `skills/` — Versioned Agent Skill Bundles

Versioned `SKILL.md` bundles and boundary specs matching `#GeminiSkillSpec` in [kernel/projections/gemini/gemini_projection.cue](../kernel/projections/gemini/gemini_projection.cue) (`v1.1.0-edge`). All Drive-only thread logs, personal case files, and runtime digests remain strictly outside this public repository.

## Skill Parity Table

| Skill Bundle | Path | Status in Projection | Actuation Scope | Invocation |
| :--- | :--- | :--- | :--- | :--- |
| **`brain-ledger`** | [`skills/brain-ledger/README.md`](brain-ledger/README.md) | `active` | `gdrive_ledger_only` | `/`, `@`, `auto` |
| **`kernel-contract-reviewer`** | [`skills/kernel-contract-reviewer/SKILL.md`](kernel-contract-reviewer/SKILL.md) | `planned` *(bundle authored in Phase 2)* | `readonly_review` | `/`, `@` |
| **`notebook-digest-curator`** | [`skills/notebook-digest-curator/SKILL.md`](notebook-digest-curator/SKILL.md) | `planned` *(bundle authored in Phase 2)* | `gdrive_ledger_only` | `/`, `@` |
| **`domain-projector`** | [`skills/domain-projector/SKILL.md`](domain-projector/SKILL.md) | `planned` *(bundle authored in Phase 2)* | `gdrive_ledger_only` | `/` |

## Invariants
- Every skill respects **Git as single source of truth** for `kernel/` (`contracts/`, `specs/`, `projections/{host,gemini}/`), `cue.mod/module.cue`, `policy/`, `semconv/`, and `CONTRACTS.sha256`.
- No cloud skill holds direct local workstation actuation authority; all host proposals flow through `handoff_*.json` (`#BrainLedgerEntry`) -> `agy-cue-bridge` (`#RelayDispatchGate` / `#ShadowPromotionGate`) -> explicit human confirmation.
