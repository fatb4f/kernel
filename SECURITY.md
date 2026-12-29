# Security Policy

## Supported Versions

Security fixes and contract updates apply to the `main` branch of `github.com/fatb4f/kernel`.

## Reporting a Vulnerability

Please report security vulnerabilities privately using GitHub Security Advisories:

- https://github.com/fatb4f/kernel/security/advisories/new

Do **not** open public issues for suspected security vulnerabilities, secret exposures, or guardrail bypasses.

### Response Expectations
- Initial acknowledgment: within 72 hours.
- Triage and remediation plan: within 7 days for confirmed issues.

## Supply-Chain & Contract Integrity

- **Executable Contract Source of Truth:** All `.cue` schemas, projections, host plant specs, and Gemara Layer 3 policies are versioned in Git and validated fail-closed on `cue edge` in CI (`just ci`).
- **SLSA v1.1 Provenance Attestations:** Every push to `main` (and release tag) generates a keyless Sigstore-backed SLSA v1.1 provenance attestation for `CONTRACTS.sha256` via `actions/attest-build-provenance`. Verify attestations with:
  ```bash
  gh attestation verify CONTRACTS.sha256 --repo fatb4f/kernel
  ```
- **Automated Security Hygiene:** This repository runs OpenSSF Scorecard, Dependabot (`github-actions`), and Privateer OSPS Baseline assessments in GitHub Actions with all actions pinned to full 40-character commit SHAs and minimal per-job permissions.
- **No Sensitive Case Data:** Sensitive records, personal case files, and cross-brain logs remain strictly outside Git (Google Drive only) and are excluded from one-way mirroring.
