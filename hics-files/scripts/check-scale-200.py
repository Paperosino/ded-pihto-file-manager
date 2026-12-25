#!/usr/bin/env python3
"""Run the component-level 200 % UI-scale regressions used by A11Y-033."""
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
tests = (
    "scripts/test-empty-state-scale.py",
    "scripts/test-palette-scale.py",
    "scripts/test-typeahead-pointer.py",
    "scripts/test-batch-rename-accessibility.py",
)
for test in tests:
    result = subprocess.run([sys.executable, "-B", test], cwd=ROOT, timeout=300,
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    if result.returncode:
        sys.stdout.write(result.stdout.decode(errors="replace"))
        raise SystemExit(f"scale-200 regression failed: {test}")
print("PASS scale 200 screens=empty-state,palette,typeahead,batch-rename dialogs=properties-shared")
