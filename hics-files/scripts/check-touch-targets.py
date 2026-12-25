#!/usr/bin/env python3
"""Run the keyboard/accessibility touch-target audit and require its target checks to pass."""
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
result = subprocess.run(
    [sys.executable, "-B", str(ROOT / "qa/keyboard/acceptance.py")],
    cwd=ROOT, timeout=300, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
)
text = result.stdout.decode(errors="replace")
required = (
    "mouse-targets", "touch-targets", "filter-error-range-touch",
    "folder-tree-row-touch", "batch-rename-toggle-touch",
)
for check in required:
    if not re.search(rf"^PASS REQ-A11Y-035 {re.escape(check)}:", text, re.M):
        print(text)
        raise SystemExit(f"touch-target audit missing PASS {check}")
if re.search(r"^FAIL REQ-A11Y-035 ", text, re.M):
    print(text)
    raise SystemExit("touch-target audit contains failed checks")
if not re.search(r"^PASS REQ-A11Y-033 scaled-interactive-geometry:", text, re.M):
    print(text)
    raise SystemExit("scaled interactive geometry audit missing")
print("PASS touch targets static=5 scaled_geometry=1")
