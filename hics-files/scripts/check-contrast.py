#!/usr/bin/env python3
"""QA-03 contrast check: the colour pairs the design requirements name.

VIS-025 asks for at least 3:1 between significant outlines, focus rings and
checkboxes and their neighbours. VIS-026 asks for 4.5:1 for normal text and 3:1
for large text. Both are decidable from the palette values alone, which makes
this the one acceptance procedure that can run without a display — and the only
one worth marking done before a GUI session exists.

The colours are read from `qml/Hics/Files/Theme.qml`, so the check follows the
product rather than a copy of it. Each pair is named with the role it serves,
because "surface and onSurface pass" tells a reader what is actually guaranteed.

Exit code 0 when every pair meets its threshold, 1 otherwise. Ratios are printed
either way: a passing number close to the threshold is what a later theme edit
will break first.
"""
from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
THEME = ROOT / "qml" / "Hics" / "Files" / "Theme.qml"

# (foreground role, background role, minimum ratio, what the pair is for)
PAIRS = [
    ("onSurface", "surface", 4.5, "body text on the file canvas"),
    ("onSurfaceVariant", "surface", 4.5, "secondary text on the file canvas"),
    ("onPrimary", "primary", 4.5, "text on a primary button"),
    ("onPrimaryContainer", "primaryContainer", 4.5, "text on a selection chip"),
    ("onSecondaryContainer", "secondaryContainer", 4.5, "text on a secondary chip"),
    ("onErrorContainer", "errorContainer", 4.5, "text in an error banner"),
    ("onSurfaceVariant", "surfaceContainerHighest", 4.5, "column header text"),
    ("primary", "surface", 3.0, "focus ring against the canvas"),
    ("outline", "surface", 3.0, "significant outline against the canvas"),
    ("error", "surface", 3.0, "error icon against the canvas"),
    ("onSurface", "primaryContainer", 4.5, "selected row text"),
    ("onTertiaryContainer", "tertiaryContainer", 4.5, "selected HICS menu label/check"),
    ("onTertiaryContainer", "tertiaryContainer", 3.0, "inset focus ring inside selected menu row"),
    ("primary", "surfaceContainerHigh", 3.0, "inset focus ring inside unselected menu row"),
    ("primary", "errorContainer", 3.0, "focus ring of a view warning action"),
    ("primary", "primaryContainer", 3.0, "focus ring of the checked warning details action"),
    ("inverseOnSurface", "inverseSurface", 4.5, "plain toolbar tooltip text"),
]

ROLE = re.compile(r'readonly property color m(\w+): role\("[^"]*",\s*"(#[0-9a-fA-F]{6})"\)')


def channel(value: float) -> float:
    """Linearise one sRGB channel, as WCAG 2.x defines it."""
    return value / 12.92 if value <= 0.03928 else ((value + 0.055) / 1.055) ** 2.4


def luminance(hex_colour: str) -> float:
    r, g, b = (int(hex_colour[i : i + 2], 16) / 255 for i in (1, 3, 5))
    return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)


def ratio(one: str, two: str) -> float:
    a, b = sorted((luminance(one), luminance(two)), reverse=True)
    return (a + 0.05) / (b + 0.05)


def read_theme() -> dict[str, str]:
    text = THEME.read_text(encoding="utf-8")
    # `readonly property color mOnSurface` backs the alias `onSurface`; the alias is the
    # name the rest of the UI uses, so that is the key the pairs refer to.
    colours = {
        name[0].lower() + name[1:]: value for name, value in ROLE.findall(text)
    }
    if not colours:
        raise SystemExit(f"no colour roles found in {THEME}")
    return colours


def main() -> int:
    colours = read_theme()
    failed = False
    print(f"QA-03 contrast, {len(PAIRS)} pairs from {THEME.relative_to(ROOT)}")
    for foreground, background, threshold, purpose in PAIRS:
        if foreground not in colours or background not in colours:
            print(f"  MISSING {foreground} or {background}: {purpose}")
            failed = True
            continue
        measured = ratio(colours[foreground], colours[background])
        verdict = "PASS" if measured >= threshold else "FAIL"
        if measured < threshold:
            failed = True
        print(
            f"  {verdict} {measured:5.2f}:1 (min {threshold:.1f}) "
            f"{foreground} on {background} — {purpose}"
        )
    # The requirements are about both directions of a pair being chosen together
    # (VIS-022), so a pair with no defined partner is a defect in the palette.
    unpaired = [
        role
        for role in ("primary", "secondary", "tertiary", "error", "surface")
        if f"on{role[0].upper()}{role[1:]}" not in colours
    ]
    if unpaired:
        print(f"  FAIL roles without an `on` partner: {', '.join(unpaired)}")
        failed = True
    print("FAIL" if failed else "PASS", "QA-03 contrast")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
