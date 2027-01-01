#!/usr/bin/env python3
"""Generate or verify deterministic SHA-256 digests for Git-owned contracts and blueprints."""

from __future__ import annotations

import argparse
import hashlib
import pathlib
import sys

CANONICAL_FILES = [
    "cue.mod/module.cue",
    "kernel/contracts/brain_ledger_schema.cue",
    "kernel/contracts/daemon_consolidation_contract.cue",
    "kernel/contracts/kernel_contract.cue",
    "kernel/contracts/relay_contract.cue",
    "kernel/contracts/workspace_binding_schema.cue",
    "kernel/projections/gemini/gemini_projection.cue",
    "kernel/projections/gemini/gemini_projection_blueprint.md",
    "kernel/projections/host/host_projection.cue",
    "kernel/projections/host/host_projection_blueprint.md",
    "kernel/projections/host/plant_contract.cue",
    "kernel/projections/host/workstation_blueprint.md",
    "kernel/specs/bridge-protocol.md",
    "kernel/specs/daemon_consolidation_blueprint.md",
    "kernel/specs/kernel_blueprint.md",
]

MANIFEST_PATH = pathlib.Path("CONTRACTS.sha256")


def sha256_file(path: pathlib.Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


def render_manifest(root: pathlib.Path) -> str:
    lines: list[str] = []
    for rel in sorted(CANONICAL_FILES):
        target = root / rel
        if not target.is_file():
            raise FileNotFoundError(f"missing canonical contract file: {rel}")
        lines.append(f"{sha256_file(target)}  {rel}")
    return "\n".join(lines) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--write", action="store_true", help="Write CONTRACTS.sha256")
    group.add_argument("--check", action="store_true", help="Verify CONTRACTS.sha256")
    args = parser.parse_args()

    root = pathlib.Path.cwd()
    expected = render_manifest(root)
    manifest = root / MANIFEST_PATH

    if args.write:
        manifest.write_text(expected, encoding="utf-8")
        print(f"Wrote {MANIFEST_PATH} ({len(CANONICAL_FILES)} files)")
        return 0

    if not manifest.is_file():
        print(f"ERROR: {MANIFEST_PATH} does not exist. Run: just digest", file=sys.stderr)
        return 1

    actual = manifest.read_text(encoding="utf-8")
    if actual != expected:
        print(f"ERROR: {MANIFEST_PATH} is out of date. Run: just digest", file=sys.stderr)
        return 1

    print(f"OK: {MANIFEST_PATH} matches all {len(CANONICAL_FILES)} canonical contract files")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
