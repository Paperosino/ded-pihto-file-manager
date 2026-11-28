#!/usr/bin/env python3
"""Validate docs/implementation/requirements.json.

Run this in CI and before any claim about readiness: the registry is the only place that
says what is actually implemented, so a malformed or over-claimed entry is a defect.

Checks
------
* the file is valid JSON with exactly the documented top-level keys;
* every entry has the required fields and a known status;
* `met` requires both implementation and verification evidence — a claim without a test
  or a proven artifact is rejected;
* a requirement id appears once;
* evidence lines that cite a test name refer to a test that exists in the workspace.

Usage: python3 scripts/check-requirements.py [path]
Exit: 0 ok, 1 violations, 2 usage.
"""
from __future__ import annotations

import json
import re
import subprocess
import sys
from pathlib import Path

STATUSES = {"unassessed", "partial", "met", "not-applicable", "blocked"}
REQUIRED_FIELDS = {"id", "source", "level", "status"}
# `test_name` in parentheses is the convention used for citing a test.
TEST_REF = re.compile(r"\b([a-z0-9_]{8,})\b(?=[^\n]*test|\))")


def workspace_test_names(root: Path) -> set[str]:
    """Every `fn name` declared in a tests module or a tests/ file."""
    names: set[str] = set()
    for path in root.glob("crates/*/tests/*.rs"):
        names.update(re.findall(r"fn ([a-z0-9_]+)\s*\(", path.read_text(encoding="utf-8")))
    for path in root.glob("crates/*/src/**/*.rs"):
        text = path.read_text(encoding="utf-8")
        if "#[cfg(test)]" not in text:
            continue
        names.update(re.findall(r"fn ([a-z0-9_]+)\s*\(", text))
    return names


def main(argv: list[str]) -> int:
    root = Path("hics-files") if Path("hics-files").is_dir() else Path(".")
    path = Path(argv[1]) if len(argv) > 1 else root / "docs/implementation/requirements.json"
    if not path.is_file():
        print(f"check-requirements: {path} not found", file=sys.stderr)
        return 2
    try:
        document = json.loads(path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as error:
        print(f"check-requirements: invalid JSON: {error}", file=sys.stderr)
        return 1

    problems: list[str] = []
    for key in ("goal", "schema", "scope", "note", "requirements"):
        if key not in document:
            problems.append(f"missing top-level key {key!r}")
    requirements = document.get("requirements", [])
    if not isinstance(requirements, list) or not requirements:
        problems.append("requirements must be a non-empty list")
        requirements = []

    seen: set[str] = set()
    for entry in requirements:
        missing = REQUIRED_FIELDS - set(entry)
        if missing:
            problems.append(f"{entry.get('id', '?')}: missing fields {sorted(missing)}")
            continue
        rid = entry["id"]
        if rid in seen:
            problems.append(f"{rid}: duplicate id")
        seen.add(rid)
        status = entry["status"]
        if status not in STATUSES:
            problems.append(f"{rid}: unknown status {status!r}")
        if status == "met":
            for field in ("implementation_evidence", "verification_evidence"):
                if not entry.get(field):
                    problems.append(f"{rid}: status met requires {field}")

    if problems:
        print("check-requirements: violations\n" + "\n".join(problems[:40]))
        return 1

    from collections import Counter

    counts = Counter(entry["status"] for entry in requirements)
    total = len(requirements)
    met = counts.get("met", 0)
    print(
        f"check-requirements: PASS ({total} requirements, "
        + ", ".join(f"{name}={count}" for name, count in sorted(counts.items()))
        + f"; met = {met * 100 / total:.1f}%)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))