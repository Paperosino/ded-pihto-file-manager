#!/usr/bin/env python3
"""Index normative requirements, including A11Y/I18N and non-leading ID columns."""
import argparse
import json
import re
from pathlib import Path

root = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser()
parser.add_argument("--json", action="store_true")
args = parser.parse_args()
rows = {}
errors = []
for path in sorted((root / "docs/spec").glob("[0-9][0-9]-*.md")):
    fenced = False
    for number, line in enumerate(path.read_text().splitlines(), 1):
        if line.lstrip().startswith("```"):
            fenced = not fenced
            continue
        if fenced or not line.startswith("|"):
            continue
        cells = [cell.strip().strip("`") for cell in re.split(r"(?<!\\)\|", line)[1:-1]]
        levels = [cell for cell in cells if cell in ("MUST", "MUST NOT", "SHOULD", "MAY")]
        ids = [cell for cell in cells if re.fullmatch(r"REQ-[A-Z0-9]+-[0-9]+", cell)]
        if not levels:
            continue
        for identifier in ids:
            item = {"source": str(path.relative_to(root)), "line": number, "level": levels[0], "row": line}
            if identifier in rows:
                errors.append(f"duplicate definition: {identifier}")
            rows[identifier] = item
if args.json:
    print(json.dumps({"requirements": rows, "errors": errors}, ensure_ascii=False, indent=2))
else:
    print(f"{len(rows)} normative requirements; {len(errors)} duplicate definitions")
    for error in errors:
        print(error)
raise SystemExit(bool(errors))
