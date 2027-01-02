#!/usr/bin/env python3
"""Verify UI probes derive pointer geometry from items/accessible positions, not the screen."""
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
files = []
for base in ("qa", "scripts"):
    for path in (ROOT / base).rglob("*"):
        if not path.is_file() or path.suffix not in (".cpp", ".h", ".py"):
            continue
        if path.name in {"acceptance.py", "check-test-suite.py", "test-check-test-suite.py"} or path.resolve() == Path(__file__).resolve():
            continue
        files.append(path)
absolute = re.compile(
    r"\b(?:mapToGlobal|mapFromGlobal)\s*\(|\bQScreen\b|\bQCursor::pos\b|"
    r"\bprimaryScreen\b|\bavailableGeometry\b|\bdesktopAvailable"
)
problems = []
for path in sorted(files):
    text = path.read_text(errors="ignore")
    if absolute.search(text):
        problems.append(f"{path.relative_to(ROOT)}: absolute screen geometry")
    if path.suffix in (".cpp", ".h") and re.search(r"QTest::(?:mouseClick|mouseDClick|mouseMove)", text):
        if not re.search(r"mapTo(?:Scene|Item)|boundingRect|mapFrom", text):
            problems.append(f"{path.relative_to(ROOT)}: pointer test without item mapping")
if problems:
    print("\n".join(problems), file=__import__("sys").stderr)
    raise SystemExit("UI test geometry dependency found")
print(f"PASS UI test geometry independent files={len(files)}")
