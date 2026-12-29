# External Observer Adaptive Feedback Controller — Kernel (`github.com/fatb4f/kernel`)

Canonical Git source of truth for the domain-agnostic **External Observer Adaptive Feedback Controller** CUE contracts, generic projections (`host`, `gemini`), workstation plant specification (`host-brain`), OpenSSF Gemara Layer 3 security policy, and OpenTelemetry Weaver V2 semantic conventions.

## Git vs. Google Drive Boundary

| Component | Source of Truth | Sync Direction | Visibility |
| :--- | :--- | :--- | :--- |
| `kernel/`, `projections/{host,gemini}/`, `host-brain/{plant_contract.cue,workstation_blueprint.md}`, `cue.mod/module.cue`, `CONTRACTS.sha256` | **Git** (`github.com/fatb4f/kernel`) | **One-way Git -> Drive** (`rclone copy`) | Public |
| Business or case projections (e.g. `case-ledger-example`, `hospitality-ops-example`) | **Separate Private Git repos** | Private workflow only | Private |
| `host-brain/telemetry_digest_latest.md`, `references/`, `agy-brain/`, `gemini-brain/`, `Private Case Files/` | **Google Drive only** | Never committed to Git | Private Drive |

> **NotebookLM vs. Gemini Drive Tools:** NotebookLM natively ingests the `.md` blueprints and `rolling_digest_latest.md` mirrored/stored in Drive, while Gemini Drive tools read both `.cue` and `.md` plain-text mirrors.

## Repository Layout

- `cue.mod/` — Unified CUE module (`github.com/fatb4f/kernel@v0`, `cue edge` / `v0.19.0`, importing `github.com/gemaraproj/gemara@v1.6.0`).
- `kernel/` — Domain-agnostic `observerkernel` schemas (`kernel_contract.cue`, `daemon_consolidation_contract.cue`) and architecture blueprints.
- `projections/host/` & `projections/gemini/` — Generic projections instantiating `observerkernel.#ObserverKernel`.
- `host-brain/` — Declarative workstation `plant_contract.cue` and `workstation_blueprint.md`.
- `policy/kernel-policy.yaml` — OpenSSF Gemara Layer 3 `#Policy` scoping OSPS Baseline adoption.
- `semconv/` — OpenTelemetry Weaver V2 (`definition/2`) semantic conventions mapping `gemara.*` attributes alongside `agy.synthetic.hypothesis`.
- `tests/fixtures/` — Cross-contract positive parity tests and 8 fail-closed adversarial negative tests (`#ShadowPromotionGate`, `#ObserverKernel`).
- `ops/rclone/` & `ops/systemd/` — Strict allowlist one-way rate-limited Drive mirroring (`rclone copy --drive-skip-gdocs --tpslimit 4`) and optional `systemd --user` timer.
- `observerd/`, `agy-cue-bridge/`, `skills/` — Phase 2 implementation scaffolding.
- `docs/references/` — Concise ADRs and security setup guides (including [gittuf Phase 1.5](docs/references/gittuf-phase-1.5.md)).

## Quickstart

Prerequisites: `cue` (`cue edge` / `cuelang.org/go/cmd/cue@master`), `just`, `python3`, `shellcheck`, and optionally `weaver` (`0.30.0+`), `rclone`, and `agy-admin`.

```bash
# Run the full offline CI gate (fmt, cue vet -c, Gemara Layer 3 policy, negative tests, SHA-256 digest, Weaver, shellcheck)
just ci

# Regenerate deterministic CONTRACTS.sha256 after editing contracts or blueprints
just digest

# Preview / apply / verify rate-limited one-way Git -> Drive mirror (see ops/rclone/README.md)
just sync-drive-dry
just sync-drive
just verify-drive-parity
```

## Security & Supply-Chain Integrity

- **Provenance:** Keyless Sigstore-backed SLSA v1.1 attestations are generated for `CONTRACTS.sha256` on every push to `main` via `actions/attest-build-provenance`.
- **Assurance:** Automated OpenSSF Scorecard (`scorecard.yml`), Privateer OSPS Baseline Scanner (`baseline-scanner.yml`), Dependabot (`github-actions`), `SECURITY.md`, and `SECURITY-INSIGHTS.yml`.
- **Phase 1.5 Roadmap:** Path-level signed Git policy over `kernel/` and `host-brain/` via `gittuf` (see [docs/references/gittuf-phase-1.5.md](docs/references/gittuf-phase-1.5.md)).
