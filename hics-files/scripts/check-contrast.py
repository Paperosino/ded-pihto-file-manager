#!/usr/bin/env python3
"""Contrast gate for every Theme role in dark and light schemes.

Reads the dark role fallbacks from qml/Hics/Files/Theme.qml and the complete
light scheme fixture from scripts/test-dialog-visual.py.  Every text pair must
reach 4.5:1 and every significant UI pair 3:1; all Theme colour roles must be
present in both schemes and the required danger/accent/textDim aliases must map
to the checked semantic roles.
"""
from __future__ import annotations

import json
import re
import sys
import subprocess
import tempfile
import shlex
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
THEME = ROOT / "qml" / "Hics" / "Files" / "Theme.qml"
VISUAL = ROOT / "scripts" / "test-dialog-visual.py"

TEXT_PAIRS = [
    ("onSurface","surface",4.5),("onSurface","background",4.5),("onSurface","surfaceDim",4.5),
    ("onSurface","surfaceBright",4.5),("onSurface","surfaceContainerLowest",4.5),
    ("onSurface","surfaceContainerLow",4.5),("onSurface","surfaceContainer",4.5),
    ("onSurface","surfaceContainerHigh",4.5),("onSurface","surfaceContainerHighest",4.5),
    ("onBackground","background",4.5),("onSurfaceVariant","surface",4.5),
    ("onSurfaceVariant","background",4.5),("onSurfaceVariant","surfaceContainerLow",4.5),
    ("onSurfaceVariant","surfaceContainer",4.5),("onSurfaceVariant","surfaceContainerHigh",4.5),
    ("onSurfaceVariant","surfaceContainerHighest",4.5),("onSurfaceVariant","surfaceVariant",4.5),
    ("onPrimary","primary",4.5),("onSecondary","secondary",4.5),("onTertiary","tertiary",4.5),
    ("onError","error",4.5),("onSuccess","success",4.5),
    ("onPrimaryContainer","primaryContainer",4.5),("onSecondaryContainer","secondaryContainer",4.5),
    ("onTertiaryContainer","tertiaryContainer",4.5),("onErrorContainer","errorContainer",4.5),
    ("onSuccessContainer","successContainer",4.5),
    ("onPrimaryFixed","primaryFixed",4.5),("onPrimaryFixed","primaryFixedDim",4.5),
    ("onPrimaryFixedVariant","primaryFixed",4.5),("onPrimaryFixedVariant","primaryFixedDim",4.5),
    ("onSecondaryFixed","secondaryFixed",4.5),("onSecondaryFixed","secondaryFixedDim",4.5),
    ("onSecondaryFixedVariant","secondaryFixed",4.5),("onSecondaryFixedVariant","secondaryFixedDim",4.5),
    ("onTertiaryFixed","tertiaryFixed",4.5),("onTertiaryFixed","tertiaryFixedDim",4.5),
    ("onTertiaryFixedVariant","tertiaryFixed",4.5),("onTertiaryFixedVariant","tertiaryFixedDim",4.5),
    ("inverseOnSurface","inverseSurface",4.5),("inversePrimary","inverseSurface",4.5),
    ("onSurface","primaryContainer",4.5),("onSurface","secondaryContainer",4.5),
]
UI_PAIRS = [
    ("primary","surface",3.0),("primary","surfaceContainer",3.0),("primary","surfaceContainerHigh",3.0),
    ("primary","surfaceContainerHighest",3.0),("primary","primaryContainer",3.0),
    ("primary","errorContainer",3.0),("secondary","surface",3.0),("tertiary","surface",3.0),
    ("error","surface",3.0),("success","surface",3.0),("outline","surface",3.0),
    ("outline","surfaceContainer",3.0),("outline","surfaceContainerHigh",3.0),
    ("outlineVariant","surface",3.0),("outlineVariant","surfaceContainer",3.0),
    ("outlineVariant","surfaceContainerHigh",3.0),("outlineVariant","surfaceContainerHighest",3.0),
]
TERMINAL_PAIRS = [(f"term{i}", "term0", 3.0) for i in range(1, 16)]
PAIRS = TEXT_PAIRS + UI_PAIRS + TERMINAL_PAIRS
ALIASES = {"danger": "error", "accent": "primary", "textDim": "onSurfaceVariant", "text": "onSurface", "bg": "background"}
UNPAIRED = {"primary_paletteKeyColor","secondary_paletteKeyColor","tertiary_paletteKeyColor",
            "neutral_paletteKeyColor","neutral_variant_paletteKeyColor","shadow","scrim",
            "surfaceTint",*ALIASES}
ROLE = re.compile(r'readonly property color m(\w+): role\("[^"]*",\s*"(#[0-9a-fA-F]{6})"\)')
ALIAS = re.compile(r'readonly property color (\w+):\s*(m\w+)')
LIGHT_BLOCK = re.compile(r'"([A-Za-z0-9_]+)":\s*"(#[0-9a-fA-F]{6})"')
def channel(v): return v/12.92 if v <= 0.03928 else ((v+0.055)/1.055)**2.4
def luminance(c):
    r,g,b=(int(c[i:i+2],16)/255 for i in (1,3,5)); return .2126*channel(r)+.7152*channel(g)+.0722*channel(b)
def ratio(a,b):
    x,y=sorted((luminance(a),luminance(b)),reverse=True); return (x+.05)/(y+.05)
def parse_dark():
    text=THEME.read_text(encoding="utf-8")
    colours={n[0].lower()+n[1:]:v for n,v in ROLE.findall(text)}
    aliases={name:target[1].lower()+target[2:] for name,target in ALIAS.findall(text)}
    return colours,aliases
def parse_light(dark):
    text=VISUAL.read_text(encoding="utf-8")
    start=text.find("palette = {} if args.theme")
    block=text[start:text.find("args.output.mkdir",start)]
    light={n:v for n,v in LIGHT_BLOCK.findall(block) if n in dark}
    return {k:light[k] for k in dark if k in light}
def check_theme(label, colours, failures):
    missing=sorted(set(parse_dark()[0])-set(colours))
    if missing: failures.append(f"{label}: missing {len(missing)} roles: {', '.join(missing[:8])}")
    for fg,bg,threshold in PAIRS:
        if fg not in colours or bg not in colours:
            failures.append(f"{label}: missing pair {fg}/{bg}"); continue
        measured=ratio(colours[fg],colours[bg])
        if measured < threshold:
            failures.append(f"{label}: {fg} on {bg} = {measured:.2f}:1 < {threshold:.1f}")
    print(f"QA-03 {label}: {len(colours)} roles, {len(PAIRS)} pairs")
def main():
    dark,aliases=parse_dark()
    failures=[]
    if not dark: failures.append("no Theme colour roles")
    for name,target in ALIASES.items():
        if aliases.get(name)!=target: failures.append(f"alias {name} -> {aliases.get(name)} (expected {target})")
    light=parse_light(dark)
    check_theme("dark",dark,failures)
    check_theme("light",light,failures)
    # Exercise production C++ separately from the Python luminance oracle.
    with tempfile.TemporaryDirectory() as work:
        binary = Path(work) / "display-palette"
        flags = subprocess.check_output(["pkg-config", "--cflags", "--libs", "Qt6Gui"], text=True)
        subprocess.run(["c++", "-std=c++23", "-fPIC", "-Icrates/hics-fm-qt/cpp",
                        "tests/display_palette.cpp", *shlex.split(flags), "-o", binary], cwd=ROOT, check=True)
        actual = json.loads(subprocess.check_output([binary]))
        for label, roles in actual.items():
            check_theme("runtime-" + label, roles, failures)
    subprocess.run(["bash", "scripts/test-palette.sh"], cwd=ROOT, check=True)
    for line in failures: print("FAIL",line)
    print("FAIL" if failures else "PASS", "QA-03 contrast (all Theme roles, dark+light)")
    return 1 if failures else 0
if __name__=="__main__":
    sys.exit(main())
