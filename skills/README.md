# `skills/` — Custom Agent Skill Bundles (Phase 2)

Reserved directory for versioned `SKILL.md` bundles defined in `projections/gemini/gemini_projection.cue`:

- `brain-ledger/` — Cross-brain Drive ledger sync, inbox ingestion, and `handoff_*.md` proposal authoring (`agy-brain/`, mirrored `kernel/`, and mirrored `projections/` strictly read-only in Drive).
- `kernel-contract-reviewer/` — Read-only contract & `#ShadowPromotionGate` PR review helper.
- `notebook-digest-curator/` — Bounded rolling Markdown digest curation (`<= 300` sources per Notebook) and candidate `#SyntheticHypothesis` drafting.
- `domain-projector/` — Scaffolds new `projections/<domain>/` CUE contracts and blueprints (private business/case domains live in separate private repositories).
