#!/usr/bin/env python3
"""Verify QML icon names against ligatures in the shipped Material Symbols font.

Development check requires fontTools; the application does not depend on Python.
"""
from pathlib import Path
import re
from fontTools.ttLib import TTFont

root = Path(__file__).resolve().parents[1]
font = TTFont(root / "data/fonts/MaterialSymbolsRounded.ttf")
cmap = font.getBestCmap()
ligatures = set()
for lookup in font["GSUB"].table.LookupList.Lookup:
    for table in lookup.SubTable:
        table = getattr(table, "ExtSubTable", table)
        for first, entries in getattr(table, "ligatures", {}).items():
            for entry in entries:
                ligatures.add(tuple([first, *entry.Component]))
# Static names currently used by the UI, including the two conditional row symbols.
names = {"folder", "draft"}
for path in (root / "qml").rglob("*.qml"):
    for expression in re.findall(r"symbol:\s*([^;\n}]+)", path.read_text()):
        names.update(re.findall(r'"([a-z_]+)"', expression))
# REQ-META-027: the MIME-to-icon table lives in Rust, so its names are collected from the
# source rather than from QML. A name the font lacks would render as a blank box.
mime_icon = (root / "crates/hics-fm-core/src/mime_icon.rs").read_text()
# `put(mime, "symbol")` and `put(variable, "symbol")` both appear: the families are
# written as loops, so the first argument is not always a literal.
names.update(re.findall(r'put\([^,]+,\s*"([a-z_0-9]+)"\)', mime_icon))
for name in sorted(names):
    sequence = tuple(cmap.get(ord(character), "") for character in name)
    if sequence not in ligatures:
        raise SystemExit(f"Missing Material Symbols ligature: {name}")
    print(f"PASS glyph: {name}")
