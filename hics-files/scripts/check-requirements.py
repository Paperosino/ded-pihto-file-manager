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
* source anchors resolve to that exact ID and every numbered table row is inventoried.

Usage: python3 scripts/check-requirements.py [path]
Exit: 0 ok, 1 violations, 2 usage.
"""
from __future__ import annotations

import json
import re
import sys
from pathlib import Path

STATUSES = {"unassessed", "partial", "met", "not-applicable", "excluded", "blocked"}
REQUIRED_FIELDS = {"id", "source", "line", "level", "status"}
TABLE_ID = re.compile(r"^\|\s*`?(REQ-[A-Z0-9]+-[0-9]{3})\b", re.M)


def check_anchor(entry, sources):
    rid = entry["id"]
    lines = sources.get(entry["source"])
    if lines is None:
        return f"{rid}: missing specification file {entry['source']!r}"
    index = entry["line"]
    if type(index) is not int or not 1 <= index <= len(lines):
        return f"{rid}: invalid source line {index!r}"
    if not re.search(rf"\b{re.escape(rid)}\b", lines[index - 1]):
        return f"{rid}: stale anchor {entry['source']}:{index}"
    return None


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

    sources = {p.relative_to(root).as_posix(): p.read_text().splitlines()
               for p in (root / "docs/spec").glob("*.md")}
    table_ids = {rid for lines in sources.values() for rid in TABLE_ID.findall("\n".join(lines))}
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
        if rid == "REQ-OPS-130":
            if (status != "excluded" or rid in table_ids or entry.get("related") != "REQ-OPS-944"
                    or "REQ-OPS-944" not in table_ids or not entry.get("decision")
                    or entry["source"] != "docs/spec/07-file-operations.md" or entry["line"] != 622):
                problems.append(f"{rid}: invalid historical exclusion")
        elif status == "excluded":
            problems.append(f"{rid}: no approved exclusion")
        elif error := check_anchor(entry, sources):
            problems.append(error)
        if status == "not-applicable":
            if rid != "REQ-ENG-162" or not entry.get("decision") or not entry.get("remaining"):
                problems.append(f"{rid}: temporary exception requires an approved return condition")
            else:
                import tomllib
                version = tomllib.loads((root / "Cargo.toml").read_text())["workspace"]["package"]["version"]
                if version.split(".")[0] != "0":
                    problems.append(f"{rid}: major change, reopen migration acceptance")
        if status not in STATUSES:
            problems.append(f"{rid}: unknown status {status!r}")
        if status == "met":
            for field in ("implementation_evidence", "verification_evidence"):
                if not entry.get(field):
                    problems.append(f"{rid}: status met requires {field}")

    if "REQ-OPS-130" not in seen:
        problems.append("REQ-OPS-130: missing historical record")
    problems.extend(f"{rid}: missing requirement" for rid in sorted(table_ids - seen))
    if problems:
        print("check-requirements: violations\n" + "\n".join(problems[:40]))
        return 1

    from collections import Counter

    counts = Counter(entry["status"] for entry in requirements)
    total = len(requirements)
    active = total - counts["excluded"] - counts["not-applicable"]
    met = counts.get("met", 0)
    print(
        f"check-requirements: PASS ({total} requirements, "
        + ", ".join(f"{name}={count}" for name, count in sorted(counts.items()))
        + f"; active met = {met}/{active} ({met * 100 / active:.2f}%))"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))