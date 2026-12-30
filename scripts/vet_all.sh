#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

echo "==> [1/6] Checking CUE formatting"
mapfile -t cue_files < <(find kernel projections host-brain tests/fixtures -name '*.cue' | sort)
if [ "${#cue_files[@]}" -eq 0 ]; then
	echo "ERROR: no .cue files found" >&2
	exit 1
fi
cue fmt --check "${cue_files[@]}"

echo "==> [2/6] Vetting unified CUE module & positive cross-contract fixtures (cue edge)"
cue vet -c ./kernel ./projections/host ./projections/gemini ./host-brain ./tests/fixtures/positive

echo "==> [3/6] Vetting Gemara Layer 3 policy (policy/kernel-policy.yaml)"
cue vet -c -d '#Policy' github.com/gemaraproj/gemara@v1 policy/kernel-policy.yaml

echo "==> [4/6] Running adversarial negative fixtures (all must fail closed)"
neg_count=0
for f in tests/fixtures/negative/*.cue; do
	neg_count=$((neg_count + 1))
	if cue vet -c "$f" >/dev/null 2>&1; then
		echo "ERROR: negative fixture unexpectedly passed: $f" >&2
		exit 1
	fi
	echo "  PASS (rejected as expected): $f"
done
if [ "$neg_count" -eq 0 ]; then
	echo "ERROR: no negative fixtures found" >&2
	exit 1
fi

echo "==> [5/6] Verifying deterministic CONTRACTS.sha256 manifest"
python3 scripts/contract_digest.py --check

echo "==> [6/6] Optional toolchain checks (Weaver V2 semconv + Rego policies + agy-admin policy)"
if command -v weaver >/dev/null 2>&1; then
	weaver registry check --future -r semconv/ -p semconv/policies/
	weaver registry check --future --v2 -r semconv/ -p semconv/policies/
else
	echo "  SKIP: weaver not installed on PATH"
fi

if command -v agy-admin >/dev/null 2>&1; then
	agy-admin policy check --workspace "$ROOT_DIR"
else
	echo "  SKIP: agy-admin not installed on PATH"
fi

echo "ALL CHECKS PASSED"
