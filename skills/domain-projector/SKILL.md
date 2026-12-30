---
name: domain-projector
description: Scaffolds new kernel/projections/<domain>/ CUE contracts and blueprints isomorphic to observerkernel.#ObserverKernel (v1.1.0-edge) while enforcing strict public vs. private repository boundaries.
version: 1.1.0-edge
actuation_scope: gdrive_ledger_only
invocation:
  - "/"
stackable: true
---

# Domain Projector (`domain-projector`)

Scaffolding skill for projecting the domain-agnostic External Observer Adaptive Feedback Controller kernel (`kernel/contracts/kernel_contract.cue`) onto new operational domains (e.g., `android-edge`, `hospitality-ops-example`, `case-ledger-example`).

## Repository Visibility Boundary (Mandatory)
- **Public (`github.com/fatb4f/kernel`):** Only generic, sanitized projections (`kernel/projections/host/`, `kernel/projections/gemini/`, future `kernel/projections/android-edge/`) and sanitized illustrative examples (`hospitality-ops-example`, `case-ledger-example`).
- **Separate Private Git Repositories:** Real business operations, vendor credentials, client records, and personal case projections MUST live in dedicated private repositories importing `github.com/fatb4f/kernel@v0` via `cue.mod/module.cue`.
- **Never in Git (Drive-only):** Sensitive personal case files (`projects/`), raw conversation logs (`brains/`), and runtime rolling digests.

## Scaffolding Steps

1. **Register Domain Kind & Actuation Boundary:**
   - Choose `#DomainKind` (`workstation` | `mobile_edge` | `business_ops` | `case_ledger` | `knowledge_mesh`), `innerLoopOwner` (`observerd` | `hachineo_leaf` | `none`), `actuationBoundary` (`fail_closed_cue` | `human_only` | `readonly_edge_sync`), and `gemaraExport` (`true` for GRC/audit interchange domains, `false` for pure native Weaver+CUE domains).
2. **Author `kernel/projections/<domain>/<domain>_projection.cue`:**
   - Declare a dedicated package (`package <domain>`) importing `"github.com/fatb4f/kernel/kernel/contracts:observerkernel"` and instantiating `observerkernel.#ObserverKernel`.
   - Classify every emitter (`external_uncontrolled` MUST set `readOnly: true`, append-only ingress -> `daily_exception_queue`; `internal_controlled` commands require `strict_pre_commit_cue_acid`, `requireCueVerdict: true`, `requireHumanConfirm: true`).
   - Declare domain `#PolicyRule` entries (seeded rules in `mode: "shadow"`, `antiRecursionGuard: "telemetry.source != \"weaver.live_check\""`) and matching `#SyntheticHypothesis` probes (`agy.synthetic.hypothesis: true`).
   - Populate `#VcsBoundary` (`codeWorkspaceFs: "local_posix"`, `syncDirection: "one_way_git_to_drive"`), `#LedgerFormatSpec` (`canonicalMime: "application/json"`, `mutateKernelOnSync: false`), and `#GemaraProjection` (`hotPathAllowed: false`).
3. **Author `kernel/projections/<domain>/<domain>_projection_blueprint.md`:**
   - Document the 1-to-1 kernel plane mapping, trust boundaries, rolling digest sources (`<= 300`), and closed-loop feedback path.
4. **Validate Fail-Closed Before Proposal:**
   - Add positive and adversarial negative CUE fixtures under `tests/fixtures/{positive,negative}/` verifying read-only external emitters, shadow-gate bounds, and `hotPathAllowed: false`.
   - Verify `cue fmt --check`, `cue vet -c`, `CONTRACTS.sha256` (for public generic projections), and zero sensitive identifiers before proposing via PR or `handoff_*.json`.
