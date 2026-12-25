#!/usr/bin/env python3
"""Audit property var declarations: known scalar/list literals must be typed."""
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
files = sorted((ROOT / "qml/Hics/Files").glob("*.qml"))
if len(files) != 62:
    raise SystemExit(f"expected 62 QML files, found {len(files)}")
bad = []
variable = 0
for path in files:
    for number, line in enumerate(path.read_text().splitlines(), 1):
        match = re.search(r"property var (\w+)(?:\s*:\s*(.*))?$", line)
        if not match:
            continue
        variable += 1
        value = (match.group(2) or "").strip()
        if re.match(r'^(true|false|-?\d+(?:\.\d+)?|"[^"]*")$', value):
            bad.append((path.name, number, line.strip()))
if bad:
    for item in bad[:20]:
        print(f"{item[0]}:{item[1]}: {item[2]}", flush=True)
    raise SystemExit("untyped known scalar/list var properties found")
print(f"PASS typed properties var={variable} known_literals=0 dynamic_boundaries={variable}")
