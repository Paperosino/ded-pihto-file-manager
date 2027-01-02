#!/usr/bin/env python3
"""REQ-ENG-023: every unsafe site must have a preceding // SAFETY: rationale."""
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
problems = []
total = 0
for path in sorted((ROOT / "crates").rglob("*.rs")):
    text = path.read_text(errors="ignore")
    allowed = "/src/sys/" in str(path) or "/src/ffi/" in str(path)
    for match in re.finditer(r"\bunsafe\s*(?:\{|fn\b|trait\b|impl\b)", text):
        total += 1
        before = text[max(0, match.start() - 800):match.start()].splitlines()
        if not allowed:
            problems.append(f"{path}: unsafe outside allowed boundary")
        if not any("// SAFETY:" in line for line in before[-6:]):
            problems.append(f"{path}: unsafe without nearby // SAFETY: rationale")
if problems:
    print("\n".join(problems[:30]), file=sys.stderr)
    raise SystemExit("unsafe rationale audit failed")
print(f"PASS unsafe rationale sites={total} allowed_boundaries=2")
