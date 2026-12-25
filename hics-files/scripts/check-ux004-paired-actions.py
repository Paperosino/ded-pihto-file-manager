#!/usr/bin/env python3
"""Verify every interaction action has mouse and keyboard routes through one dispatcher."""
import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "qa/keyboard"))
import acceptance as keyboard  # noqa: E402

window = (ROOT / "qml/Hics/Files/HicsFileManager.qml").read_text()
palette = (ROOT / "qml/Hics/Files/CommandPalette.qml").read_text()
actions, _, _ = keyboard.parse_registry(window)
codes = {item["code"] for item in actions}
if len(codes) != len(actions) or not codes:
    raise SystemExit("action registry is empty or has duplicate codes")
mapping = json.loads((ROOT / "qa/interaction/actions.json").read_text())
required = {code for values in mapping.values() for code in values}
if not required <= codes:
    raise SystemExit(f"missing interaction actions: {sorted(required - codes)}")
if "const actions = registryModel.actions" not in palette:
    raise SystemExit("palette does not enumerate the single action registry")
if "running(code, helpMode ? \"\" : query.text)" not in palette or "registry.dispatch(code)" not in window:
    raise SystemExit("palette does not use the shared dispatcher")
if 'objectName: "commandPaletteAction"' not in window or 'selectionMenu.launch("commands")' not in window:
    raise SystemExit("no pointer route to open the command palette")
if 'commandPalette.showFor(window.activeFileView, panel === "help")' not in window:
    raise SystemExit("menu launch does not open the palette")
if 'onActivated: registry.dispatch("palette")' not in window:
    raise SystemExit("no keyboard route to open the command palette")
print(f"PASS REQ-UX-004 actions={len(actions)} interaction_rows={len(mapping)} mouse_and_keyboard_single_dispatch")
