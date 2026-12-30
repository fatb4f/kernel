# External Observer Adaptive Feedback Controller — Kernel (`github.com/fatb4f/kernel`)

Canonical Git source of truth for the domain-agnostic **External Observer Adaptive Feedback Controller** CUE contracts (`kernel/contracts/`), architecture & wire specs (`kernel/specs/`), generic projections (`kernel/projections/{host,gemini}/`), OpenSSF Gemara Layer 3 security policy, and OpenTelemetry Weaver V2 semantic conventions.

## Git vs. Google Drive Boundary (3-Pillar Drive Layout)

| Component | Source of Truth | Sync Direction | Visibility |
| :--- | :--- | :--- | :--- |
| `kernel/{contracts,specs,projections/{host,gemini}}/`, `cue.mod/module.cue`, `CONTRACTS.sha256` | **Git** (`github.com/fatb4f/kernel`) | **One-way Git -> Drive `/kernel/`** (`rclone copy` + `copyto`) | Public |
| Business or case projections (e.g. `case-ledger-example`, `hospitality-ops-example`) | **Separate Private Git repos** | Private workflow only | Private |
| `brains/{agy,gemini,kernel,host,references}/`, `projects/` | **Google Drive only** | Never committed to Git | Private Drive |

> **NotebookLM vs. Gemini Drive Tools:** NotebookLM natively ingests the `.md` blueprints under `/kernel/` and digests under `/brains/{agy,host}/digests/`, while Gemini Drive tools read both `.cue` and `.md` plain-text mirrors.

## Repository Layout

- `cue.mod/` — Unified CUE module (`github.com/fatb4f/kernel@v0`, `cue edge` / `v0.19.0`, importing `github.com/gemaraproj/gemara@v1.6.0`). Mirrored into Drive `/kernel/cue.mod/module.cue`.
- `kernel/contracts/` — Domain-agnostic `observerkernel` schemas (`kernel_contract.cue`, `brain_ledger_schema.cue`, `daemon_consolidation_contract.cue`, `relay_contract.cue`).
- `kernel/specs/` — Architecture blueprints and wire protocols (`kernel_blueprint.md`, `daemon_consolidation_blueprint.md`, `bridge-protocol.md`).
- `kernel/projections/host/` & `kernel/projections/gemini/` — Generic projections (`package host` unifying `host_projection.cue` + `plant_contract.cue`, and `package gemini`) instantiating `observerkernel.#ObserverKernel`.
- `policy/kernel-policy.yaml` — OpenSSF Gemara Layer 3 `#Policy` scoping OSPS Baseline adoption.
- `semconv/` — OpenTelemetry Weaver V2 (`definition/2`) semantic conventions mapping `gemara.*` attributes alongside `agy.synthetic.hypothesis`.
- `tests/fixtures/` — Cross-contract positive parity tests and fail-closed adversarial negative tests (`#ShadowPromotionGate`, `#ObserverKernel`, `#RelayDispatchGate`).
- `ops/rclone/` & `ops/systemd/` — Strict allowlist one-way rate-limited Drive mirroring (`rclone copy --drive-skip-gdocs --tpslimit 4`) into Drive `/kernel/` and portable `systemd --user` units.
- `observerd/`, `agy-cue-bridge/`, `skills/` — Phase 2 Rust daemon, Go `cue edge` evaluator sidecar, and versioned skill bundles.
- `docs/references/` — Security and governance guides (including [gittuf Phase 1.5](docs/references/gittuf-phase-1.5.md)).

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
- **Phase 1.5 Policy:** Path-level signed Git policy over `kernel/`, `cue.mod/`, and `CONTRACTS.sha256` via `gittuf` (see [docs/references/gittuf-phase-1.5.md](docs/references/gittuf-phase-1.5.md)).
