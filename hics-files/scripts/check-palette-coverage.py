#!/usr/bin/env python3
"""Prove the command palette offers every registered interaction action."""
import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "qa/keyboard"))
import acceptance as keyboard  # noqa: E402

qml = (ROOT / "qml/Hics/Files/HicsFileManager.qml").read_text()
palette = (ROOT / "qml/Hics/Files/CommandPalette.qml").read_text()
actions, _, _ = keyboard.parse_registry(qml)
if not actions:
    raise SystemExit("no registered actions")
codes = [item["code"] for item in actions]
if len(codes) != len(set(codes)):
    raise SystemExit("duplicate registered action code")
if "registryModel.actions" not in palette or "const actions = registryModel.actions" not in palette:
    raise SystemExit("command palette does not read the live registry")
mapping = json.loads((ROOT / "qa/interaction/actions.json").read_text())
required = {code for codes_ in mapping.values() for code in codes_}
missing = sorted(required - set(codes))
if missing:
    raise SystemExit("registered interaction actions missing: " + ", ".join(missing))
print(f"PASS REQ-KBD-093 palette covers {len(codes)} registry actions and {len(mapping)} interaction rows")
