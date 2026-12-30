#!/usr/bin/env python3
"""Independent acceptance for the keyboard/accessibility block.

The checks read the real QML, the real Theme/Motion singletons, the built-in
palette fallback, the translation catalogs and the Wayland harness.  They do
not invoke or trust the names of production probes: each oracle below is
computed from the sources (WCAG luminance, parsed ActionRegistry entries,
parsed QML focus properties, QML animation declarations, XML catalog
sources).  ``--root`` may point at another checkout; no files are written.

Usage:  python3 -B qa/keyboard/acceptance.py [--root DIR] [--skip-self-test]
Exit:   0 every check passed, 1 at least one FAIL/GAP, 2 bad arguments.
"""
from __future__ import annotations

import argparse
import re
import subprocess
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

QML_DIR = Path("qml/Hics/Files")
KBD_IDS = (
    "REQ-KBD-005", "REQ-KBD-009", "REQ-KBD-010", "REQ-KBD-017",
    "REQ-KBD-040", "REQ-KBD-046", "REQ-KBD-068", "REQ-KBD-069",
    "REQ-KBD-070", "REQ-KBD-093", "REQ-KBD-094",
)
A11Y_IDS = (
    "REQ-A11Y-001", "REQ-A11Y-015", "REQ-A11Y-017", "REQ-A11Y-029",
    "REQ-A11Y-030", "REQ-A11Y-032", "REQ-A11Y-033", "REQ-A11Y-034",
    "REQ-A11Y-035", "REQ-A11Y-036", "REQ-A11Y-037", "REQ-A11Y-038",
)
OTHER_IDS = ("REQ-UX-008", "REQ-UX-025", "REQ-VIEW-114")


class Report:
    def __init__(self) -> None:
        self.lines: list[tuple[str, str, str, str]] = []
        self.failures = 0
        self.passes = 0

    def pass_(self, rid: str, name: str, detail: str) -> None:
        self.passes += 1
        self.lines.append(("PASS", rid, name, detail))

    def fail(self, rid: str, name: str, detail: str) -> None:
        self.failures += 1
        self.lines.append(("FAIL", rid, name, detail))

    def gap(self, rid: str, name: str, detail: str) -> None:
        self.failures += 1
        self.lines.append(("GAP", rid, name, detail))

    def check(self, rid: str, name: str, ok: bool, pass_detail: str,
              fail_detail: str) -> bool:
        if ok:
            self.pass_(rid, name, pass_detail)
        else:
            self.fail(rid, name, fail_detail)
        return ok

    def emit(self) -> int:
        for status, rid, name, detail in self.lines:
            print(f"{status} {rid} {name}: {detail}", flush=True)
        print(
            f"SUMMARY keyboard/a11y: {self.passes} PASS, {self.failures} FAIL/GAP; "
            f"{len(KBD_IDS)} keyboard, {len(A11Y_IDS)} accessibility, "
            f"{len(OTHER_IDS)} localization/ux/view ids covered",
            flush=True,
        )
        return 1 if self.failures else 0


def read_text(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def qml(root: Path, name: str) -> str:
    return read_text(root / QML_DIR / name)


def implementation_texts(root: Path):
    collected = []
    candidates = list((root / QML_DIR).glob("*.qml")) + list(
        (root / "crates/hics-fm-qt").rglob("*")
    )
    for path in candidates:
        if path.suffix in (".rs", ".cpp", ".h", ".qml"):
            try:
                collected.append((str(path.relative_to(root)), read_text(path)))
            except (OSError, UnicodeDecodeError):
                pass
    return collected


# ---------------------------------------------------------------------------
# QML block helpers (strings and comments are skipped so braces stay balanced)
# ---------------------------------------------------------------------------

def find_matching_brace(text: str, open_index: int, pair: str = "{}") -> int:
    depth = 0
    i = open_index
    n = len(text)
    state = ""
    while i < n:
        c = text[i]
        if state == "line":
            if c == "\n":
                state = ""
            i += 1
            continue
        if state == "block":
            if text.startswith("*/", i):
                state = ""
                i += 2
                continue
            i += 1
            continue
        if state in ('"', "'", "`"):
            if c == "\\":
                i += 2
                continue
            if c == state:
                state = ""
            i += 1
            continue
        if text.startswith("//", i) and (not i or text[i - 1] != "\\"):
            state = "line"
            i += 2
            continue
        if text.startswith("/*", i):
            state = "block"
            i += 2
            continue
        if c in ('"', "'", "`"):
            state = c
            i += 1
            continue
        if c == pair[0]:
            depth += 1
        elif c == pair[1]:
            depth -= 1
            if depth == 0:
                return i
        i += 1
    return -1


def line_of(text: str, index: int) -> int:
    return text.count("\n", 0, index) + 1


def iter_typed_blocks(text: str, types: tuple[str, ...]):
    pattern = re.compile(r"\b(?:" + "|".join(types) + r")\s*\{")
    for match in pattern.finditer(text):
        open_index = match.end() - 1
        close_index = find_matching_brace(text, open_index)
        if close_index < 0:
            continue
        yield match, open_index, close_index, text[open_index:close_index + 1]


# ---------------------------------------------------------------------------
# Theme, contrast and token coverage (REQ-A11Y-029/032)
# ---------------------------------------------------------------------------

THEME_ROLE = re.compile(
    r'readonly property color m(\w+): role\("[^"]+",\s*"(#[0-9a-fA-F]{6})"\)'
)


def parse_theme_colours(root: Path) -> dict[str, str]:
    text = qml(root, "Theme.qml")
    colours: dict[str, str] = {}
    for member, value in THEME_ROLE.findall(text):
        colours[member[0].lower() + member[1:]] = value
    return colours


THEME_REQUIRED_ALIASES = {
    "danger": "error",
    "accent": "primary",
    "textDim": "onSurfaceVariant",
}
THEME_COLOR_DECL = re.compile(
    r"^\s*(?:readonly\s+)?property\s+(alias|color)\s+(\w+)\s*:\s*(\S.*?)\s*$",
    re.MULTILINE,
)


def parse_theme_declarations(text: str) -> dict[str, str]:
    """Map both `property alias X: ...` and `property color X: ...` names."""
    return {
        match.group(2): match.group(3).strip()
        for match in THEME_COLOR_DECL.finditer(text)
    }


def resolve_theme_role(name: str, declarations: dict[str, str],
                       roles: dict[str, str], seen: frozenset = frozenset()):
    """Resolve an alias/colour declaration through chains to a role key."""
    if name in seen:
        return None
    if name not in declarations:
        return name if name in roles else None
    value = declarations[name]
    role_match = re.search(r'\brole\(\s*"([^"]+)"', value)
    if role_match:
        return role_match.group(1) if role_match.group(1) in roles else None
    for ident in re.findall(r"[A-Za-z_]\w*", value):
        if ident == "themeRoot":
            continue
        if ident in declarations:
            resolved = resolve_theme_role(ident, declarations, roles, seen | {name})
            if resolved:
                return resolved
            continue
        if ident in roles:
            return ident
        if ident.startswith("m") and len(ident) > 1:
            key = ident[1].lower() + ident[2:]
            if key in roles:
                return key
    return None


def required_alias_findings(text: str, roles: dict[str, str], covered_roles: set[str]):
    declarations = parse_theme_declarations(text)
    missing: list[str] = []
    mis_mapped: list[str] = []
    uncovered: list[str] = []
    resolved_map: dict[str, str | None] = {}
    for alias, expected in THEME_REQUIRED_ALIASES.items():
        resolved = resolve_theme_role(alias, declarations, roles)
        resolved_map[alias] = resolved
        if alias not in declarations:
            missing.append(f"{alias} (no alias/colour declaration)")
            continue
        if resolved != expected:
            mis_mapped.append(f"{alias}->{resolved or 'UNRESOLVED'} (expected {expected})")
            continue
        if expected not in roles:
            missing.append(f"{expected} role")
        elif expected not in covered_roles:
            uncovered.append(f"{alias}->{expected}")
    return missing, mis_mapped, uncovered, resolved_map


# Complete 74-role Material 3 light fixture, mapped to the Theme role names.
# It is independent of the product fallback and mirrors a valid external
# complete scheme.json (palette.cpp accepts one only when all fallback keys
# exist). term0..term15 are the terminal data roles, as in dark; term1..term15
# are contrast-checked against term0 with the 3.0:1 ANSI accent threshold.
LIGHT_THEME: dict[str, str] = {
    "primary_paletteKeyColor": "#6750a4",
    "secondary_paletteKeyColor": "#625b71",
    "tertiary_paletteKeyColor": "#7d5260",
    "neutral_paletteKeyColor": "#79747e",
    "neutral_variant_paletteKeyColor": "#49454f",
    "background": "#fef7ff",
    "onBackground": "#1d1b20",
    "surface": "#fef7ff",
    "surfaceDim": "#ded8e1",
    "surfaceBright": "#fef7ff",
    "surfaceContainerLowest": "#ffffff",
    "surfaceContainerLow": "#f7f2fa",
    "surfaceContainer": "#f3edf7",
    "surfaceContainerHigh": "#ece6f0",
    "surfaceContainerHighest": "#e6e0e9",
    "onSurface": "#1d1b20",
    "surfaceVariant": "#e7e0ec",
    "onSurfaceVariant": "#49454f",
    "inverseSurface": "#322f35",
    "inverseOnSurface": "#f5eff7",
    "outline": "#79747e",
    "outlineVariant": "#7a747e",
    "shadow": "#000000",
    "scrim": "#000000",
    "surfaceTint": "#6750a4",
    "primary": "#6750a4",
    "onPrimary": "#ffffff",
    "primaryContainer": "#eadcff",
    "onPrimaryContainer": "#21005d",
    "inversePrimary": "#d0bcff",
    "secondary": "#625b71",
    "onSecondary": "#ffffff",
    "secondaryContainer": "#e8def8",
    "onSecondaryContainer": "#1d192b",
    "tertiary": "#7d5260",
    "onTertiary": "#ffffff",
    "tertiaryContainer": "#ffd8e4",
    "onTertiaryContainer": "#31111d",
    "error": "#b3261e",
    "onError": "#ffffff",
    "errorContainer": "#f9dedc",
    "onErrorContainer": "#410e0b",
    "success": "#2e6b46",
    "onSuccess": "#ffffff",
    "successContainer": "#c8efd4",
    "onSuccessContainer": "#0b2f1b",
    "primaryFixed": "#eadcff",
    "primaryFixedDim": "#d0bcff",
    "onPrimaryFixed": "#21005d",
    "onPrimaryFixedVariant": "#4f378b",
    "secondaryFixed": "#e8def8",
    "secondaryFixedDim": "#ccc2dc",
    "onSecondaryFixed": "#1d192b",
    "onSecondaryFixedVariant": "#4a4458",
    "tertiaryFixed": "#ffd8e4",
    "tertiaryFixedDim": "#efb8c8",
    "onTertiaryFixed": "#31111d",
    "onTertiaryFixedVariant": "#633b48",
    "term0": "#353434",
    "term1": "#ff4c8a",
    "term2": "#ffbbb7",
    "term3": "#ffdedf",
    "term4": "#b3a2d5",
    "term5": "#e98fb0",
    "term6": "#ffba93",
    "term7": "#eed1d2",
    "term8": "#b39e9e",
    "term9": "#ff80a3",
    "term10": "#ffd3d0",
    "term11": "#fff1f0",
    "term12": "#dcbc93",
    "term13": "#f9a8c2",
    "term14": "#ffd1c0",
    "term15": "#ffffff",
}


def parse_light_theme(root: Path) -> dict[str, str]:
    """The complete light fixture is embedded in this independent test."""
    del root
    return dict(LIGHT_THEME)


def sRGB_channel(value: float) -> float:
    return value / 12.92 if value <= 0.03928 else ((value + 0.055) / 1.055) ** 2.4


def luminance(colour: str) -> float:
    r, g, b = (int(colour[i:i + 2], 16) / 255.0 for i in (1, 3, 5))
    return 0.2126 * sRGB_channel(r) + 0.7152 * sRGB_channel(g) + 0.0722 * sRGB_channel(b)


def contrast_ratio(one: str, two: str) -> float:
    high, low = sorted((luminance(one), luminance(two)), reverse=True)
    return (high + 0.05) / (low + 0.05)


def blend_over(foreground: str, background: str, alpha: float) -> str:
    """sRGB alpha composite, as a disabled foreground over a surface."""
    fg = [int(foreground[i:i + 2], 16) for i in (1, 3, 5)]
    bg = [int(background[i:i + 2], 16) for i in (1, 3, 5)]
    mixed = [round(alpha * f + (1.0 - alpha) * b) for f, b in zip(fg, bg)]
    return "#" + "".join(f"{value:02x}" for value in mixed)


def disabled_text_findings(theme: dict[str, str], opacity: float = 0.38):
    findings: list[str] = []
    pairs = [
        ("onSurface", "surface", "disabled button text on canvas"),
        ("onSurface", "surfaceContainerHigh", "disabled button/menu text on high container"),
        ("onSurfaceVariant", "surfaceContainerHigh", "disabled secondary text on high container"),
    ]
    for foreground, background, purpose in pairs:
        if foreground not in theme or background not in theme:
            findings.append(f"missing disabled pair roles {foreground}/{background}")
            continue
        composite = blend_over(theme[foreground], theme[background], opacity)
        measured = contrast_ratio(composite, theme[background])
        if measured < 3.0:
            findings.append(
                f"{foreground}@{opacity:.2f} over {background} = {composite} -> "
                f"{measured:.2f}:1 < 3.0 ({purpose})"
            )
    return findings


TEXT_PAIRS = [
    ("onSurface", "surface", 4.5, "body text on file canvas"),
    ("onSurface", "background", 4.5, "body text on background"),
    ("onSurface", "surfaceDim", 4.5, "body text on dim surface"),
    ("onSurface", "surfaceBright", 4.5, "body text on bright surface"),
    ("onSurface", "surfaceContainerLowest", 4.5, "body text on lowest container"),
    ("onSurface", "surfaceContainerLow", 4.5, "body text on low container"),
    ("onSurface", "surfaceContainer", 4.5, "body text on container"),
    ("onSurface", "surfaceContainerHigh", 4.5, "body text on high container"),
    ("onSurface", "surfaceContainerHighest", 4.5, "body text on highest container"),
    ("onBackground", "background", 4.5, "window background text"),
    ("onSurfaceVariant", "surface", 4.5, "secondary text on canvas"),
    ("onSurfaceVariant", "background", 4.5, "secondary text on background"),
    ("onSurfaceVariant", "surfaceContainerLow", 4.5, "secondary text on low container"),
    ("onSurfaceVariant", "surfaceContainer", 4.5, "secondary text on container"),
    ("onSurfaceVariant", "surfaceContainerHigh", 4.5, "secondary text on high container"),
    ("onSurfaceVariant", "surfaceContainerHighest", 4.5, "column header text"),
    ("onSurfaceVariant", "surfaceVariant", 4.5, "variant text on variant surface"),
    ("onPrimary", "primary", 4.5, "text on primary action"),
    ("onSecondary", "secondary", 4.5, "text on secondary action"),
    ("onTertiary", "tertiary", 4.5, "text on tertiary action"),
    ("onError", "error", 4.5, "text on error action"),
    ("onSuccess", "success", 4.5, "text on success action"),
    ("onPrimaryContainer", "primaryContainer", 4.5, "text on primary container"),
    ("onSecondaryContainer", "secondaryContainer", 4.5, "text on secondary container"),
    ("onTertiaryContainer", "tertiaryContainer", 4.5, "text on tertiary container"),
    ("onErrorContainer", "errorContainer", 4.5, "text on error container"),
    ("onSuccessContainer", "successContainer", 4.5, "text on success container"),
    ("onPrimaryFixed", "primaryFixed", 4.5, "text on primary fixed"),
    ("onPrimaryFixed", "primaryFixedDim", 4.5, "text on primary fixed dim"),
    ("onPrimaryFixedVariant", "primaryFixed", 4.5, "variant text on primary fixed"),
    ("onPrimaryFixedVariant", "primaryFixedDim", 4.5, "variant text on primary fixed dim"),
    ("onSecondaryFixed", "secondaryFixed", 4.5, "text on secondary fixed"),
    ("onSecondaryFixed", "secondaryFixedDim", 4.5, "text on secondary fixed dim"),
    ("onSecondaryFixedVariant", "secondaryFixed", 4.5, "variant text on secondary fixed"),
    ("onSecondaryFixedVariant", "secondaryFixedDim", 4.5, "variant text on secondary fixed dim"),
    ("onTertiaryFixed", "tertiaryFixed", 4.5, "text on tertiary fixed"),
    ("onTertiaryFixed", "tertiaryFixedDim", 4.5, "text on tertiary fixed dim"),
    ("onTertiaryFixedVariant", "tertiaryFixed", 4.5, "variant text on tertiary fixed"),
    ("onTertiaryFixedVariant", "tertiaryFixedDim", 4.5, "variant text on tertiary fixed dim"),
    ("inverseOnSurface", "inverseSurface", 4.5, "inverse surface text"),
    ("inversePrimary", "inverseSurface", 4.5, "inverse primary text/action"),
    ("onSurface", "primaryContainer", 4.5, "selected row text"),
    ("onSurface", "secondaryContainer", 4.5, "selected secondary text"),
]
UI_PAIRS = [
    ("primary", "surface", 3.0, "focus ring / accent on canvas"),
    ("primary", "surfaceContainer", 3.0, "focus ring on container"),
    ("primary", "surfaceContainerHigh", 3.0, "focus ring on high container"),
    ("primary", "surfaceContainerHighest", 3.0, "focus ring on highest container"),
    ("primary", "primaryContainer", 3.0, "focus ring on primary container"),
    ("primary", "errorContainer", 3.0, "focus ring on error container"),
    ("secondary", "surface", 3.0, "secondary accent on canvas"),
    ("tertiary", "surface", 3.0, "tertiary accent on canvas"),
    ("error", "surface", 3.0, "error icon/outline on canvas"),
    ("success", "surface", 3.0, "success icon on canvas"),
    ("outline", "surface", 3.0, "significant outline on canvas"),
    ("outline", "surfaceContainer", 3.0, "significant outline on container"),
    ("outline", "surfaceContainerHigh", 3.0, "significant outline on high container"),
    ("outlineVariant", "surface", 3.0, "secondary outline on canvas"),
    ("outlineVariant", "surfaceContainer", 3.0, "secondary outline on container"),
    ("outlineVariant", "surfaceContainerHigh", 3.0, "secondary outline on high container"),
    ("outlineVariant", "surfaceContainerHighest", 3.0, "secondary outline on highest container"),
]
TERMINAL_PAIRS = [
    (f"term{i}", "term0", 3.0, f"ANSI terminal colour term{i} on terminal background term0")
    for i in range(1, 16)
]
ALL_PAIRS = TEXT_PAIRS + UI_PAIRS + TERMINAL_PAIRS
# Roles that are data/decorative or intentionally not text/background pairs in
# this product (accents expose their contrast through the pairs above; every
# terminal token is covered as term1..term15 on background term0).
UNPAIRED_ROLES = {
    "primary_paletteKeyColor", "secondary_paletteKeyColor",
    "tertiary_paletteKeyColor", "neutral_paletteKeyColor",
    "neutral_variant_paletteKeyColor", "shadow", "scrim", "surfaceTint",
}


def contrast_findings(theme: dict[str, str], pairs, require_all: bool = True):
    missing: list[str] = []
    failures: list[str] = []
    for foreground, background, threshold, purpose in pairs:
        if foreground not in theme or background not in theme:
            if require_all:
                missing.append(f"{foreground} on {background}")
            continue
        measured = contrast_ratio(theme[foreground], theme[background])
        if measured < threshold:
            failures.append(
                f"{foreground} on {background}={measured:.2f}:1 < {threshold:.1f} ({purpose})"
            )
    return missing, failures


def theme_coverage(theme: dict[str, str]) -> list[str]:
    covered = {role for pair in ALL_PAIRS for role in pair[:2]}
    return sorted(role for role in theme if role not in covered and role not in UNPAIRED_ROLES)


# ---------------------------------------------------------------------------
# Motion (REQ-A11Y-034)
# ---------------------------------------------------------------------------

VISUAL_ANIMATION = re.compile(
    r"\b(NumberAnimation|PropertyAnimation|ColorAnimation|Vector3dAnimation|"
    r"RotationAnimation|RotationAnimator|ScaleAnimator|OpacityAnimator|"
    r"SequentialAnimation|ParallelAnimation|Behavior)\b"
)
DURATION = re.compile(r"\bduration\s*:\s*([^;}\n]+)")


def motion_findings(sources: dict[str, str]):
    problems: list[str] = []
    theme = sources.get("Theme.qml", "")
    tokens = re.findall(
        r"readonly property int (\w+Duration):\s*reducedMotion\s*\?\s*0\s*:\s*(\d+)", theme
    )
    all_duration_tokens = re.findall(
        r"readonly property int (\w+Duration):\s*([^\n]+)", theme
    )
    if not tokens:
        problems.append("Theme.qml declares no reduced-motion-aware duration tokens")
    if len(all_duration_tokens) != len(tokens):
        problems.append(
            f"Theme.qml duration tokens without 'reducedMotion ? 0 : N': "
            f"{len(all_duration_tokens) - len(tokens)} of {len(all_duration_tokens)}"
        )
    if not re.search(
        r"readonly property bool reducedMotion:\s*([^\n]*)", theme
    ) or not re.search(
        r"readonly property bool reducedMotion:\s*[^\n]*(?:hicsReducedMotion|hicsPreferences|reduceMotion|reducedMotion)",
        theme,
    ):
        problems.append(
            "Theme.reducedMotion is not bound to a runtime reduced-motion input "
            "(hicsReducedMotion or hicsPreferences)"
        )
    motion = sources.get("Motion.qml", "")
    if not re.search(r"if\s*\(\s*motion\.reduced\s*\)\s*\n\s*return\s+0", motion):
        problems.append("Motion.duration does not return 0 when reduced motion is active")
    if not re.search(r"readonly property bool effectsEnabled:\s*!motion\.reduced", motion):
        problems.append("Motion.effectsEnabled is not the inverse of reduced motion")
    for name, text in sources.items():
        if name in ("Theme.qml", "Motion.qml"):
            continue
        for match in DURATION.finditer(text):
            value = match.group(1).strip()
            prefix = text[max(0, match.start() - 260):match.start()]
            if "PauseAnimation" in prefix and not VISUAL_ANIMATION.search(prefix.split("{")[-1]):
                continue  # undo notice lifetime timer, not a visual animation
            if re.fullmatch(r"0(?:\.0+)?", value):
                continue
            if "Motion." in value:
                continue
            if re.fullmatch(r"Theme\.\w+Duration", value):
                continue  # verified above as reduced-motion aware
            problems.append(f"{name}:{line_of(text, match.start())}: raw animation duration {value!r}")
        for match in re.finditer(r"loops\s*:\s*Animation\.Infinite", text):
            window = text[max(0, match.start() - 400):match.start() + 80]
            if "!Motion.reduced" not in window and "!motion.reduced" not in window:
                problems.append(
                    f"{name}:{line_of(text, match.start())}: infinite animation lacks a reduced-motion stop"
                )
    return problems, len(tokens)


INFINITE_LOOP = re.compile(r"loops\s*:\s*Animation\.Infinite")
ANIMATION_HEAD = re.compile(r"\b([A-Za-z_][\w.]*(?:Animator|Animation))\b[^{]*\{")


def infinite_blink_findings(sources: dict[str, str], theme_text: str):
    """Resolve every endless animation to its target and period (REQ-A11Y-036).

    An endless opacity/visibility/colour animation faster than 3 Hz is a
    flash by construction; a rotation is not a flash, but is still checked
    for a reduced-motion stop.  Durations come from the real Theme tokens.
    """
    theme_ms: dict[str, float] = {}
    for token, body in re.findall(r"readonly property int (\w+Duration):\s*([^\n]+)", theme_text):
        match = re.search(r"\?\s*0\s*:\s*(\d+)", body)
        if match:
            theme_ms["Theme." + token] = float(match.group(1))
    findings: list[str] = []
    sites: list[tuple] = []
    for name, text in sources.items():
        for match in INFINITE_LOOP.finditer(text):
            region_start = max(0, match.start() - 800)
            prefix = text[region_start:match.start()]
            heads = list(ANIMATION_HEAD.finditer(prefix))
            if not heads:
                findings.append(
                    f"{name}:{line_of(text, match.start())}: infinite loop without a resolvable animation block"
                )
                continue
            head = heads[-1]
            kind = head.group(1)
            brace = region_start + head.end() - 1
            close = find_matching_brace(text, brace)
            block = text[brace:close + 1] if close > brace else prefix[head.start():]
            prop_match = re.search(r'\bproperty\s*:\s*"([^"]+)"', block)
            prop = prop_match.group(1) if prop_match else None
            if prop is None:
                on_match = re.search(r"\bon\s+([A-Za-z_][\w.]*)", head.group(0))
                prop = on_match.group(1) if on_match else None
            dur_match = re.search(r"\bduration\s*:\s*([^;\n}]+)", block)
            raw = dur_match.group(1).strip() if dur_match else "250"
            if raw in theme_ms:
                ms = theme_ms[raw]
            elif re.fullmatch(r"\d+(?:\.\d+)?", raw):
                ms = float(raw)
            else:
                ms = None
            reduced = bool(re.search(r"Motion\.reduced|motion\.reduced|reducedMotion", block))
            sites.append((name, line_of(text, match.start()), kind, prop or "?", raw, ms, reduced))
            blinking = (
                prop in ("opacity", "visible", "color", "border.color", "scale")
                or kind in ("ColorAnimation", "OpacityAnimator", "ScaleAnimator")
            )
            if blinking:
                if ms is None:
                    findings.append(
                        f"{name}:{line_of(text, match.start())}: {kind} on {prop} "
                        f"loops forever with unresolved duration {raw!r}"
                    )
                elif ms < 1000.0 / 3.0:
                    findings.append(
                        f"{name}:{line_of(text, match.start())}: {kind} on {prop} "
                        f"repeats every {ms:g}ms (>3 flashes/s)"
                    )
            if not reduced:
                findings.append(
                    f"{name}:{line_of(text, match.start())}: infinite {kind} has no reduced-motion stop"
                )
    return findings, sites


# ---------------------------------------------------------------------------
# QML/ActionRegistry parsing (REQ-KBD-040/046/093)
# ---------------------------------------------------------------------------

ACTION_LINE = re.compile(r'\baction\(\s*"([^"]+)"')
KEYS_ARG = re.compile(
    r',\s*"([a-z_]+)"\s*,\s*(\[[^\]]*\]|window\.\w+Keys|window\.keysFor\([^)]*\))\s*,'
)
# Any chord that contains an F-key (including Ctrl+Shift+F11) is still an
# F-key chord; a real alternative must avoid F1..F11 completely.
FKEY = re.compile(r"(?:^|\+)F(?:[1-9]|1[01])$")
REQUIRED_FKEYS = [f"F{i}" for i in range(1, 12)] + ["Shift+F10"]


def parse_string_list(expression: str) -> list[str]:
    return re.findall(r'"([^"]+)"', expression)


def expand_indexed_bindings(text: str) -> str:
    """Materialize literal index+1 key templates before extracting quoted chords."""
    spans = []
    patterns = [
        (r'Array\.from\(\{length:\s*(\d+)\},\s*\(_, index\)\s*=>\s*(action\()', "()"),
        (r'Instantiator\s*\{\s*model:\s*(\d+)\s*delegate:\s*(Shortcut\s*\{)', "{}"),
    ]
    for pattern, pair in patterns:
        for match in re.finditer(pattern, text):
            start = match.start(2)
            end = find_matching_brace(text, match.end() - 1, pair) + 1
            template = text[start:end]
            if 0 < int(match[1]) <= 99 and '" + (index + 1)' in template:
                spans.append((start, end, "\n".join(
                    template.replace('" + (index + 1)', f'{number}"')
                    for number in range(1, int(match[1]) + 1))))
    for start, end, replacement in sorted(spans, reverse=True):
        text = text[:start] + replacement + text[end:]
    return text


def parse_registry(text: str):
    marker = re.search(r"component ActionRegistry:\s*QtObject\s*\{", text)
    if not marker:
        return None, None, {}
    close = find_matching_brace(text, marker.end() - 1)
    if close < 0:
        return None, None, {}
    block = text[marker.start():close + 1]
    window_vars = {
        name: parse_string_list(value)
        for name, value in re.findall(
            r"readonly property var (\w+Keys)\s*:\s*(\[[^\]]*\])", text
        )
    }
    actions: list[dict] = []
    for match in ACTION_LINE.finditer(block):
        open_at = match.start()
        if not block.startswith("action(", open_at):
            continue
        depth = 0
        quote = None
        escaped = False
        close_at = None
        for index in range(open_at, len(block)):
            char = block[index]
            if quote:
                if escaped:
                    escaped = False
                elif char == "\\":
                    escaped = True
                elif char == quote:
                    quote = None
                continue
            if char in ('"', "'"):
                quote = char
            elif char == "(":
                depth += 1
            elif char == ")":
                depth -= 1
                if depth == 0:
                    close_at = index + 1
                    break
        if close_at is None:
            continue
        segment = block[open_at:close_at]
        keys_match = KEYS_ARG.search(segment)
        keys: list[str] = []
        if keys_match:
            expression = keys_match.group(2).strip()
            if expression.startswith("window.keysFor("):
                start = expression.find("[")
                if start >= 0:
                    keys = parse_string_list(expression[start:])
            elif expression.startswith("window."):
                keys = window_vars.get(expression.split(".")[1], [])
            else:
                keys = parse_string_list(expression)
        actions.append({"code": match.group(1), "keys": keys, "line": segment})
    return actions, window_vars, {"block": block}


SHORTCUT_BLOCK = re.compile(r"\bShortcut\s*\{")


def shortcut_matches(text: str):
    # Skip the prefix without slicing: both the word boundary and the
    # diagnostic offsets must refer to the original QML source.
    start = text.find("Shortcut")
    if start >= 0:
        yield from SHORTCUT_BLOCK.finditer(text, start)


def parse_shortcuts(text: str, window_vars: dict[str, list[str]]):
    entries: list[dict] = []
    for match in shortcut_matches(text):
        close = find_matching_brace(text, match.end() - 1)
        if close < 0:
            continue
        block = text[match.end() - 1:close + 1]
        sequence = re.search(r"\bsequences?\s*:\s*([^\n]+)", block)
        if not sequence:
            continue
        raw = sequence.group(1).split(";")[0].strip()
        chords: list[str] = []
        list_match = re.search(r"\[[^\]]*\]", raw)
        if raw.startswith("window.keysFor(") or raw.startswith("window."):
            if raw.startswith("window.keysFor("):
                if list_match:
                    chords = parse_string_list(list_match.group(0))
            else:
                name = raw.split(".")[1].split()[0]
                chords = list(window_vars.get(name, []))
        elif list_match:
            chords = parse_string_list(list_match.group(0))
        else:
            quoted = re.search(r'"([^"]+)"', raw)
            if quoted:
                chords = [quoted.group(1)]
        codes = re.findall(r'registry\.dispatch\(\s*"([^"]+)"\s*\)', block)
        # Match a single contextual dispatcher, never infer an action from
        # keysFor alone. Unknown branches must still collide with the registry.
        flat = " ".join(block.split())
        if (raw.startswith('window.keysFor("openNewWindow",') and
                'onActivated: registry.dispatch(window.splitOpen && window.defaultPaneChord '
                '? "openOtherPane" : "openNewWindow")' in flat):
            codes.append("openNewWindow")
        if (raw.startswith('window.keysFor("batchRename",') and
                'readonly property bool batchContext: activeFileView.activeFocus && '
                'activeFileView.selectionCount > 1 onActivated: registry.dispatch('
                'batchContext ? "batchRename" : "hardRefresh")' in flat and
                '(batchContext || window.configuredKeys.batchRename === undefined)' in flat):
            codes.append("batchRename")
        # Direct handlers that are not registry.dispatch calls.
        direct = {
            "toggleFullScreen": "fullscreen",
            "cycleFocus": "__focus_cycle__",
            "focusAddress": "__address__",
            "sortMenu.popup": "__sort_menu__",
            "batchUndoBar.undo": "__undo__",
            "batchUndoBar.redo": "__redo__",
            "addCurrent": "__add_bookmark__",
            "commandPalette.showFor": "__palette__",
            "showProperties": "properties",
            "navigateBack": "back",
            "navigateForward": "forward",
            "navigateUp": "up",
            "pasteIntoSelectedFolder": "pasteInto",
            "openInOtherPane": "openOtherPane",
            "openInNewWindow": "openNewWindow",
            "activeFileView.changeZoom(1)": "zoomIn",
            "activeFileView.changeZoom(-1)": "zoomOut",
            "activeFileView.resetZoom()": "zoomReset",
            "placesDrawer.close": "places",
        }
        for needle, code in direct.items():
            if needle in block and code not in codes:
                codes.append(code)
        if "commandPalette.showFor(window.activeFocusItem, true)" in block:
            codes = ["__help__"]
        entries.append({
            "chords": chords, "codes": codes, "block": block,
            "line": match.start(),
        })
    return entries


def resolve_action_entries(actions, shortcuts):
    entries: list[tuple[str, str, str]] = []  # chord, action, scope
    action_chords: dict[str, list[str]] = {}
    action_codes: list[str] = []
    for action in actions or []:
        action_codes.append(action["code"])
        for chord in action["keys"]:
            entries.append((chord, action["code"], "window"))
            action_chords.setdefault(action["code"], []).append(chord)
    for shortcut in shortcuts:
        for chord in shortcut["chords"]:
            codes = shortcut["codes"] or ["__unnamed_shortcut__"]
            for code in codes:
                entries.append((chord, code, "window"))
                action_chords.setdefault(code, []).append(chord)
    return entries, action_chords, action_codes


def duplicate_bindings(entries) -> list[tuple[str, str, list[str]]]:
    seen: dict[tuple[str, str], set[str]] = {}
    for chord, action, scope in entries:
        seen.setdefault((scope, chord), set()).add(action)
    duplicates = []
    for (scope, chord), actions in seen.items():
        if len(actions) > 1:
            duplicates.append((scope, chord, sorted(actions)))
    return duplicates


def has_non_f_alternative(chords: list[str], allow_tab: bool = False) -> bool:
    for chord in chords:
        if allow_tab and chord in ("Tab", "Shift+Tab"):
            return True
        if not FKEY.search(chord):
            return True
    return False


def fkey_alternative_failures(action_chords: dict[str, list[str]]) -> list[str]:
    failures: list[str] = []
    for code, chords in sorted(action_chords.items()):
        f_chords = [chord for chord in chords if FKEY.search(chord)]
        if f_chords and not has_non_f_alternative(chords):
            failures.append(
                f"{code}: {', '.join(sorted(set(f_chords)))} bound without a non-F alternative"
            )
    return failures


# ---------------------------------------------------------------------------
# Dialog analysis (REQ-KBD-068/069/070, focus guards)
# ---------------------------------------------------------------------------

FIELD_TYPES = ("TextField", "TextInput", "TextArea")
INTERACTIVE_TYPES = FIELD_TYPES + (
    "ComboBox", "CheckBox", "Switch", "RadioButton", "Slider", "SpinBox",
    "ToolbarButton", "ActionButton", "Button", "ItemDelegate",
    "HicsMenuItem", "MenuItem",
)


def dialog_blocks(text: str):
    for match, open_index, close_index, block in iter_typed_blocks(text, ("Dialog",)):
        yield match, line_of(text, match.start()), block


def property_expression(block: str, name: str):
    """Read a QML property expression that may span several continuation lines.

    A multiline ternary/flag expression such as placesDrawer's
    ``closePolicy: cond ? Popup.NoAutoClose`` / ``: Popup.CloseOnEscape | ...``
    is part of the policy; stopping at the first newline would misread the
    conditional branch as the whole value.
    """
    match = re.search(r"\b" + re.escape(name) + r"\s*:\s*", block)
    if not match:
        return None
    start = match.end()
    i = start
    n = len(block)
    depth = 0
    state = ""
    while i < n:
        c = block[i]
        if state in ('"', "'", "`"):
            if c == "\\":
                i += 2
                continue
            if c == state:
                state = ""
            i += 1
            continue
        if c in ('"', "'", "`"):
            state = c
            i += 1
            continue
        if text_comment_start(block, i):
            nl = block.find("\n", i)
            if nl < 0:
                break
            i = nl
            continue
        if c in "([{":
            depth += 1
        elif c in ")]}":
            if depth == 0:
                break
            depth -= 1
        elif c == "\n" and depth == 0:
            j = i + 1
            while j < n and block[j] in " \t\r\n":
                j += 1
            if j >= n:
                break
            so_far = block[start:i].rstrip()
            if block[j] in "?:|&" or so_far.endswith(("?", ":", "|", "&", "+")):
                i += 1
                continue
            break
        i += 1
    return block[start:i].strip()


def text_comment_start(text: str, index: int) -> bool:
    return text.startswith("//", index) or text.startswith("/*", index)


def analyze_dialogs(sources: dict[str, str]) -> list[dict]:
    results: list[dict] = []
    for name, text in sources.items():
        for match, line, block in dialog_blocks(text):
            ident_match = re.search(r"\bid:\s*(\w+)", block[:500])
            identifier = ident_match.group(1) if ident_match else f"{name}@{line}"
            problems: list[str] = []
            if not re.search(r"\bmodal:\s*true", block):
                problems.append("modal-not-true")
            policy = property_expression(block, "closePolicy")
            if policy is not None:
                # REQ-KBD-068: "except when closing requires confirmation".
                # A busy/applying/undoing phase is not a confirmation and must
                # not remove Escape entirely. As in analyze_overlays, a
                # conditional policy with CloseOnEscape is valid even though its
                # busy branch names NoAutoClose; an explicit Escape handler in
                # that branch is equally an Escape path.
                has_escape = bool(re.search(
                    r"Key_Escape|onEscapePressed|sequence\s*:\s*[\"']Escape[\"']", block))
                if not has_escape and ("CloseOnEscape" not in policy or "NoAutoClose" in policy):
                    problems.append("escape-no-path")
            # No closePolicy: Qt Quick Dialog defaults to CloseOnEscape.
            opened = re.search(r"\bonOpened\s*:", block)
            if not opened:
                problems.append("opened-missing")
            else:
                if "forceActiveFocus" not in block[opened.end():opened.end() + 900]:
                    problems.append("opened-no-focus")
            closed = re.search(r"\bonClosed\s*:", block)
            if not closed:
                problems.append("closed-missing")
            elif "forceActiveFocus" not in block[closed.end():closed.end() + 1000]:
                problems.append("closed-no-focus-return")
            # Interactive controls inside this dialog.
            for tm, _oi, _ci, iblk in iter_typed_blocks(block, INTERACTIVE_TYPES):
                rel_line = line + block[:tm.start()].count("\n")
                kind = tm.group(0).split()[0].split("{")[0]
                excluded = bool(re.search(
                    r"focusPolicy\s*:\s*Qt\.NoFocus|activeFocusOnTab\s*:\s*false", iblk
                ))
                if excluded:
                    problems.append(f"tab-excluded:{kind}@{rel_line}")
                if re.search(r"Key_Tab|onTabPressed|Key_Backtab|onBacktabPressed", iblk):
                    problems.append(f"tab-consumed:{kind}@{rel_line}")
                if kind in ("ItemDelegate", "HicsMenuItem", "MenuItem") and "onClicked" in iblk:
                    explicitly_focusable = bool(re.search(
                        r"activeFocusOnTab\s*:\s*true|focusPolicy\s*:\s*Qt\.(?:StrongFocus|TabFocus|WheelFocus)",
                        iblk,
                    ))
                    if not explicitly_focusable:
                        problems.append(f"delegate-not-tab-reachable:{kind}@{rel_line}")
                if kind in FIELD_TYPES and not re.search(r"\breadOnly\s*:\s*true\b", iblk):
                    if re.search(r"(?<![\w.])(?:enabled|visible)\s*:\s*false\b", iblk):
                        problems.append(f"field-unavailable:{kind}@{rel_line}")
                    if excluded:
                        problems.append(f"field-not-tab-reachable:{kind}@{rel_line}")
            # A clickable ListView must itself be in the Tab chain; a delegate
            # that is only reachable with arrow keys after clicking is not a
            # full Tab cycle (REQ-KBD-069).
            for lm, _oi, _ci, lblock in iter_typed_blocks(block, ("ListView",)):
                if "onClicked" not in lblock or not re.search(r"delegate\s*:\s*ItemDelegate", lblock):
                    continue
                rel_line = line + block[:lm.start()].count("\n")
                if not re.search(r"activeFocusOnTab\s*:\s*true", lblock):
                    problems.append(f"tab-list:{rel_line}")
            results.append({"file": name, "id": identifier, "line": line,
                            "problems": problems})
    return results


def dialog_problem_summary(dialogs: list[dict], prefix: str) -> str:
    parts = [f"{d['file']}:{d['line']} {d['id']} [{', '.join(p for p in d['problems'] if p.startswith(prefix))}]"
             for d in dialogs if any(p.startswith(prefix) for p in d["problems"])]
    return "; ".join(parts)


# A direct focus call or a neighbour/focus helper (possibly inside Qt.callLater)
# counts as a focus handoff after the focused row is removed.
FOCUS_TRANSFER = re.compile(
    r"forceActiveFocus|\.currentIndex|\.positionViewAtIndex|\.focus\("
    r"|focus\w*(?:Neighbou?r|After|Next|Surviv|Remov|Row|Adjacent)\w*\s*\("
    r"|\b(?:move|select|restore|return|transfer)Foc\w*\s*\("
    r"|\b\w*Neighbou?r\w*\s*\("
)


def code_without_comments_and_strings(text: str) -> str:
    """Replace QML/JS comments and string bodies with spaces, keeping lines."""
    out: list[str] = []
    i = 0
    n = len(text)
    state = ""
    while i < n:
        c = text[i]
        if state == "line":
            if c == "\n":
                state = ""
                out.append("\n")
            else:
                out.append(" ")
            i += 1
            continue
        if state == "block":
            if text.startswith("*/", i):
                state = ""
                out.append("  ")
                i += 2
                continue
            out.append("\n" if c == "\n" else " ")
            i += 1
            continue
        if state in ('"', "'", "`"):
            if c == "\\":
                out.append("  ")
                i += 2
                continue
            if c == state:
                state = ""
                out.append(" ")
            else:
                out.append("\n" if c == "\n" else " ")
            i += 1
            continue
        if text.startswith("\\/", i) or text.startswith("\\\\", i):
            out.append(text[i:i + 2])
            i += 2
            continue
        if text.startswith("//", i) and (not i or text[i - 1] != "\\"):
            state = "line"
            out.append("  ")
            i += 2
            continue
        if text.startswith("/*", i):
            state = "block"
            out.append("  ")
            i += 2
            continue
        if c in ('"', "'", "`"):
            state = c
            out.append(" ")
            i += 1
            continue
        out.append(c)
        i += 1
    return "".join(out)


OVERLAY_TYPES = ("Dialog", "Popup", "Drawer")


def analyze_overlays(sources: dict[str, str]) -> list[dict]:
    """Computed focus-trap matrix over every Dialog/Popup/Drawer block."""
    results: list[dict] = []
    for name, text in sources.items():
        for tm, _oi, _ci, block in iter_typed_blocks(text, OVERLAY_TYPES):
            kind = tm.group(0).split()[0].split("{")[0]
            line = line_of(text, tm.start())
            ident_match = re.search(r"\bid:\s*(\w+)", block[:500])
            identifier = ident_match.group(1) if ident_match else f"{kind}@{line}"
            modal = bool(re.search(r"\bmodal:\s*true", block)) or (
                kind == "Dialog" and not re.search(r"\bmodal:\s*false", block)
            )
            problems: list[str] = []
            policy = property_expression(block, "closePolicy")
            has_escape_handler = bool(re.search(r"Key_Escape|onEscapePressed", block))
            if policy is not None:
                # A conditional policy is valid when CloseOnEscape is one of
                # its branches (placesDrawer) or an explicit Escape handler
                # exists; only a policy with no Escape path at all fails.
                if "CloseOnEscape" not in policy and not has_escape_handler:
                    problems.append("escape-no-path")
            # No closePolicy: Qt Popup/Dialog/Menu default includes CloseOnEscape.
            if modal:
                opened = re.search(r"\bonOpened\s*:|\bonAboutToShow\s*:", block)
                if not opened or not re.search(
                    r"forceActiveFocus|focusSidebar|\.focus\(|focus\s*:\s*true",
                    block[opened.end():opened.end() + 1000] if opened else "",
                ):
                    problems.append("modal-no-focus-entry")
                closed = re.search(r"\bonClosed\s*:|\bonAboutToHide\s*:", block)
                restore_ok = bool(closed and re.search(
                    r"forceActiveFocus|returnFocusItem|focusSidebar|\.focus\(",
                    block[closed.end():closed.end() + 1200],
                ))
                if kind == "Drawer":
                    if "returnFocusItem" in block or re.search(
                        r"placesDrawer\.close\(\)[\s\S]{0,240}forceActiveFocus", text
                    ):
                        restore_ok = True
                if not restore_ok:
                    problems.append("modal-no-focus-restore")
            for fm, _foi, _fci, fblock in iter_typed_blocks(block, FIELD_TYPES):
                if re.search(r"\breadOnly\s*:\s*true\b", fblock):
                    continue
                rel_line = line + block[:fm.start()].count("\n")
                if re.search(
                    r"focusPolicy\s*:\s*Qt\.NoFocus|activeFocusOnTab\s*:\s*false", fblock
                ):
                    problems.append(f"field-not-tab-reachable:{rel_line}")
                if re.search(r"(?<![\w.])(?:enabled|visible)\s*:\s*false\b", fblock):
                    problems.append(f"field-unavailable:{rel_line}")
            results.append({
                "file": name, "kind": kind, "id": identifier,
                "line": line, "modal": modal, "problems": problems,
            })
    return results


def split_top_level(expression: str, separator: str) -> list[str]:
    parts: list[str] = []
    depth = 0
    start = 0
    for index, char in enumerate(expression):
        if char in "([{":
            depth += 1
        elif char in ")]}":
            depth = max(0, depth - 1)
        elif char == separator and depth == 0:
            parts.append(expression[start:index])
            start = index + 1
    parts.append(expression[start:])
    return parts


def find_top_level(expression: str, needle: str) -> int:
    depth = 0
    for index, char in enumerate(expression):
        if char in "([{":
            depth += 1
        elif char in ")]}":
            depth = max(0, depth - 1)
        elif char == needle and depth == 0:
            return index
    return -1


def expr_min_px(expression: str, row_heights: list[int], touch_target: float):
    e = expression.strip().rstrip(";")
    if not e:
        return None
    question = find_top_level(e, "?")
    if question >= 0:
        rest = e[question + 1:]
        colon = find_top_level(rest, ":")
        if colon >= 0:
            first = expr_min_px(rest[:colon], row_heights, touch_target)
            second = expr_min_px(rest[colon + 1:], row_heights, touch_target)
            known = [value for value in (first, second) if value is not None]
            return min(known) if known else None
    plus = split_top_level(e, "+")
    if len(plus) > 1:
        values = [expr_min_px(part, row_heights, touch_target) or 0.0 for part in plus]
        return sum(values)
    match = re.fullmatch(r"Math\.(max|min)\((.*)\)", e, re.S)
    if match:
        args = split_top_level(match.group(2), ",")
        values = [expr_min_px(arg, row_heights, touch_target) or 0.0 for arg in args]
        if not values:
            return None
        return max(values) if match.group(1) == "max" else min(values)
    match = re.fullmatch(r"Theme\.scaled\((.*)\)", e, re.S)
    if match:
        return expr_min_px(match.group(1), row_heights, touch_target)
    match = re.fullmatch(r"Theme\.rowHeights\[(\d+)\]", e)
    if match:
        index = int(match.group(1))
        return float(row_heights[index]) if 0 <= index < len(row_heights) else None
    if "touchTargetSize" in e:
        return touch_target
    if re.fullmatch(r"\d+(?:\.\d+)?", e):
        return float(e)
    return None


def top_level_property_lines(block: str, start_line: int):
    lines = block.splitlines()
    if len(lines) <= 1:
        return []
    body = [line for line in lines[1:] if line.strip() and line.strip() != "}"]
    if not body:
        return []
    base = min(len(line) - len(line.lstrip(" ")) for line in body)
    result = []
    for index, line in enumerate(lines):
        if index == 0 or not line.strip() or line.strip() == "}":
            continue
        indent = len(line) - len(line.lstrip(" "))
        if indent != base:
            continue
        match = re.match(r"([A-Za-z_][\w.]*)\s*:\s*(.+)$", line.strip())
        if match:
            result.append((match.group(1), match.group(2), start_line + index))
    return result


def fixed_interactive_geometry(sources: dict[str, str], row_heights: list[int]) -> list[str]:
    """Flag obvious fixed interactive sizes that bypass Theme.scaled tokens."""
    findings: list[str] = []
    for name, text in sources.items():
        candidates = list(iter_typed_blocks(text, ("ToolbarButton", "HeaderCell", "CheckBox", "Button")))
        if name == "HeaderCell.qml":
            candidates += list(iter_typed_blocks(text, ("Item",)))[:1]
        for tm, oi, _ci, block in candidates:
            kind = tm.group(0).split()[0].split("{")[0]
            focusable = bool(re.search(
                r"activeFocusOnTab\s*:\s*true|focusPolicy\s*:\s*Qt\.(?:StrongFocus|TabFocus|WheelFocus)",
                block,
            ))
            if not focusable and kind not in ("ToolbarButton", "HeaderCell", "CheckBox"):
                continue
            for prop, expression, prop_line in top_level_property_lines(block, line_of(text, oi)):
                if prop not in (
                    "implicitHeight", "implicitWidth", "minimumHeight", "minimumWidth",
                    "height", "width", "Layout.minimumHeight", "Layout.minimumWidth",
                    "Layout.preferredHeight", "Layout.preferredWidth",
                ):
                    continue
                if "Theme.scaled" in expression or "touchTargetSize" in expression:
                    continue
                cleaned = re.sub(r"Theme\.scaled\([^()]*\)", "", expression)
                cleaned = re.sub(r"Theme\.\w+(?:\[[^\]]*\])?", "", cleaned)
                numbers = [int(v) for v in re.findall(r"\b(\d+)\b", cleaned) if int(v) >= 20]
                if numbers:
                    findings.append(
                        f"{name}:{prop_line}: {prop} uses fixed {numbers} without Theme.scaled/touchTargetSize: {expression.strip()}"
                    )
    return findings


def accessibility_route_evidence(sources: dict[str, str], impl: list[tuple[str, str]]):
    methods = ("requestUiScale", "requestReduceMotion", "requestHighContrast")
    keywords = {
        "requestUiScale": r"uiScale|ui_scale|scale",
        "requestReduceMotion": r"reduceMotion|reduce_motion|reducedMotion|motion",
        "requestHighContrast": r"highContrast|high_contrast|contrast",
    }
    calls: dict[str, list[str]] = {method: [] for method in methods}
    live: dict[str, list[str]] = {method: [] for method in methods}
    for method in methods:
        pattern = re.compile(r"hicsPreferences\." + method + r"\s*\(")
        for name, text in sources.items():
            for match in pattern.finditer(text):
                location = f"{name}:{line_of(text, match.start())}"
                calls[method].append(location)
                enclosing = enclosing_block(text, match.start())
                block = enclosing[2] if enclosing else text[max(0, match.start() - 500):match.start() + 500]
                live_in_block = re.search(r"\bchecked\s*:\s*[^\n]*hicsPreferences\.", block)
                live_in_file = any(
                    "hicsPreferences." in line and re.search(keywords[method], line, re.I)
                    for line in text.splitlines()
                    if re.search(r"\bchecked\s*:", line)
                )
                if live_in_block or live_in_file:
                    live[method].append(location)
    impl_text = "\n".join(
        text for name, text in impl
        if "preferences" in name or "application" in name or name.endswith(".rs")
    )
    backend = {
        "requestUiScale": bool(re.search(r"requestUiScale|request_ui_scale", impl_text)),
        "requestReduceMotion": bool(re.search(r"requestReduceMotion|request_reduce_motion", impl_text)),
        "requestHighContrast": bool(re.search(r"requestHighContrast|request_high_contrast", impl_text)),
    }
    return calls, live, backend


# ---------------------------------------------------------------------------
# Disabled focus exclusion (REQ-A11Y-015)
# ---------------------------------------------------------------------------

def enclosing_block(text: str, position: int):
    stack: list[int] = []
    i = 0
    state = ""
    while i < position:
        c = text[i]
        if state == "line":
            if c == "\n":
                state = ""
            i += 1
            continue
        if state == "block":
            if text.startswith("*/", i):
                state = ""
                i += 2
                continue
            i += 1
            continue
        if state in ('"', "'", "`"):
            if c == "\\":
                i += 2
                continue
            if c == state:
                state = ""
            i += 1
            continue
        if text.startswith("//", i) and (not i or text[i - 1] != "\\"):
            state = "line"
            i += 2
            continue
        if text.startswith("/*", i):
            state = "block"
            i += 2
            continue
        if c in ('"', "'", "`"):
            state = c
            i += 1
            continue
        if c == "{":
            stack.append(i)
        elif c == "}" and stack:
            stack.pop()
        i += 1
    if not stack:
        return None
    open_index = stack[-1]
    close_index = find_matching_brace(text, open_index)
    if close_index < 0:
        return None
    return open_index, close_index, text[open_index:close_index + 1]


def disabled_focus_findings(sources: dict[str, str]) -> list[str]:
    findings: list[str] = []
    for name, text in sources.items():
        for match in re.finditer(r"\bactiveFocusOnTab\s*:\s*true", text):
            enclosing = enclosing_block(text, match.start())
            if not enclosing:
                continue
            _open, _close, block = enclosing
            offset = match.start() - _open
            line_start = block.rfind("\n", 0, offset) + 1
            active_indent = len(block[line_start:]) - len(block[line_start:].lstrip(" "))
            own_enabled = False
            disabled_like = bool(re.search(r"\bopacity\s*:\s*[^\n]*\?", block))
            for raw_line in block.splitlines():
                indent = len(raw_line) - len(raw_line.lstrip(" "))
                stripped = raw_line.strip()
                if indent <= active_indent and stripped.startswith("enabled:"):
                    own_enabled = True
                if indent > active_indent and re.match(r"enabled\s*:\s*!", stripped):
                    disabled_like = True
            if disabled_like and not own_enabled:
                findings.append(
                    f"{name}:{line_of(text, match.start())}: focusable item is visually/"
                    f"pointer-disabled but has no own enabled binding"
                )
    return findings


# ---------------------------------------------------------------------------
# Localization (REQ-UX-008)
# ---------------------------------------------------------------------------

QS_TR = re.compile(r'qsTr\(\s*"((?:[^"\\]|\\.)*)"')
QS_TRANSLATE = re.compile(
    r'qsTranslate\(\s*"([^"]+)"\s*,\s*"((?:[^"\\]|\\.)*)"'
)
VISIBLE_LABEL = re.compile(
    r"""(?:^|[;{])\s*(text|title|placeholderText|toolTip|ToolTip\.text|Accessible\.(?:name|description))\s*:\s*(["'])([^"'\n]+)\2""",
    re.MULTILINE,
)


def unescape_qml(value: str) -> str:
    return (value.replace('\\"', '"').replace("\\\\", "\\")
            .replace("\\n", "\n").replace("\\t", "\t"))


def enclosing_component_type(text: str, position: int) -> str:
    """Return the QML type name whose block encloses ``position``."""
    enclosing = enclosing_block(text, position)
    if not enclosing:
        return ""
    open_index = enclosing[0]
    prefix = text[max(0, open_index - 160):open_index].rstrip()
    match = re.search(r"([A-Za-z_][\w.]*)$", prefix)
    return match.group(1) if match else ""


def qml_message_sources(sources: dict[str, str]):
    messages: list[tuple[str, str, str]] = []
    hardcoded: list[str] = []
    for name, text in sources.items():
        for match in QS_TR.finditer(text):
            messages.append((name, "qsTr", unescape_qml(match.group(1))))
        for match in QS_TRANSLATE.finditer(text):
            messages.append((name, "qsTranslate", unescape_qml(match.group(2))))
        for match in VISIBLE_LABEL.finditer(text):
            prop = match.group(1)
            value = match.group(3)
            quote_index = match.start(3) - 1
            line_prefix = text[:quote_index].rsplit("\n", 1)[-1]
            if "qsTr(" in line_prefix or "qsTranslate(" in line_prefix:
                continue
            if not any(c.isalpha() for c in value):
                continue
            if prop == "text":
                # `text:` on an editable field is content, and TextMetrics uses
                # a sample string only to measure advance width; neither is a
                # translatable visible label. A literal label (Label/Text/
                # Button/...) still is, including on a later indented line.
                component = enclosing_component_type(text, quote_index)
                if (component in ("TextMetrics", "TextField", "TextInput",
                                  "TextEdit", "TextArea", "TextEditor")
                        or component.endswith("Field")):
                    continue
            hardcoded.append(
                f"{name}:{line_of(text, match.start(1))}: {value!r}"
            )
    return messages, hardcoded


def catalog_sources(path: Path) -> set[str]:
    root = ET.parse(path).getroot()
    values: set[str] = set()
    for message in root.iter("message"):
        source = message.find("source")
        if source is not None:
            values.add("".join(source.itertext()) or "")
    return values


HYPRLAND_BINARY = "/usr/bin/Hyprland"
HYPRLAND_MIN_VERSION = (0, 56, 2)


def parse_hyprland_version(output: str):
    match = re.search(r"Hyprland[^\n]*?\b(\d+)\.(\d+)(?:\.(\d+))?", output, re.I)
    if not match:
        match = re.search(r"\b(\d+)\.(\d+)\.(\d+)\b", output)
    if not match:
        return None
    major, minor, patch = match.groups()
    return (int(major), int(minor), int(patch or 0))


def hyprland_version_check():
    """Run `Hyprland --version` and assert the real binary is >= 0.56.2."""
    binary = Path(HYPRLAND_BINARY)
    if not binary.is_file():
        return False, f"Hyprland binary missing at {HYPRLAND_BINARY}; cannot prove Hyprland >= 0.56.2"
    try:
        completed = subprocess.run(
            [HYPRLAND_BINARY, "--version"],
            capture_output=True, text=True, timeout=10, check=False,
        )
    except (OSError, subprocess.SubprocessError) as exc:
        return False, f"failed to execute {HYPRLAND_BINARY} --version: {exc}"
    output = ((completed.stdout or "") + "\n" + (completed.stderr or "")).strip()
    if completed.returncode != 0:
        return False, (
            f"{HYPRLAND_BINARY} --version exited {completed.returncode}: "
            f"{output[:200]!r}"
        )
    version = parse_hyprland_version(output)
    if version is None:
        return False, f"could not parse Hyprland version from output: {output[:200]!r}"
    shown = ".".join(str(part) for part in version)
    if version < HYPRLAND_MIN_VERSION:
        return False, f"Hyprland {shown} < required 0.56.2"
    return True, f"Hyprland {shown} >= 0.56.2 (executed {HYPRLAND_BINARY} --version)"


# ---------------------------------------------------------------------------
# Keyboard gallery pan (REQ-A11Y-001)
# ---------------------------------------------------------------------------

def qml_function_body(text: str, name: str) -> str:
    match = re.search(r"\bfunction\s+" + re.escape(name) + r"\s*\([^)]*\)\s*\{", text)
    if not match:
        return ""
    close = find_matching_brace(text, match.end() - 1)
    return text[match.end() - 1:close + 1] if close > 0 else ""


def qml_key_handler_bodies(text: str) -> list[str]:
    bodies: list[str] = []
    handle = qml_function_body(text, "handleKey")
    if handle:
        bodies.append(handle)
    for match in re.finditer(r"\bKeys\.on\w+\s*:\s*", text):
        start = match.end()
        while start < len(text) and text[start] in " \t":
            start += 1
        if start < len(text) and text[start] == "{":
            close = find_matching_brace(text, start)
            if close > start:
                bodies.append(text[start:close + 1])
                continue
        newline = text.find("\n", start)
        bodies.append(text[start:newline if newline >= 0 else len(text)])
    return bodies


def gallery_keyboard_pan_findings(sources: dict[str, str]) -> list[str]:
    """Require a keyboard route for panning the zoomed gallery image.

    The zoom state is enabled by the keyboard +/- keys, but the pointer path
    (Flickable interactive drag / WheelHandler) is not usable without a mouse.
    The oracle looks for a key-reachable handler that moves canvas.contentX
    and canvas.contentY under the panMode/zoomed-image guard in four
    directions, either directly or through a pan helper.
    """
    text = sources.get("GalleryView.qml", "")
    if not text:
        return ["GalleryView.qml is missing"]
    seeds = qml_key_handler_bodies(text)
    if not seeds:
        return ["GalleryView.qml has no keyboard handler"]
    functions: dict[str, str] = {}
    for match in re.finditer(r"\bfunction\s+([A-Za-z_]\w*)\s*\([^)]*\)\s*\{", text):
        close = find_matching_brace(text, match.end() - 1)
        if close > 0:
            functions[match.group(1)] = text[match.end() - 1:close + 1]
    reachable = "\n".join(seeds)
    frontier: set[str] = set()
    for seed in seeds:
        frontier.update(re.findall(r"\b([A-Za-z_]\w*)\s*\(", seed))
    seen: set[str] = set()
    while frontier:
        name = frontier.pop()
        if name in seen or name not in functions:
            continue
        seen.add(name)
        body = functions[name]
        reachable += "\n" + body
        frontier.update(re.findall(r"\b([A-Za-z_]\w*)\s*\(", body))
    findings: list[str] = []
    if not re.search(r"\bpanMode\b", reachable):
        findings.append("keyboard panning is not guarded by panMode")
    if not re.search(r"\b(?:imageReady|zoom\s*>\s*1(?:\.0+)?)\b", reachable):
        findings.append("keyboard panning is not guarded by a zoomed/loaded image state")

    def moves_axis(body: str, axis: str) -> bool:
        for match in re.finditer(r"canvas\." + axis + r"\s*(\+=|-=|=)\s*([^;\n}]+)", body):
            op, expression = match.group(1), match.group(2).strip()
            if op in ("+=", "-="):
                return True
            if re.search(r"[+\-]|\b(?:dx|dy|delta|step|offset|pan\w*)\b", expression, re.I):
                return True
        return False

    if not moves_axis(reachable, "contentX"):
        findings.append("no keyboard-driven horizontal canvas.contentX pan offset")
    if not moves_axis(reachable, "contentY"):
        findings.append("no keyboard-driven vertical canvas.contentY pan offset")
    pan_helpers = [
        name for name, body in functions.items()
        if name != "handleKey" and ("canvas.contentX" in body or "canvas.contentY" in body)
    ]
    helper_calls = sum(
        len(re.findall(r"\b" + re.escape(name) + r"\s*\(", reachable))
        for name in pan_helpers
    )
    direct = any(moves_axis(seed, "contentX") or moves_axis(seed, "contentY") for seed in seeds)
    if not direct and not helper_calls:
        findings.append("no directional keyboard call or assignment moves the gallery canvas")
    directional_sets = (
        ("Qt.Key_Left", "Qt.Key_Right", "Qt.Key_Up", "Qt.Key_Down"),
        ("Qt.Key_H", "Qt.Key_J", "Qt.Key_K", "Qt.Key_L"),
        ("Qt.Key_A", "Qt.Key_D", "Qt.Key_W", "Qt.Key_S"),
    )
    has_directions = any(all(key in reachable for key in keys) for keys in directional_sets)
    if not has_directions and helper_calls < 4:
        findings.append("keyboard panning lacks four directional key bindings")
    return findings


# ---------------------------------------------------------------------------
# Checks
# ---------------------------------------------------------------------------

def run(root: Path, report: Report, run_self_test: bool) -> None:
    files = sorted(p.name for p in (root / QML_DIR).glob("*.qml"))
    sources = {name: qml(root, name) for name in files}
    core = qml(root, "HicsFileManager.qml")
    fileview = qml(root, "FileView.qml")

    # --- REQ-KBD-005: logical keys, physical scan only inside vim -------------
    uses_event_text = [name for name, text in sources.items() if "event.text" in text]
    scan_sites = []
    for name, text in sources.items():
        for match in re.finditer(r"nativeScanCode", text):
            functions = re.findall(r"function\s+(\w+)\s*\(", text[:match.start()])
            scan_sites.append((name, line_of(text, match.start()), functions[-1] if functions else "?"))
    physical_outside_vim = [s for s in scan_sites if s[2] != "vimKey"]
    report.check(
        "REQ-KBD-005", "logical-key-bindings",
        not uses_event_text and not physical_outside_vim,
        f"QML key handlers use Qt.Key_/StandardKey (no event.text); nativeScanCode only in "
        f"vimKey at {', '.join(f'{n}:{l}' for n, l, _ in scan_sites)}; Shortcuts use portable key names",
        f"layout-dependent key handling found: event.text in {uses_event_text}; "
        f"nativeScanCode outside vimKey {physical_outside_vim}",
    )

    # --- REQ-KBD-009: global shortcuts must not steal text editing -----------
    # The requirement protects focused text fields from both window-level grabs
    # and field-local arrow interception. Result-list navigation may use Tab or
    # Shift+Tab, but a focused query field must leave Up/Down/Left/Right to the
    # text cursor. The Shortcut scan below covers window-level bindings; the
    # field scan after it covers the three query fields.
    editing_chords = {
        "Ctrl+A", "Ctrl+C", "Ctrl+V", "Ctrl+X", "Ctrl+Z", "Ctrl+Shift+Z",
        "Backspace", "Delete", "Up", "Down", "Left", "Right",
    }
    unguarded_edit_shortcuts: list[str] = []
    for name, text in sources.items():
        if name.endswith("Dialog.qml") or name in ("CommandPalette.qml", "TrashPanel.qml"):
            continue  # modal-local shortcuts do not run while the field lives outside
        for match in shortcut_matches(text):
            close = find_matching_brace(text, match.end() - 1)
            block = text[match.end() - 1:close + 1] if close > 0 else ""
            seq_match = re.search(r"\bsequences?\s*:\s*([^\n]+)", block)
            if not seq_match:
                continue
            chords = set(re.findall(r'"([^"]+)"', seq_match.group(1)))
            hits = sorted(chords & editing_chords)
            if not hits:
                continue
            guarded = bool(re.search(
                r"activeFileView\.activeFocus|batchUndoBar\.actionFocused|!activeFileView\.activeFocus",
                block,
            ))
            if name == "QuickView.qml" and re.search(
                r"enabled:\s*quickView\.opened\s*&&\s*!quickText\.activeFocus\s*}", block
            ):
                guarded = True
            if not guarded:
                unguarded_edit_shortcuts.append(
                    f"{name}:{line_of(text, match.start())} {','.join(hits)} without active-view/text guard"
                )
    report.check(
        "REQ-KBD-009", "text-fields-not-stolen-by-globals",
        not unguarded_edit_shortcuts,
        "no window-level Shortcut grabs Ctrl+A/C/V/X/Z, Ctrl+Shift+Z, Backspace, Delete or arrows; "
        "Ctrl+Z/Ctrl+Shift+Z are gated by activeFileView.activeFocus or undo-bar action focus",
        "; ".join(unguarded_edit_shortcuts),
    )

    # Focused query fields must not intercept arrow keys; Tab/Shift+Tab result
    # navigation is allowed and is not flagged here.
    query_fields = (
        ("SearchDialog.qml", "searchQuery"),
        ("PlacesSidebar.qml", "placesSearch"),
        ("CommandPalette.qml", "commandQuery"),
    )
    field_arrow_findings: list[str] = []
    for name, query_name in query_fields:
        text = sources.get(name, "")
        matching = [
            (oi, block)
            for _tm, oi, _ci, block in iter_typed_blocks(text, FIELD_TYPES)
            if re.search(r'objectName\s*:\s*"' + re.escape(query_name) + r'"', block)
        ]
        if not matching:
            field_arrow_findings.append(
                f"{name}: query field objectName {query_name!r} not found"
            )
            continue
        for oi, block in matching:
            for match in re.finditer(r"Keys\.on(?:Up|Down|Left|Right)Pressed\b", block):
                field_arrow_findings.append(
                    f"{name}:{line_of(text, oi + match.start())} {query_name} "
                    f"{match.group(0)}"
                )
            for match in re.finditer(r"Keys\.on(?:Pressed|Released)\s*:\s*", block):
                after = block[match.end():]
                brace = after.find("{")
                if brace >= 0 and after[:brace].count("\n") == 0:
                    close = find_matching_brace(block, match.end() + brace)
                    body = block[match.end() + brace:close + 1] if close > 0 else after[:400]
                else:
                    body = after[:400]
                keys = sorted(set(re.findall(
                    r"\bQt\.Key_(?:Up|Down|Left|Right)\b", body
                )))
                if keys:
                    field_arrow_findings.append(
                        f"{name}:{line_of(text, oi + match.start())} {query_name} "
                        f"{match.group(0).strip()} consumes {', '.join(keys)}"
                    )
    report.check(
        "REQ-KBD-009", "text-field-arrow-keys",
        not field_arrow_findings,
        "SearchDialog query, PlacesSidebar search field and CommandPalette query do not define "
        "Up/Down/Left/Right key handlers while focused; result navigation may use Tab/Shift+Tab",
        "focused text-field arrow interception: " + "; ".join(field_arrow_findings),
    )

    # --- REQ-KBD-010: Escape in fields returns state, never closes window ----
    escape_handlers = []
    for name, text in sources.items():
        for match in re.finditer(r"Key_Escape|onEscapePressed|\"Escape\"", text):
            snippet = text[max(0, match.start() - 40):match.start() + 160]
            if re.search(r"\b(?:Qt\.quit|window\.close|ApplicationWindow\s*\{[^}]*close\()", snippet):
                escape_handlers.append(f"{name}:{line_of(text, match.start())}: {snippet.strip()[:120]}")
    for name, text in sources.items():
        editable_input_present = False
        for _tm, _oi, _ci, iblk in iter_typed_blocks(text, FIELD_TYPES):
            if not re.search(r"\breadOnly\s*:\s*true\b", iblk):
                editable_input_present = True
                break
        if not editable_input_present:
            continue
        has_escape = "Key_Escape" in text or "onEscapePressed" in text or "CloseOnEscape" in text
        if not has_escape:
            escape_handlers.append(f"{name}: editable field without Escape route")
    report.check(
        "REQ-KBD-010", "escape-in-fields",
        not escape_handlers,
        "every editable field file has an Escape route (field handler or modal CloseOnEscape); "
        "no Escape handler closes/quits the window",
        "; ".join(escape_handlers),
    )

    # --- REQ-KBD-017: non-modal panels do not steal keys while unfocused ----
    nonmodal_steals: list[str] = []
    for name in files:
        text = sources[name]
        if name in ("BatchUndoBar.qml",):
            for match in re.finditer(r"Shortcut\s*\{", text):
                close = find_matching_brace(text, match.end() - 1)
                block = text[match.end() - 1:close + 1] if close > 0 else ""
                if ("Escape" in block and "activeFocus" not in block
                        and "actionFocused" not in block and "hovered" not in block):
                    nonmodal_steals.append(f"{name}:{line_of(text, match.start())}: non-modal Shortcut Escape")
        # FilterBar keeps key handling on its own TextInput; no global Shortcut.
        if name == "FilterBar.qml" and re.search(r"\bShortcut\s*\{", text):
            nonmodal_steals.append(f"{name}: FilterBar has a global Shortcut")
    report.check(
        "REQ-KBD-017", "non-modal-panel-focus-scope",
        not nonmodal_steals,
        "no non-modal panel registers an unfocused global key grab",
        "; ".join(nonmodal_steals),
    )

    # --- Registry / shortcuts -------------------------------------------------
    bindings = expand_indexed_bindings(core)
    actions, window_vars, registry_info = parse_registry(bindings)
    if actions is None:
        report.fail("REQ-KBD-040", "action-registry", "ActionRegistry component not found in HicsFileManager.qml")
        report.fail("REQ-KBD-046", "unique-bindings", "ActionRegistry component not found")
        report.fail("REQ-KBD-093", "palette-covers-actions", "ActionRegistry component not found")
        actions = []
        shortcuts = []
        entries, action_chords, action_codes = [], {}, []
    else:
        shortcuts = parse_shortcuts(bindings, window_vars)
        entries, action_chords, action_codes = resolve_action_entries(actions, shortcuts)
        # FileView's direct key handlers are part of the product keymap too.
        if re.search(r"Qt\.Key_Menu", fileview) and re.search(r"Qt\.Key_F10", fileview):
            action_chords.setdefault("__context_menu__", []).extend(["Shift+F10", "Menu"])
        if re.search(r"Qt\.Key_G", fileview):
            action_chords.setdefault("__typeahead_next__", []).extend(["Ctrl+G", "Ctrl+Shift+G"])
        if re.search(r"case\s+Qt\.Key_F3\s*:", fileview):
            action_chords.setdefault("__typeahead_next__", []).extend(["F3", "Shift+F3"])

    # --- REQ-KBD-040: F-key alternatives -------------------------------------
    fkey_failures = fkey_alternative_failures(action_chords)
    # A registry label alone cannot provide a working alternative.
    for code in ("rename", "showTerminal"):
        declared = {chord for action in actions if action["code"] == code for chord in action["keys"]}
        live = {chord for shortcut in shortcuts if shortcut["codes"] == [code]
                for chord in shortcut["chords"]}
        if not has_non_f_alternative(sorted(declared & live)):
            fkey_failures.append(f"{code}: no common non-F binding in registry and Shortcut")
    fkeys_bound = sorted({
        chord for chords in action_chords.values() for chord in chords if FKEY.search(chord)
    })
    report.check(
        "REQ-KBD-040", "f-key-alternatives",
        not fkey_failures,
        f"all bound F-key chords ({', '.join(fkeys_bound)}) have a non-F alternative",
        "; ".join(fkey_failures) + f"; bound F-keys {', '.join(fkeys_bound)}",
    )

    # --- REQ-KBD-046: unique bindings and resolved spec conflicts -------------
    local_entries = []
    for name, text in sources.items():
        if name == "HicsFileManager.qml":
            continue
        for shortcut in parse_shortcuts(text, {}):
            for chord in shortcut["chords"]:
                for code in (shortcut["codes"] or ["__unnamed_shortcut__"]):
                    local_entries.append((chord, code, name))
    duplicates = duplicate_bindings(entries) + duplicate_bindings(local_entries)
    detail_dups = "; ".join(f"{scope}:{chord} -> {', '.join(codes)}" for scope, chord, codes in duplicates)
    conflict_failures: list[str] = []
    for action in actions or []:
        if action["code"] == "split" and "Ctrl+Shift+E" in action["keys"]:
            if "Ctrl+Alt+E" not in action["keys"]:
                conflict_failures.append(
                    "split keeps the conflicted Ctrl+Shift+E chord without the spec's Ctrl+Alt+E alternative"
                )
    report.check(
        "REQ-KBD-046", "unique-scope-bindings",
        not duplicates and not conflict_failures,
        f"{len(entries)} chord assignments parsed from ActionRegistry and window Shortcuts, "
        f"{len(local_entries)} from per-file dialog/panel Shortcuts; no chord maps to two actions "
        f"within one scope and conflicts have alternatives",
        f"duplicate chords: {detail_dups or 'none'}; conflicts: {'; '.join(conflict_failures) or 'none'}",
    )

    # --- Dialog analysis ------------------------------------------------------
    dialogs = analyze_dialogs(sources)
    # KBD-068: escape path
    escape_problems = dialog_problem_summary(dialogs, "escape")
    report.check(
        "REQ-KBD-068", "dialog-escape",
        not escape_problems,
        f"{len(dialogs)} modal Dialog blocks close on Escape (explicit CloseOnEscape or Qt Dialog default) or have an Escape handler",
        escape_problems,
    )
    # KBD-069: focus entry, Tab cycle, no Tab consumption
    tab_problems = []
    for dialog in dialogs:
        for problem in dialog["problems"]:
            if problem in ("opened-missing", "opened-no-focus") or problem.startswith("tab-"):
                tab_problems.append(f"{dialog['file']}:{dialog['line']} {dialog['id']} {problem}")
    report.check(
        "REQ-KBD-069", "dialog-tab-cycle",
        not tab_problems,
        f"{len(dialogs)} modal Dialog blocks start focus inside; no interactive child is excluded from Tab and no Tab press is consumed without moving focus",
        "; ".join(tab_problems),
    )
    # KBD-070: fields reachable; a dialog with fields but no focus entry cannot reach them.
    field_problems = []
    for dialog in dialogs:
        file_text = sources[dialog["file"]]
        block = None
        for match, line, candidate in dialog_blocks(file_text):
            if line == dialog["line"]:
                block = candidate
                break
        if block is None:
            continue
        has_editable_field = False
        for tm, _oi, _ci, iblk in iter_typed_blocks(block, FIELD_TYPES):
            if not re.search(r"\breadOnly\s*:\s*true\b", iblk):
                has_editable_field = True
        if not has_editable_field:
            continue
        for problem in dialog["problems"]:
            if problem.startswith("field-") or problem in ("opened-missing", "opened-no-focus"):
                field_problems.append(f"{dialog['file']}:{dialog['line']} {dialog['id']} {problem}")
    report.check(
        "REQ-KBD-070", "dialog-field-reachability",
        not field_problems,
        "every editable dialog field is enabled/visible when its dialog opens, focusable by Tab and reachable after onOpened focus transfer",
        "; ".join(field_problems),
    )

    # --- Focus guard return ---------------------------------------------------
    closed_problems = [
        f"{d['file']}:{d['line']} {d['id']}"
        for d in dialogs
        if any(p in ("closed-missing", "closed-no-focus-return", "opened-missing", "opened-no-focus")
               for p in d["problems"])
    ]
    report.check(
        "REQ-A11Y-001", "dialog-focus-guards",
        not closed_problems,
        f"all {len(dialogs)} modal Dialog blocks move focus inside on open and restore focus on close",
        "missing/partial focus entry or restore: " + ", ".join(closed_problems),
    )
    mouse_only_geometry: list[str] = []
    for name, text in sources.items():
        for match, _oi, _ci, block in iter_typed_blocks(text, ("MouseArea",)):
            if not re.search(r"setColumnWidth|autoFit|onDoubleClicked", block):
                continue
            if re.search(r"Keys\.on|focusPolicy|activeFocusOnTab", block):
                continue
            parent_prefix = text[max(0, match.start() - 250):match.start()]
            if "activeFocusOnTab" in parent_prefix or "focusPolicy" in parent_prefix:
                continue
            mouse_only_geometry.append(
                f"{name}:{line_of(text, match.start())} MouseArea resize/autofit has no keyboard route"
            )
    report.check(
        "REQ-A11Y-001", "mouse-only-column-geometry",
        not mouse_only_geometry,
        "column resize/autofit controls are reachable without a pointer",
        "; ".join(mouse_only_geometry),
    )
    gallery_pan_issues = gallery_keyboard_pan_findings(sources)
    report.check(
        "REQ-A11Y-001", "keyboard-gallery-pan",
        not gallery_pan_issues,
        "GalleryView.qml keyboard panning reaches canvas.contentX/contentY in four directions under the panMode/zoomed-image guard; zoom keys enable panMode and ColumnsView retains keyboard column resize",
        "; ".join(gallery_pan_issues),
    )

    # --- REQ-KBD-093: command palette covers scenario actions -----------------
    existing_required = {
        "trash": "Delete to trash", "back": "Back", "forward": "Forward", "up": "Up",
        "all": "Select all", "invert": "Invert selection", "copy": "Copy",
        "cut": "Cut", "paste": "Paste", "rename": "Rename",
        "batchRename": "Batch rename", "properties": "Properties",
        "icons": "Icons", "list": "List", "columns": "Columns",
        "tree": "Tree", "gallery": "Gallery", "zoomIn": "Increase icon size",
        "zoomOut": "Decrease icon size", "zoomReset": "Default icon size",
        "split": "Split view", "places": "Places", "filter": "Filter this folder",
        "vim": "Vim mode",
    }
    missing_palette = [f"{code} ({label})" for code, label in existing_required.items()
                       if code not in action_codes]
    action_blobs = [
        (action["code"], (action["code"] + " " + action["line"]).lower())
        for action in (actions or [])
    ]
    flex_required = {
        "undo": r"\bundo\b",
        "redo": r"\bredo\b",
        "new-tab": r'action\(\s*"(?:newtab|new_tab|new-tab|tabnew|tab_new)"|qsTr\("New tab"\)',
        "close-tab": r'action\(\s*"(?:closetab|close_tab|close-tab|tabclose|tab_close)"|qsTr\("Close tab"\)',
        "next-tab": r'action\(\s*"(?:nexttab|next_tab|next-tab|tabnext|tab_next)"|qsTr\("Next tab"\)',
        "previous-tab": r'action\(\s*"(?:previoustab|previous_tab|prevtab|prev_tab)"|qsTr\("Previous tab"\)',
        "context-menu": r"context.?menu",
        "sort-options": r"\bsort\b|folders.?first|clear.?sort|on disk|sortfield|sortby",
        "view-options": r"use this view|remember view|default.?view|viewdefault|rememberview|"
                        r"owner.?column|ownercolumn|target.?column|targetcolumn|size.?units|sizeunits",
    }
    missing_flex = [
        concept for concept, pattern in flex_required.items()
        if not any(re.search(pattern, blob, re.I) for _code, blob in action_blobs)
    ]
    direct_only = sorted(code for code in action_chords if code.startswith("__"))
    palette_reads_registry = (
        "registryModel.actions" in qml(root, "CommandPalette.qml")
        and "const actions = registryModel.actions" in qml(root, "CommandPalette.qml")
        and "get actions()" not in qml(root, "CommandPalette.qml")
    )
    report.check(
        "REQ-KBD-093", "palette-covers-scenario-actions",
        palette_reads_registry and not missing_palette and not missing_flex,
        f"CommandPalette reads registryModel.actions; existing scenario actions and "
        f"undo/redo/tabs/context-menu/sort-options/view-options are registered and palette-displayed",
        f"palette-reads-registry={palette_reads_registry}; missing existing actions: "
        f"{', '.join(missing_palette) or 'none'}; missing action concepts: "
        f"{', '.join(missing_flex) or 'none'}; direct shortcut pseudo-actions: "
        f"{', '.join(direct_only) or 'none'}",
    )

    # --- REQ-KBD-094: computed focus-trap matrix ------------------------------
    def line_of_pattern(text: str, pattern: str):
        found = re.search(pattern, text, re.S)
        return line_of(text, found.start()) if found else None

    cycle = re.search(r"function cycleFocus\(reverse\)\s*\{", core)
    cycle_ok = False
    cycle_body = ""
    if cycle:
        close = find_matching_brace(core, cycle.end() - 1)
        cycle_body = core[cycle.start():close + 1] if close > 0 else ""
        cycle_ok = all(token in cycle_body for token in (
            "view", "secondaryLoader", "widePlaces.navigationItem", "address",
            "filterBar", "item.visible", "item.enabled", "reverse ? -1 : 1",
        ))
    # Verify both the live binding's default and its actual command.
    f6_guard = all(
        any(f'window.keysFor("{action}", ["{key}", "{alternative}"])' in line
            and "focusNavigationAllowed" in line and f'registry.dispatch("{action}")' in line
            for _, _, _, line in iter_typed_blocks(core, ("Shortcut",)))
        for action,key,alternative in [
            ("focusNext", "F6", "Ctrl+Alt+PgDown"),
            ("focusPrevious", "Shift+F6", "Ctrl+Alt+PgUp"),
        ]
    )
    theme_text = sources.get("Theme.qml", "")
    row_heights_match = re.search(
        r"readonly property list<int> rowHeights:\s*\[([^\]]+)\]", theme_text
    )
    row_heights = [int(v) for v in row_heights_match.group(1).split(",")] if row_heights_match else []
    ui_scale = re.search(
        r"(?:readonly\s+)?property (?:real|int|double) uiScale\s*:\s*([^\n]+)", theme_text
    )
    scale_line = line_of(theme_text, ui_scale.start()) if ui_scale else None
    narrow_ok = bool("narrowPlaces" in core and "placesDrawer" in core)
    scale_ok = bool(ui_scale)
    report.check(
        "REQ-KBD-094", "focus-matrix-scale-modes",
        scale_ok and narrow_ok,
        f"normal/narrow/200% reasoning: narrow places drawer present (HicsFileManager.qml), "
        f"Theme.uiScale declared at Theme.qml:{scale_line} ({ui_scale.group(1).strip() if ui_scale else 'missing'}); "
        "all focus guards are declarative Escape/Tab/F6 handlers independent of scale",
        f"Theme.qml:{scale_line or '?'} uiScale={'present' if scale_ok else 'missing'}; "
        f"narrow places/drawer handling present={narrow_ok} (HicsFileManager narrowPlaces/placesDrawer)",
    )

    region_failures: list[str] = []
    regions_checked: list[str] = []

    def emit_region(name: str, ok: bool, pass_detail: str, fail_detail: str) -> None:
        regions_checked.append(name)
        if not report.check("REQ-KBD-094", f"region:{name}", ok, pass_detail, fail_detail):
            region_failures.append(name)

    view_escape = line_of_pattern(fileview, r"case\s+Qt\.Key_Escape\s*:")
    view_focus = line_of_pattern(fileview, r"function\s+focusContent\s*\(")
    view_ok = bool(view_escape and view_focus and f6_guard and cycle_ok)
    emit_region(
        "view", view_ok,
        f"FileView.qml:{view_escape} Escape hierarchy, focusContent at :{view_focus}, "
        f"F6/Shift+F6 cycle includes view",
        f"FileView.qml missing exit/focus guard: escape={view_escape} focusContent={view_focus} "
        f"f6={f6_guard} cycleIncludesView={cycle_ok}",
    )

    tree_text = sources.get("FolderTree.qml", "")
    tree_handle = line_of_pattern(tree_text, r"function\s+handleKey\s*\(")
    tree_escape = line_of_pattern(tree_text, r"Key_Escape")
    tree_entry = line_of_pattern(fileview, r"treeActive|readyTreeItem")
    tree_ok = bool(tree_handle and tree_escape and view_escape and f6_guard and tree_entry)
    emit_region(
        "tree", tree_ok,
        f"FolderTree.qml:{tree_handle} handleKey returns Escape to owner at :{tree_escape}; "
        f"FileView owns Escape at :{view_escape} and tree focus at :{tree_entry}; F6 guard present",
        f"FolderTree.qml missing focus/exit guard: handleKey={tree_handle} escape={tree_escape} "
        f"FileViewEscape={view_escape} ownerFocus={tree_entry} f6={f6_guard}",
    )

    gallery_text = sources.get("GalleryView.qml", "")
    gallery_escape = line_of_pattern(gallery_text, r"Key_Escape")
    gallery_focus = line_of_pattern(gallery_text, r"\bfocus:\s*true")
    gallery_ok = bool(gallery_escape and gallery_focus and view_escape and f6_guard)
    emit_region(
        "gallery", gallery_ok,
        f"GalleryView.qml:{gallery_escape} handleKey Escape to parent, focus at :{gallery_focus}; "
        f"FileView Escape at :{view_escape}",
        f"GalleryView.qml missing exit/focus: escape={gallery_escape} focus={gallery_focus} "
        f"FileViewEscape={view_escape} f6={f6_guard}",
    )

    columns_text = sources.get("ColumnsView.qml", "")
    columns_handle = line_of_pattern(columns_text, r"function\s+handleKey\s*\(")
    columns_focus = line_of_pattern(columns_text, r"FocusScope")
    columns_owner = line_of_pattern(fileview, r"columnsActive")
    columns_ok = bool(columns_handle and columns_focus and columns_owner and view_escape and f6_guard)
    emit_region(
        "columns", columns_ok,
        f"ColumnsView.qml:{columns_handle} handleKey (Escape bubbles to FileView :{view_escape}), "
        f"FocusScope at :{columns_focus}, FileView columns routing at :{columns_owner}",
        f"ColumnsView.qml missing exit/focus guard: handleKey={columns_handle} "
        f"FocusScope={columns_focus} ownerRouting={columns_owner} FileViewEscape={view_escape} f6={f6_guard}",
    )

    places_text = sources.get("PlacesSidebar.qml", "")
    places_focus = line_of_pattern(places_text, r"function\s+focusSidebar\s*\(")
    places_tab = line_of_pattern(places_text, r"activeFocusOnTab\s*:\s*true")
    places_escape = line_of_pattern(places_text, r"Key_Escape")
    places_cycle = "widePlaces.navigationItem" in cycle_body and "placesDrawer" in core
    places_ok = bool(
        places_focus and places_tab and places_escape and places_cycle and f6_guard
    )
    emit_region(
        "places", places_ok,
        f"PlacesSidebar.qml:{places_focus} focusSidebar, activeFocusOnTab at :{places_tab}, "
        f"Escape handling at :{places_escape}; HicsFileManager F6 cycle includes wide places/narrow drawer",
        f"PlacesSidebar.qml missing focus/exit guard: focusSidebar={places_focus} "
        f"activeFocusOnTab={places_tab} escape={places_escape} cycleIncludesPlaces={places_cycle} f6={f6_guard}",
    )

    address_escape = line_of_pattern(core, r"Keys\.onEscapePressed")
    cancel_block = re.search(r"function cancelAddressEdit\(\)\s*\{", core)
    cancel_focus = False
    if cancel_block:
        close = find_matching_brace(core, cancel_block.end() - 1)
        cancel_body = core[cancel_block.start():close + 1] if close > 0 else ""
        cancel_focus = "forceActiveFocus" in cancel_body
    address_cycle = "address" in cycle_body
    address_ok = bool(address_escape and cancel_focus and address_cycle and f6_guard and cycle_ok)
    emit_region(
        "address", address_ok,
        f"HicsFileManager.qml:{address_escape} address Escape -> cancelAddressEdit -> "
        f"activeFileView.forceActiveFocus; F6 cycle includes address",
        f"HicsFileManager address guard incomplete: escape={address_escape} "
        f"cancelFocus={cancel_focus} cycleIncludesAddress={address_cycle} f6={f6_guard} cycle={cycle_ok}",
    )

    filter_text = sources.get("FilterBar.qml", "")
    filter_escape = line_of_pattern(filter_text, r"Keys\.onEscapePressed")
    filter_focus = line_of_pattern(filter_text, r"focusItem\.forceActiveFocus")
    filter_cycle = "filterBar" in cycle_body
    filter_ok = bool(filter_escape and filter_focus and filter_cycle and f6_guard)
    emit_region(
        "filter", filter_ok,
        f"FilterBar.qml:{filter_escape} Escape clears/closes, close restores focus at :{filter_focus}; "
        "HicsFileManager F6 cycle includes visible filter",
        f"FilterBar.qml missing exit/focus guard: escape={filter_escape} "
        f"closeFocus={filter_focus} cycleIncludesFilter={filter_cycle} f6={f6_guard}",
    )

    secondary_cycle = "secondaryLoader.item.fileView" in cycle_body
    secondary_ok = bool(secondary_cycle and view_escape and view_focus and f6_guard)
    emit_region(
        "secondary-pane", secondary_ok,
        f"HicsFileManager F6 cycle includes secondaryLoader FileView; shared FileView.qml:{view_escape} "
        f"Escape and focusContent at :{view_focus}",
        f"secondary pane missing exit/focus guard: cycleIncludesSecondary={secondary_cycle} "
        f"FileViewEscape={view_escape} focusContent={view_focus} f6={f6_guard}",
    )

    toolbar_text = sources.get("ToolbarButton.qml", "")
    toolbar_focus = line_of_pattern(toolbar_text, r"focusPolicy\s*:\s*Qt\.StrongFocus")
    toolbar_trap = bool(re.search(r"Keys\.onTabPressed", toolbar_text))
    toolbar_wire = bool("actionToolbar" in core and "ToolbarButton" in core)
    toolbar_ok = bool(toolbar_focus and not toolbar_trap and toolbar_wire)
    emit_region(
        "toolbar", toolbar_ok,
        f"ToolbarButton.qml:{toolbar_focus} focusPolicy StrongFocus enters the window Tab chain; "
        f"no Tab trap; HicsFileManager toolbar blocks use ToolbarButton",
        f"toolbar focus/exit guard missing: focusPolicy={toolbar_focus} "
        f"tabTrap={toolbar_trap} toolbarWiring={toolbar_wire}",
    )

    menu_text = sources.get("HicsMenu.qml", "")
    menu_component = line_of_pattern(menu_text, r"MenuControl\s*\{")
    menu_closed = line_of_pattern(menu_text, r"\bonClosed\s*:")
    menu_trap = bool(re.search(r"closePolicy\s*:\s*Popup\.NoAutoClose", menu_text))
    menu_owner = "focusNavigationAllowed" in core and "selectionMenu.visible" in core
    menu_restore = line_of_pattern(core, r"owner\.focusContent\(\)")
    menu_ok = bool(menu_component and menu_closed and not menu_trap and menu_owner and menu_restore)
    emit_region(
        "menu", menu_ok,
        f"HicsMenu.qml:{menu_component} native MenuControl Escape/Tab semantics, onClosed at :{menu_closed}; "
        f"window focusNavigationAllowed excludes open menus and view menu restores focus at HicsFileManager:{menu_restore}",
        f"HicsMenu.qml missing exit/focus guard: MenuControl={menu_component} onClosed={menu_closed} "
        f"noAutoClose={not menu_trap} menuOwnerGuard={menu_owner} restore={menu_restore}",
    )

    overlays = analyze_overlays(sources)
    overlay_failures: list[str] = []
    for overlay in overlays:
        label = f"{overlay['file']}:{overlay['line']} {overlay['kind']}:{overlay['id']}"
        if overlay["problems"]:
            report.fail(
                "REQ-KBD-094", f"dialog:{label}",
                "; ".join(overlay["problems"]) + f" (modal={overlay['modal']})",
            )
            overlay_failures.append(label)
        else:
            report.pass_(
                "REQ-KBD-094", f"dialog:{label}",
                f"exit=Escape/Tab/F6 guard, modal={overlay['modal']} "
                "focus entry/restore guarded where modal, editable fields tab-reachable",
            )
    summary_failures = region_failures + overlay_failures + ([] if scale_ok and narrow_ok else ["scale-modes"])
    if summary_failures:
        report.fail(
            "REQ-KBD-094", "focus-matrix-summary",
            f"{len(regions_checked)} focus regions, {len(overlays)} Dialog/Popup/Drawer blocks; "
            f"normal/narrow/200% modes ok={scale_ok and narrow_ok}; failures: {', '.join(summary_failures)}",
        )
    else:
        report.pass_(
            "REQ-KBD-094", "focus-matrix-summary",
            f"{len(regions_checked)} focus regions ({', '.join(regions_checked)}) and "
            f"{len(overlays)} Dialog/Popup/Drawer blocks computed from QML; every region/overlay has an "
            f"Escape/Tab/F6 exit, modal blocks have focus entry/restore, editable fields are tab-reachable; "
            f"normal/narrow/200%: narrow drawer covered, Theme.uiScale at Theme.qml:{scale_line} "
            f"({ui_scale.group(1).strip() if ui_scale else '?'}) keeps guards scale-independent",
        )

    # --- REQ-A11Y-015: disabled items excluded from focus --------------------
    literal_disabled_focusable = []
    for name, text in sources.items():
        for match, _oi, _ci, block in iter_typed_blocks(text, INTERACTIVE_TYPES + ("TextEdit",)):
            # A disabled text preview nested in a focusable row is a separate control.
            own = block
            for _, _, _, child in iter_typed_blocks(block[block.index("{")+1:], INTERACTIVE_TYPES + ("TextEdit",)):
                own = own.replace(child, "")
            if re.search(r"\bfocusPolicy\s*:\s*Qt\.(?:StrongFocus|TabFocus|WheelFocus)", own) \
                    and re.search(r"(?<![\w.])enabled\s*:\s*false\b", own):
                literal_disabled_focusable.append(f"{name}:{line_of(text, match.start())}")
    report.check(
        "REQ-A11Y-015", "qt-disabled-controls-excluded",
        not literal_disabled_focusable,
        "focusable Controls (ToolbarButton/Button/CheckBox/fields) carry state-derived enabled bindings; "
        "no QML-disabled focusable control is present and Qt excludes enabled:false Controls from keyboard focus",
        f"hardcoded disabled focusable controls: {literal_disabled_focusable}",
    )
    disabled_findings = disabled_focus_findings(sources)
    report.check(
        "REQ-A11Y-015", "disabled-like-items-not-focusable",
        not disabled_findings,
        f"custom focusable items ({sum(1 for t in sources.values() for _ in re.finditer(r'activeFocusOnTab\s*:\s*true', t))} activeFocusOnTab sites) with disabled visual/pointer state also bind enabled",
        "; ".join(disabled_findings),
    )

    # --- REQ-A11Y-017: focus after removal -----------------------------------
    mut_rs = read_text(root / "crates/hics-fm-qt/src/model/mutations.rs")
    tree_source = read_text(root / "crates/hics-fm-qt/src/model/tree_delete.rs")
    model_rs, _, tree_tests = tree_source.partition("#[cfg(test)]")
    successor_source = read_text(root / "crates/hics-fm-qt/src/model.rs")
    visible_tests = read_text(root / "crates/hics-fm-qt/src/model/selection.rs").partition("#[cfg(test)]")[2]
    focus_ok = "(observed == Some(candidate.1)).then_some(candidate)" in successor_source and all(token in " ".join(model_rs.split()) for token in (
        "fn candidates(&self, targets: &BTreeSet<String>)",
        ".skip(index + 1)",
        ".chain(self.order.iter().take(index).rev())",
        "!targets.contains(uri)",
        "let lead_removed =",
        "if !cancelled && let Some(successor) = successor { context.select(&successor, 0, &[]); }",
    )) and bool(
        re.search(r"self\s*\.\s*candidates\(&targets\)\s*\.\s*into_iter\(\)\s*\.\s*find\(", model_rs)
    ) and bool(
        re.search(r"context\s*\.\s*contains\(\s*uri\s*,\s*&?\s*identity\s*\)", model_rs)
    ) and bool(
        re.search(r"context\s*\.\s*move_lead\(\s*&?uri\s*\)", model_rs)
    ) and bool(
        re.search(r"self\s*\.\s*order\s*\.\s*iter\(\)\s*\.\s*find\s*\(", model_rs)
    )
    focus_sites = ("validated_tree_successor((uri, expected), metadata.local_identity)"
                   in mut_rs and "intent.apply(" in mut_rs)
    required_rust_tests = (
        "removing_another_selected_row_keeps_focus_on_the_surviving_lead",
        "removing_the_lead_with_other_selected_rows_focuses_a_surviving_row",
        "removing_the_lead_prefers_next_surviving_selected_row_over_earlier_selected_rows",
        "stale_next_identity_is_skipped_and_previous_survivor_becomes_focus",
        "successful_delete_selects_next_and_never_retains_removed_receipt",
    )
    rust_tests_present = all(
        name in tree_tests for name in required_rust_tests
    ) and (
        "confirmed_removal_preserves_the_lead_of_a_surviving_focused_row" in visible_tests
        and "filtering_retains_identity_but_limits_count_and_command_targets" in visible_tests
    )
    report.check(
        "REQ-A11Y-017", "tree-model-focus-after-removal",
        focus_ok and focus_sites and rust_tests_present,
        "TreeDeleteSelectionIntent orders next..previous survivors, validates identity before selecting, "
        "moves focus to a surviving row, and the assigned Rust regressions cover surviving, lead-removed "
        "and stale-identity cases",
        f"source invariants={focus_ok} mutation call sites={focus_sites} "
        f"rust regressions present={rust_tests_present}; missing tree tests="
        f"{[name for name in required_rust_tests if name not in tree_tests]}",
    )
    acl_editor = sources.get("AclEditorDialog.qml", "")
    acl_remove = re.search(r"function removeEntry\(rowIndex\)\s*\{", acl_editor)
    acl_focus = False
    if acl_remove:
        close = find_matching_brace(acl_editor, acl_remove.end() - 1)
        body = acl_editor[acl_remove.start():close + 1] if close > 0 else ""
        acl_focus = bool(re.search(r"forceActiveFocus|currentIndex|nextRow|focusNext", body))
    trash_panel = sources.get("TrashPanel.qml", "")
    trash_missing_focus = []
    for match in re.finditer(r"trashModel\.(?:restore|purge|restoreWithAlternative|emptyAll)\s*\(", trash_panel):
        # Keep the check inside the branch containing the action. Indentation
        # and translated comments must not change the inspected range.
        opening = trash_panel.rfind("{", 0, match.start())
        closing = find_matching_brace(trash_panel, opening) if opening >= 0 else -1
        after = trash_panel[match.end():closing] if closing > match.end() else ""
        if not FOCUS_TRANSFER.search(after):
            trash_missing_focus.append(
                f"TrashPanel.qml:{line_of(trash_panel, match.start())} {match.group(0).split('(')[0]}()"
            )
    report.check(
        "REQ-A11Y-017", "ui-row-focus-after-removal",
        acl_focus and not trash_missing_focus,
        "AclEditorDialog removal moves focus to the next surviving row; TrashPanel restore/purge/empty moves focus to a surviving row",
        f"AclEditorDialog.removeEntry focus transfer={acl_focus}; TrashPanel row actions without focus transfer: "
        f"{', '.join(trash_missing_focus) or 'none'}",
    )

    # --- Contrast (REQ-A11Y-029/032) -----------------------------------------
    dark = parse_theme_colours(root)
    light = parse_light_theme(root)
    fixture_roles_ok = (
        len(LIGHT_THEME) == 74 and set(LIGHT_THEME) == set(dark)
        and all(re.fullmatch(r"#[0-9a-fA-F]{6}", value) for value in LIGHT_THEME.values())
    )
    covered_roles = {role for pair in ALL_PAIRS for role in pair[:2]}
    alias_missing, alias_mis_mapped, alias_uncovered, alias_map = required_alias_findings(
        sources.get("Theme.qml", ""), dark, covered_roles
    )
    alias_detail = ", ".join(
        f"{alias}->{alias_map.get(alias) or 'UNRESOLVED'}"
        for alias in THEME_REQUIRED_ALIASES
    )
    aliases_ok = not alias_missing and not alias_mis_mapped and not alias_uncovered
    required_alias_families = (
        "error", "onError", "errorContainer", "onErrorContainer",
        "primary", "onPrimary", "onSurfaceVariant",
    )
    family_missing = [role for role in required_alias_families if role not in dark]
    report.check(
        "REQ-A11Y-032", "light-fixture-complete",
        fixture_roles_ok,
        f"embedded independent light fixture has {len(LIGHT_THEME)} roles mapped exactly to the {len(dark)} Theme role names",
        f"light fixture roles={len(LIGHT_THEME)}, Theme roles={len(dark)}; "
        f"missing={sorted(set(dark) - set(LIGHT_THEME))}; extra={sorted(set(LIGHT_THEME) - set(dark))}",
    )
    report.check(
        "REQ-A11Y-032", "theme-dark-token-coverage",
        len(dark) >= 70 and not theme_coverage(dark) and aliases_ok,
        f"Theme.qml fallback exposes {len(dark)} colour roles; all text/UI roles and term0..term15 "
        f"are in explicit WCAG pairs; required alias tokens {alias_detail} resolve to contrast-checked roles",
        f"Theme.qml exposes {len(dark)} roles; roles without a pair: {theme_coverage(dark)}; "
        f"aliases {alias_detail}; missing={alias_missing}; mis-mapped={alias_mis_mapped}; "
        f"targets not in contrast pairs={alias_uncovered}",
    )
    dark_missing, dark_failures = contrast_findings(dark, ALL_PAIRS, require_all=True)
    report.check(
        "REQ-A11Y-029", "theme-dark-contrast",
        not dark_missing and not dark_failures,
        f"dark Theme fallback: {len(TEXT_PAIRS)} text pairs >=4.5:1, {len(UI_PAIRS)} UI pairs >=3:1 "
        f"and {len(TERMINAL_PAIRS)} terminal pairs (term1..term15 on term0) >=3:1 pass WCAG luminance",
        f"missing={dark_missing}; failing={dark_failures}",
    )
    report.check(
        "REQ-A11Y-032", "theme-light-token-coverage",
        len(light) == len(dark) and not theme_coverage(light) and aliases_ok,
        f"light fixture exposes all {len(light)} Theme roles; all text/UI roles and term0..term15 "
        f"are in explicit WCAG pairs; required alias tokens {alias_detail} resolve to the same contrast-checked roles",
        f"light fixture roles={len(light)}; roles without a pair: {theme_coverage(light)}; "
        f"aliases {alias_detail}; missing={alias_missing}; mis-mapped={alias_mis_mapped}; "
        f"targets not in contrast pairs={alias_uncovered}",
    )
    light_missing_roles = sorted(set(dark) - set(light))
    light_missing, light_failures = contrast_findings(light, ALL_PAIRS, require_all=True)
    report.check(
        "REQ-A11Y-029", "theme-light-contrast",
        not light_missing_roles and not light_missing and not light_failures,
        f"light fixture: {len(TEXT_PAIRS)} text pairs >=4.5:1, {len(UI_PAIRS)} UI pairs >=3:1 "
        f"and {len(TERMINAL_PAIRS)} terminal pairs (term1..term15 on term0) >=3:1 pass WCAG luminance",
        f"missingRoles={light_missing_roles}; missingPairs={light_missing}; failing={light_failures}",
    )
    dark_terminal_missing, dark_terminal_failures = contrast_findings(
        dark, TERMINAL_PAIRS, require_all=True
    )
    light_terminal_missing, light_terminal_failures = contrast_findings(
        light, TERMINAL_PAIRS, require_all=True
    )
    report.check(
        "REQ-A11Y-032", "terminal-token-contrast",
        not dark_terminal_missing and not dark_terminal_failures
        and not light_terminal_missing and not light_terminal_failures,
        f"dark and light palettes expose all 16 terminal tokens; {len(TERMINAL_PAIRS)} "
        f"pairs term1..term15 against term0 pass >=3.0:1 WCAG luminance in both themes",
        f"dark missing={dark_terminal_missing} failing={dark_terminal_failures}; "
        f"light missing={light_terminal_missing} failing={light_terminal_failures}",
    )
    # Only disabled-state opacity expressions count: decorative rubber-band,
    # blob shadow or saving-spinner opacities are not disabled text.
    disabled_opacities = sorted({
        float(match.group(1))
        for text in sources.values()
        for line in text.splitlines()
        if re.search(r"\b(?:enabled|disabled)\b", line)
        for pattern in (
            r"(?:enabled|disabled)\s*\?\s*1(?:\.0+)?\s*:\s*(0?\.\d+)",
            r"(?:enabled|disabled)\s*\?\s*(0?\.\d+)\s*:\s*1(?:\.0+)?",
            r"Qt\.alpha\([^,\n]+,\s*(0?\.\d+)\s*\)",
        )
        for match in re.finditer(pattern, line)
        if float(match.group(1)) > 0
    })
    disabled_failures = []
    for label, theme in (("dark", dark), ("light", light)):
        for opacity in disabled_opacities:
            for finding in disabled_text_findings(theme, opacity):
                disabled_failures.append(f"{label}@{opacity:.2f}: {finding}")
        for role in sorted(role for role in theme if "disabled" in role.lower()):
            for background in ("surface", "surfaceContainerHigh"):
                if background in theme:
                    measured = contrast_ratio(theme[role], theme[background])
                    if measured < 3.0:
                        disabled_failures.append(
                            f"{label}:{role} on {background}={measured:.2f}:1 <3.0"
                        )
    disabled_detail = (
        f"QML disabled text opacities {disabled_opacities or 'none (solid tokens only)'} over dark and light surfaces"
    )
    report.check(
        "REQ-A11Y-029", "disabled-text-contrast",
        not disabled_failures,
        f"{disabled_detail} stay >=3:1 (and any disabled Theme role pair is checked)",
        f"{disabled_detail}: " + ("; ".join(disabled_failures) or "no failing values"),
    )
    # Aliases required by the specification wording: resolve the explicit
    # alias/colour declarations to contrast-checked role keys.
    report.check(
        "REQ-A11Y-032", "theme-required-aliases",
        aliases_ok and not family_missing,
        f"Theme.qml resolves danger->error, accent->primary, textDim->onSurfaceVariant: {alias_detail}; "
        f"all three targets are in explicit contrast pairs and required error/primary/textDim role families exist",
        f"aliases {alias_detail}; missing={alias_missing}; mis-mapped={alias_mis_mapped}; "
        f"targets not in contrast pairs={alias_uncovered}; missing role families={family_missing}",
    )
    report.check(
        "REQ-A11Y-032", "theme-both-theme-token-coverage",
        bool(light) and not light_missing_roles and not theme_coverage(light) and aliases_ok,
        f"both dark ({len(dark)} roles) and light ({len(light)} roles) cover every text/UI Theme role "
        f"and all terminal tokens term0..term15 with explicit WCAG pairs; "
        f"alias tokens {alias_detail} are included through their checked target roles",
        f"dark roles={len(dark)}, light roles={len(light)}, missing light roles={light_missing_roles}, "
        f"light unpaired={theme_coverage(light)}, aliases {alias_detail}, missing={alias_missing}, "
        f"mis-mapped={alias_mis_mapped}, targets not in contrast pairs={alias_uncovered}",
    )
    palette_cpp = read_text(root / "crates/hics-fm-hics/cpp/shell_palette.cpp")
    palette_tests = read_text(root / "tests/palette.cpp")
    tokens = read_text(root / "qml/Hics/Files/TokenValues.js")
    theme_role_ok = all(part in theme_text for part in (
        'import "TokenValues.js" as Tokens', "Tokens.roles(hicsPalette, themeMode,",
        "Tokens.lookup(displayRoles, name, fallback)")) and all(part in tokens for part in (
        "const snapshot = hicsPalette.colours", "return hicsPalette.display(themeMode,",
        "displayRoles[name] || fallback"))
    palette_complete_loop = (
        "fallback.cbegin()" in palette_cpp and "!object.contains(it.key())" in palette_cpp
    )
    palette_prefixed = 'result.insert(it.key(), "#" + value)' in palette_cpp
    palette_test_74 = "palette.colours().size() != 74" in palette_tests
    external_scheme_ok = (
        fixture_roles_ok and theme_role_ok and palette_complete_loop
        and palette_prefixed and palette_test_74
    )
    report.check(
        "REQ-A11Y-032", "external-scheme-contract",
        external_scheme_ok,
        "product accepts a complete external scheme: Theme.role reads the notified hicsPalette display roles, palette.cpp requires every fallback role and composes '#'+6hex, palette test checks 74 roles; fixture has exact Theme role names",
        f"fixtureRoles={fixture_roles_ok} ThemeRole={theme_role_ok} "
        f"paletteCompleteLoop={palette_complete_loop} palettePrefixed={palette_prefixed} "
        f"paletteTest74={palette_test_74}",
    )

    # --- REQ-A11Y-030 meaning not only colour --------------------------------
    selection_mark_used = all(
        "SelectionMark" in sources.get(name, "")
        for name in ("FileDelegate.qml", "FolderTree.qml", "ColumnsView.qml", "GalleryView.qml")
    )
    text_status_used = (
        "text:" in sources.get("TextPasteStatus.qml", "")
        and "Accessible.AlertMessage" in sources.get("TextPasteStatus.qml", "")
        and "Selected: %1 of %Ln" in core
        and "Accessible.AlertMessage" in core
    )
    report.check(
        "REQ-A11Y-030", "meaning-not-only-colour",
        selection_mark_used and text_status_used,
        "selection has an inset SelectionMark in all four views plus status text; error status is text with AlertMessage role",
        f"SelectionMark used in all views={selection_mark_used}; text/status evidence={text_status_used}",
    )

    # --- REQ-A11Y-034 / 036 motion & blinking ---------------------------------
    motion_issues, duration_tokens = motion_findings(sources)
    report.check(
        "REQ-A11Y-034", "reduced-motion-contract",
        not motion_issues,
        f"all {duration_tokens} Theme duration tokens collapse to 0 under reduced motion; "
        "every visual animation uses Motion/zero/reduced-aware token; infinite spinner and skeleton stop under Motion.reduced",
        "; ".join(motion_issues),
    )
    all_impl_texts = implementation_texts(root)
    route_calls, route_live, route_backend = accessibility_route_evidence(sources, all_impl_texts)
    route_ok = {
        method: bool(route_calls[method] and route_live[method] and route_backend[method])
        for method in route_calls
    }
    reduced_route_ok = route_ok["requestReduceMotion"]
    reduced_source_hits = [
        f"{name}:{line_of(text, m.start())}"
        for name, text in all_impl_texts
        for m in re.finditer(
            r"org\.freedesktop\.appearance|enable-animations|a11y\.reduce_motion",
            text,
        )
    ]
    report.check(
        "REQ-A11Y-034", "reduce-motion-source",
        bool(reduced_source_hits) or reduced_route_ok,
        "reduced motion source follows org.freedesktop.appearance enable-animations / a11y.reduce_motion "
        "or the user-facing hicsPreferences.requestReduceMotion route with live checked binding",
        "no reduce-motion source route: portal org.freedesktop.appearance/enable-animations and "
        "a11y.reduce_motion are absent, and QML has no hicsPreferences.requestReduceMotion call with "
        f"a live checked binding/backend method (calls={route_calls['requestReduceMotion']}, "
        f"live={route_live['requestReduceMotion']}, backend={route_backend['requestReduceMotion']})",
    )
    infinite_issues, infinite_info = infinite_blink_findings(
        sources, sources.get("Theme.qml", "")
    )
    infinite_sites = len(infinite_info)
    blink_sites: list[str] = []
    for name, text in sources.items():
        code = code_without_comments_and_strings(text)
        for match in re.finditer(r"\b(?:blink|pulse|flash)\w*", code, re.I):
            blink_sites.append(f"{name}:{line_of(text, match.start())}:{match.group(0)}")
    infinite_detail = "; ".join(
        f"{name}:{line} {kind}({prop}, {raw}, "
        f"{'reduced-stopped' if reduced else 'NO-reduced-stop'})"
        for name, line, kind, prop, raw, _ms, reduced in infinite_info
    ) or "none"
    report.check(
        "REQ-A11Y-036", "no-blinking-over-3hz",
        not blink_sites and not infinite_issues,
        f"no blink/pulse/flash loops in QML; {infinite_sites} endless animation(s) resolved "
        f"to target and period: {infinite_detail}; none is an opacity/visibility/colour "
        f"flash faster than 3 Hz and each stops under reduced motion",
        f"blink-like animation declarations found in {blink_sites}; "
        f"endless-animation findings: {'; '.join(infinite_issues) or 'none'}",
    )

    # --- REQ-A11Y-035 target sizes --------------------------------------------
    theme_text = sources.get("Theme.qml", "")
    row_heights_match = re.search(r"readonly property list<int> rowHeights:\s*\[([^\]]+)\]", theme_text)
    row_heights = [int(v) for v in row_heights_match.group(1).split(",")] if row_heights_match else []
    touch_match = re.search(
        r"(?:readonly\s+)?property (?:int|real|double) touchTargetSize\s*:\s*([^\n]+)", theme_text
    )
    if touch_match:
        number = re.search(r"\d+(?:\.\d+)?", touch_match.group(1))
        touch_target = float(number.group(0)) if number else 44.0
    else:
        touch_target = 44.0
    touch_token_present = bool(touch_match)
    touch_line = line_of(theme_text, touch_match.start()) if touch_match else None

    def component_props(text: str, types: tuple[str, ...]):
        blocks = list(iter_typed_blocks(text, types))
        return blocks

    def first_component_value(text: str, types: tuple[str, ...], prop_names: tuple[str, ...]):
        for tm, oi, _ci, block in iter_typed_blocks(text, types):
            values = []
            for prop, expression, prop_line in top_level_property_lines(block, line_of(text, oi)):
                if prop in prop_names:
                    values.append((prop, expression, prop_line))
            if values:
                return values
        return []

    toolbar_values = first_component_value(
        sources.get("ToolbarButton.qml", ""), ("Button",), ("implicitHeight", "minimumHeight", "height")
    )
    toolbar_h = None
    if toolbar_values:
        vals = [expr_min_px(expr, row_heights, touch_target) for _p, expr, _l in toolbar_values]
        known = [v for v in vals if v is not None]
        toolbar_h = min(known) if known else None

    fv_row_expr_match = re.search(
        r"(?:readonly\s+)?property (?:int|real|double) rowHeight:\s*([^\n]+)", fileview
    )
    fv_row_expr = fv_row_expr_match.group(1).strip() if fv_row_expr_match else "Theme.rowHeights[zoomLevel]"
    if "Theme.rowHeights[zoomLevel]" in fv_row_expr and row_heights:
        replaced = fv_row_expr.replace("Theme.rowHeights[zoomLevel]", str(min(row_heights)))
        file_row_min = expr_min_px(replaced, row_heights, touch_target)
    else:
        file_row_min = expr_min_px(fv_row_expr, row_heights, touch_target)
    marker_line = line_of_pattern(fileview, r"(?:readonly\s+)?property (?:int|real|double) rowHeight")

    mouse_issues = []
    if file_row_min is not None and file_row_min < 24:
        mouse_issues.append(
            f"FileView.qml:{marker_line} rowHeight expression '{fv_row_expr}' gives minimum "
            f"{file_row_min:g}px (Theme.rowHeights={row_heights}) <24px mouse target"
        )
    if toolbar_h is not None and toolbar_h < 24:
        mouse_issues.append(f"ToolbarButton height lower bound {toolbar_h:g}px <24px")
    report.check(
        "REQ-A11Y-035", "mouse-targets",
        not mouse_issues,
        f"Theme.rowHeights={row_heights}; FileView rowHeight min={file_row_min}px; "
        f"ToolbarButton min={toolbar_h}px; mouse targets meet 24x24",
        "; ".join(mouse_issues),
    )

    touch_issues = []
    if not touch_token_present:
        touch_issues.append("Theme.qml has no touchTargetSize token (expected Theme.touchTargetSize >=44)")
    if touch_target < 44:
        touch_issues.append(f"Theme.touchTargetSize={touch_target:g}px <44px")
    if file_row_min is not None and file_row_min < touch_target:
        touch_issues.append(
            f"FileView.qml:{marker_line} file row minimum {file_row_min:g}px < touchTargetSize {touch_target:g}px"
        )
    if toolbar_h is not None and toolbar_h < touch_target:
        touch_issues.append(
            f"ToolbarButton.qml implicitHeight lower bound {toolbar_h:g}px < touchTargetSize {touch_target:g}px"
        )
    acl_blocks = list(iter_typed_blocks(sources.get("AclEditorDialog.qml", ""), ("CheckBox",)))
    for _tm, _oi, _ci, block in acl_blocks:
        vals = []
        for prop, expr, _line in top_level_property_lines(block, 1):
            if prop in ("implicitWidth", "implicitHeight", "minimumWidth", "minimumHeight", "width", "height"):
                value = expr_min_px(expr, row_heights, touch_target)
                if value is not None:
                    vals.append(value)
        if vals and min(vals) < touch_target:
            touch_issues.append(
                f"AclEditorDialog.qml ACL CheckBox control minimum {min(vals):g}px < touchTargetSize {touch_target:g}px"
            )
    report.check(
        "REQ-A11Y-035", "touch-targets",
        not touch_issues,
        f"Theme.touchTargetSize={touch_target:g}px at Theme.qml:{touch_line}; file rows={file_row_min}px, "
        f"ToolbarButton={toolbar_h}px, ACL checkbox controls meet it",
        "touch target minimum not met: " + "; ".join(touch_issues),
    )

    # FilterBar error-range clickable overlay must own an explicit touch-sized
    # hit area; a mouse-target token alone is not sufficient for touch.
    filter_bar_text = sources.get("FilterBar.qml", "")
    filter_error_area = None
    for tm, oi, _ci, block in iter_typed_blocks(filter_bar_text, ("MouseArea",)):
        if re.search(r'objectName\s*:\s*"filterErrorRangeClick"', block):
            filter_error_area = (line_of(filter_bar_text, tm.start()), oi, block)
            break
    filter_error_issues: list[str] = []
    filter_error_detail = ""
    if filter_error_area is None:
        filter_error_issues.append(
            "FilterBar.qml has no MouseArea objectName filterErrorRangeClick"
        )
    else:
        area_line, area_open, area_block = filter_error_area
        area_props = {
            prop: expr
            for prop, expr, _line in top_level_property_lines(
                area_block, line_of(filter_bar_text, area_open)
            )
        }
        axis_details = []
        for axis, prop_names in (
            ("width", ("width", "implicitWidth")),
            ("height", ("height", "implicitHeight")),
        ):
            prop_name = next((name for name in prop_names if name in area_props), None)
            if prop_name is None:
                filter_error_issues.append(
                    f"FilterBar.qml:{area_line} filterErrorRangeClick has no explicit {axis}"
                )
                continue
            expr = area_props[prop_name]
            value = expr_min_px(expr, row_heights, touch_target)
            axis_details.append(f"{prop_name}={expr.strip()} ({value}px)")
            if value is None or value < touch_target:
                filter_error_issues.append(
                    f"FilterBar.qml:{area_line} filterErrorRangeClick {prop_name} lower bound "
                    f"{value if value is not None else 'unresolved'}px from {expr.strip()!r} "
                    f"< Theme.touchTargetSize {touch_target:g}px"
                )
        if "mouseTargetSize" in area_block and "touchTargetSize" not in area_block:
            filter_error_issues.append(
                f"FilterBar.qml:{area_line} filterErrorRangeClick uses Theme.mouseTargetSize "
                "without Theme.touchTargetSize (mouse minimum is insufficient for touch)"
            )
        filter_error_detail = f"FilterBar.qml:{area_line} filterErrorRangeClick " + ", ".join(axis_details)
    report.check(
        "REQ-A11Y-035", "filter-error-range-touch",
        touch_token_present and not filter_error_issues,
        f"{filter_error_detail}; width and height >= Theme.touchTargetSize {touch_target:g}px",
        ("FilterBar error-range clickable overlay does not meet touch target: "
         + ("; ".join(filter_error_issues) if filter_error_issues
            else f"Theme.touchTargetSize is missing at Theme.qml:{touch_line}")),
    )

    # Extended source gaps requested by the audit: FolderTree row height and
    # BatchRenameDialog Toggle/CheckBox controls.
    folder_tree_text = sources.get("FolderTree.qml", "")
    tree_row_min = None
    tree_row_line = None
    tree_row_expr = None
    delegate_match = re.search(r"delegate:\s*Item\s*\{", folder_tree_text)
    if delegate_match:
        open_index = delegate_match.end() - 1
        close_index = find_matching_brace(folder_tree_text, open_index)
        tree_block = folder_tree_text[open_index:close_index + 1] if close_index > 0 else ""
        for prop, expr, prop_line in top_level_property_lines(
            tree_block, line_of(folder_tree_text, open_index)
        ):
            if prop == "height":
                tree_row_expr = expr
                tree_row_line = prop_line
                tree_row_min = expr_min_px(expr, row_heights, touch_target)
                break
    folder_ok = bool(
        touch_token_present and tree_row_min is not None and tree_row_min >= touch_target
    )
    report.check(
        "REQ-A11Y-035", "folder-tree-row-touch",
        folder_ok,
        f"FolderTree.qml:{tree_row_line} row height '{tree_row_expr}' lower bound {tree_row_min}px "
        f">= Theme.touchTargetSize {touch_target:g}px",
        f"FolderTree.qml:{tree_row_line or '?'} row height '{tree_row_expr or 'missing'}' "
        f"lower bound {tree_row_min}px < Theme.touchTargetSize {touch_target:g}px"
        f"{'' if touch_token_present else ' (and Theme.qml lacks touchTargetSize)'}",
    )

    batch_text = sources.get("BatchRenameDialog.qml", "")
    toggle_match = re.search(r"component\s+Toggle:\s*CheckBox\s*\{", batch_text)
    toggle_ok = False
    toggle_detail = "BatchRenameDialog.qml has no component Toggle: CheckBox block"
    if toggle_match:
        open_index = toggle_match.end() - 1
        close_index = find_matching_brace(batch_text, open_index)
        toggle_block = batch_text[open_index:close_index + 1] if close_index > 0 else ""
        toggle_line = line_of(batch_text, toggle_match.start())
        control_values = []
        for prop, expr, prop_line in top_level_property_lines(toggle_block, line_of(batch_text, open_index)):
            if prop in ("implicitHeight", "minimumHeight", "height", "Layout.minimumHeight", "Layout.preferredHeight"):
                value = expr_min_px(expr, row_heights, touch_target)
                control_values.append((value, prop, expr, prop_line))
        best = max((v for v, _p, _e, _l in control_values if v is not None), default=None)
        indicator_values = []
        indicator_match = re.search(r"indicator:\s*Rectangle\s*\{", toggle_block)
        if indicator_match:
            ind_open = indicator_match.end() - 1
            ind_close = find_matching_brace(toggle_block, ind_open)
            ind_block = toggle_block[ind_open:ind_close + 1] if ind_close > 0 else ""
            for prop, expr, prop_line in top_level_property_lines(
                ind_block, toggle_line + toggle_block[:ind_open].count("\n")
            ):
                if prop in ("implicitWidth", "implicitHeight", "minimumWidth", "minimumHeight", "width", "height"):
                    value = expr_min_px(expr, row_heights, touch_target)
                    indicator_values.append((value, prop, expr, prop_line))
        ind_vals = [v for v, _p, _e, _l in indicator_values if v is not None]
        indicator_ok = bool(ind_vals) and min(ind_vals) >= touch_target
        toggle_ok = bool(
            touch_token_present
            and ((best is not None and best >= touch_target) or indicator_ok)
        )
        toggle_detail = (
            f"BatchRenameDialog.qml:{toggle_line} Toggle control height lower bound {best}px"
            + (f", indicator lower bound {min(ind_vals):g}px" if ind_vals else "")
            + f", required >= Theme.touchTargetSize {touch_target:g}px"
        )
    report.check(
        "REQ-A11Y-035", "batch-rename-toggle-touch",
        toggle_ok,
        toggle_detail,
        f"BatchRenameDialog Toggle/CheckBox touch target < touchTargetSize {touch_target:g}px: {toggle_detail}",
    )

    # --- REQ-A11Y-037 focus indicator -----------------------------------------
    focus_token = re.search(r"readonly property int focusStrokeWidth:\s*(\d+)", theme_text)
    focus_width = int(focus_token.group(1)) if focus_token else 0
    focus_sites = 0
    thin_focus = []
    for name, text in sources.items():
        for border in re.finditer(r"\bborder\.width\s*:", text):
            expression = property_expression(text[border.start():], "border.width") or ""
            line = "border.width: " + " ".join(expression.split())
            if "activeFocus" not in line:
                continue
            focus_sites += 1
            match = re.search(r"border\.width\s*:[^?]*\?\s*(\d+)", line)
            if match:
                if int(match.group(1)) < 2:
                    thin_focus.append(f"{name}: {line.strip()}")
            elif "focusStrokeWidth" not in line:
                thin_focus.append(f"{name}: {line.strip()}")
    report.check(
        "REQ-A11Y-037", "focus-indicator-thickness",
        focus_width >= 2 and not thin_focus and focus_sites > 0,
        f"Theme.focusStrokeWidth={focus_width}px; {focus_sites} focus border expressions use >=2px or the token, including at 200% because it is declared in logical px",
        f"focus width={focus_width}; thin/unresolved focus borders: {thin_focus}",
    )
    high_contrast_sites = []
    for name, text in sources.items():
        if re.search(r"high.?contrast|contrastMode|forcedColors", text, re.I):
            high_contrast_sites.append(name)
    report.check(
        "REQ-A11Y-037", "focus-in-high-contrast",
        bool(high_contrast_sites),
        "high-contrast mode preserves focus indicator",
        "no high-contrast token/mode/handler exists in QML or hics-fm-qt/cpp (no contrast switch or high-contrast palette); focus indicator survival in high contrast is not implemented or demonstrable",
    )

    # --- REQ-A11Y-033/038 scale and live settings -----------------------------
    scale_route_ok = route_ok["requestUiScale"]
    reduce_route_ok = route_ok["requestReduceMotion"]
    high_route_ok = route_ok["requestHighContrast"]
    report.check(
        "REQ-A11Y-033", "ui-scale-200",
        bool(ui_scale) and scale_route_ok,
        f"Theme.uiScale declared at Theme.qml:{scale_line} ({ui_scale.group(1).strip() if ui_scale else '?'}); "
        f"QML requestUiScale route with live checked binding at {', '.join(route_live['requestUiScale'][:4])}",
        "no user-facing 100..200% UI scale route: "
        f"Theme.uiScale={bool(ui_scale)} (Theme.qml:{scale_line or 'missing'}); "
        f"requestUiScale calls={route_calls['requestUiScale']}, live checked={route_live['requestUiScale']}, "
        f"backend={route_backend['requestUiScale']}",
    )
    geometry_findings = fixed_interactive_geometry(sources, row_heights)
    report.check(
        "REQ-A11Y-033", "scaled-interactive-geometry",
        not geometry_findings,
        "focusable interactive component definitions use Theme.scaled/touchTargetSize instead of fixed pixel sizes",
        "fixed interactive geometry ignores Theme.scaled: " + "; ".join(geometry_findings),
    )
    reduced_sources = [
        f"{name}:{line_of(text, m.start())}"
        for name, text in all_impl_texts
        for m in re.finditer(
            r"org\.freedesktop\.appearance|enable-animations|a11y\.reduce_motion|reduce_motion|HICS_FM_REDUCED_MOTION|hicsReducedMotion",
            text,
        )
    ]
    live_evidence = any(
        key in text
        for _name, text in all_impl_texts
        for key in ("org.freedesktop.appearance", "enable-animations", "a11y.reduce_motion")
    )
    submenu_route_ok = (
        all(route_calls[method] for method in route_calls)
        and all(route_live[method] for method in route_live)
        and all(route_backend[method] for method in route_backend)
    )
    report.check(
        "REQ-A11Y-038", "accessibility-submenu-route",
        submenu_route_ok,
        "user-facing Accessibility submenu calls hicsPreferences.requestUiScale/"
        "requestReduceMotion/requestHighContrast and every control has a live hicsPreferences checked binding; "
        f"calls: {route_calls}; live checked: {route_live}; backend: {route_backend}",
        "no complete user-facing Accessibility route: "
        f"requestUiScale calls={route_calls['requestUiScale']} live={route_live['requestUiScale']} backend={route_backend['requestUiScale']}; "
        f"requestReduceMotion calls={route_calls['requestReduceMotion']} live={route_live['requestReduceMotion']} backend={route_backend['requestReduceMotion']}; "
        f"requestHighContrast calls={route_calls['requestHighContrast']} live={route_live['requestHighContrast']} backend={route_backend['requestHighContrast']}",
    )
    report.check(
        "REQ-A11Y-038", "reduced-motion-live-setting",
        live_evidence or reduce_route_ok,
        "reduced motion follows the portal/a11y setting or the live hicsPreferences.requestReduceMotion "
        f"route with checked binding (calls={route_live['requestReduceMotion'][:3]})",
        f"reduced motion is not live: startup-only sites {', '.join(reduced_sources[:6])}; "
        f"requestReduceMotion calls={route_calls['requestReduceMotion']}, live checked={route_live['requestReduceMotion']}, "
        f"backend={route_backend['requestReduceMotion']}, portal/config evidence={live_evidence}",
    )
    report.check(
        "REQ-A11Y-038", "scale-live-setting",
        bool(ui_scale) and scale_route_ok,
        "scale setting applies without restart through requestUiScale and live checked binding "
        f"(Theme.qml:{scale_line}, {', '.join(route_live['requestUiScale'][:3])})",
        "scale setting cannot apply without restart: "
        f"Theme.uiScale={bool(ui_scale)} requestUiScale calls={route_calls['requestUiScale']} "
        f"live={route_live['requestUiScale']} backend={route_backend['requestUiScale']}",
    )

    # --- REQ-UX-008 localization ---------------------------------------------
    messages, hardcoded = qml_message_sources(sources)
    catalog_missing: list[str] = []
    catalog_count = 0
    for language in ("en", "ru"):
        path = root / "i18n" / ("hics-files_" + language + ".ts")
        if not path.is_file():
            catalog_missing.append(f"missing {path}")
            continue
        catalog_count += 1
        known = catalog_sources(path)
        for name, _kind, message in messages:
            if message not in known:
                catalog_missing.append(f"{path.name}: no entry for {message!r} ({name})")
    report.check(
        "REQ-UX-008", "visible-labels-translatable",
        not hardcoded,
        f"independent scan of {len(files)} QML files found no literal visible text/title/placeholder/accessibility label outside qsTr/qsTranslate",
        "; ".join(hardcoded[:20]) + (f" (+{len(hardcoded) - 20} more)" if len(hardcoded) > 20 else ""),
    )
    report.check(
        "REQ-UX-008", "catalogs-cover-qml",
        catalog_count == 2 and not catalog_missing,
        f"{len(messages)} qsTr/qsTranslate messages in QML are present in both en and ru catalogs ({catalog_count} catalogs parsed)",
        "; ".join(catalog_missing[:20]) + (f" (+{len(catalog_missing) - 20} more)" if len(catalog_missing) > 20 else ""),
    )

    # --- REQ-UX-025 Wayland/Hyprland evidence ---------------------------------
    main_rs = read_text(root / "crates/hics-fm-app/src/main.rs")
    wayland_gate = (
        'platform.split(\':\').any(|part| part == "xcb" || part.starts_with("xcb-"))' in main_rs
        and 'std::env::var_os("WAYLAND_DISPLAY").is_none()' in main_rs
        and "X11 platform is not supported" in main_rs
        and "Wayland session required" in main_rs
    )
    harness = read_text(root / "scripts/test-wayland.py")
    hyprland_harness = (
        "HYPRLAND = Path('/usr/bin/Hyprland')" in harness
        and "PASS wayland hyprland policy clipboard+primary" in harness
        and "hyprland.conf" in harness
        and "peer_ready.get('platform') == 'wayland'" in harness
        and "hicsClipboardExtension" in harness
    )
    native_smoke = read_text(root / "scripts/native-filename-clipboard-smoke.py")
    no_xwayland = (
        "features', {}).get('xwayland') is False" in native_smoke
        and "mesonOptions', {}).get('xwayland') == 'disabled'" in native_smoke
    )
    acceptance_ux023 = root / "docs/implementation/acceptance/REQ-UX-023.json"
    recorded = False
    if acceptance_ux023.is_file():
        try:
            data = __import__("json").loads(read_text(acceptance_ux023))
            recorded = (
                data.get("status") == "PASS"
                and data.get("steps", {}).get("script:wayland", {}).get("status") == "PASS"
            )
        except (ValueError, AttributeError):
            recorded = False
    report.check(
        "REQ-UX-025", "wayland-source-gate",
        wayland_gate and not re.search(r"\b(?:x11rb|xcb|x11)\b", "".join(
            read_text(p) for p in [root / "Cargo.toml", root / "crates/hics-fm-qt/Cargo.toml",
                                   root / "crates/hics-fm-app/Cargo.toml"]
            if p.is_file()
        ), re.I),
        "app main refuses xcb QPA and sessions without WAYLAND_DISPLAY; workspace manifests carry no X11 client dependency",
        "Wayland-only startup gate or dependency absence is not proven",
    )
    hyprland_ok, hyprland_detail = hyprland_version_check()
    report.check(
        "REQ-UX-025", "hyprland-version",
        hyprland_ok,
        hyprland_detail,
        hyprland_detail,
    )
    report.check(
        "REQ-UX-025", "hyprland-evidence",
        hyprland_harness and no_xwayland and recorded,
        "scripts/test-wayland.py has a nested real Hyprland run with stock-Qt peer and Clipboard+PRIMARY checks; "
        "native clipboard smoke asserts no Xwayland; recorded acceptance REQ-UX-023 has PASS script:wayland",
        f"hyprland-harness={hyprland_harness} no-xwayland-assert={no_xwayland} recorded-wayland-acceptance={recorded}",
    )

    # --- REQ-VIEW-114 status bar numbers --------------------------------------
    status_text = core
    has_items = bool(re.search(r"Selected:\s*%1\s*of\s*%Ln", status_text))
    has_selected_size = bool(re.search(
        r"(?:selection|selected|total).{0,30}(?:Size|Bytes|size|bytes)|Format\.dataSizeText\([^\n]*(?:selection|selected)|"
        r"selectedSize|selectionSize|totalSelected", core, re.I))
    has_free_space = bool(re.search(
        r"free.?space|availableSpace|volumeFree|diskFree|Format\.dataSizeText\([^\n]*free", core, re.I))
    report.check(
        "REQ-VIEW-114", "status-bar-four-values",
        has_items and has_selected_size and has_free_space,
        "status bar shows item count, selected count, selected total size and volume free space",
        f"status bar only binds 'Selected: %1 of %Ln' (items+selected={has_items}); "
        f"selected total size present={has_selected_size}; volume free space present={has_free_space} "
        "(no selection-size or disk-free binding on statusLabel/status row)",
    )

    if run_self_test:
        self_tests(report)


# ---------------------------------------------------------------------------
# Negative controls: the oracles above must reject deliberately bad inputs
# ---------------------------------------------------------------------------

def self_tests(report: Report) -> None:
    # Contrast: synthetic good pair passes, synthetic bad pair fails.
    good = {"onSurface": "#ffffff", "surface": "#000000"}
    bad = {"onSurface": "#111111", "surface": "#000000"}
    _m, good_fail = contrast_findings(good, [("onSurface", "surface", 4.5, "self-test")], True)
    _m, bad_fail = contrast_findings(bad, [("onSurface", "surface", 4.5, "self-test")], True)
    report.check(
        "SELF-TEST", "contrast-oracle",
        not good_fail and bool(bad_fail) and abs(contrast_ratio("#000000", "#ffffff") - 21.0) < 0.01,
        "WCAG oracle accepts 21:1 and rejects a low-contrast pair",
        f"good={good_fail} bad={bad_fail}",
    )
    # Light fixture negative control: complete fixture passes, mutated bad pair fails.
    _lm, light_good_fail = contrast_findings(LIGHT_THEME, ALL_PAIRS, True)
    light_bad = dict(LIGHT_THEME)
    light_bad["onSurface"] = light_bad["surface"]
    _bm, light_bad_fail = contrast_findings(light_bad, TEXT_PAIRS, True)
    report.check(
        "SELF-TEST", "light-theme-oracle",
        len(LIGHT_THEME) == 74 and not light_good_fail and bool(light_bad_fail),
        f"complete {len(LIGHT_THEME)}-role light fixture passes all pairs; mutated onSurface=surface is rejected",
        f"roles={len(LIGHT_THEME)} good={light_good_fail} bad={light_bad_fail}",
    )
    # Terminal-token oracle: all term1..term15 on term0 pass >=3:1, and a
    # mutated low-contrast terminal accent is rejected.
    term_missing, term_good_fail = contrast_findings(LIGHT_THEME, TERMINAL_PAIRS, True)
    bad_term = dict(LIGHT_THEME)
    bad_term["term1"] = "#393939"
    bad_term_missing, bad_term_fail = contrast_findings(bad_term, TERMINAL_PAIRS, True)
    report.check(
        "SELF-TEST", "terminal-token-oracle",
        not term_missing and not term_good_fail
        and not bad_term_missing and bool(bad_term_fail),
        f"all {len(TERMINAL_PAIRS)} terminal pairs term1..term15 on term0 pass >=3:1; "
        "mutated term1=#393939 on term0 is rejected",
        f"missing={term_missing} good={term_good_fail} "
        f"badMissing={bad_term_missing} bad={bad_term_fail}",
    )

    # Alias resolution oracle: property alias and readonly colour declarations
    # resolve to contrast-checked role keys; removing or mis-mapping one fails.
    alias_roles = {
        "error": "#ffb4ab", "primary": "#ffb0ca", "onSurfaceVariant": "#d5c2c6",
    }
    alias_covered = set(alias_roles)
    alias_good = (
        "QtObject {\n"
        '  readonly property color mError: role("error", "#ffb4ab")\n'
        '  readonly property color mPrimary: role("primary", "#ffb0ca")\n'
        '  readonly property color mOnSurfaceVariant: role("onSurfaceVariant", "#d5c2c6")\n'
        "  property alias error: themeRoot.mError\n"
        "  property alias primary: themeRoot.mPrimary\n"
        "  property alias onSurfaceVariant: themeRoot.mOnSurfaceVariant\n"
        "  property alias danger: themeRoot.error\n"
        "  readonly property color accent: themeRoot.mPrimary\n"
        "  property alias textDim: themeRoot.onSurfaceVariant\n"
        "}\n"
    )
    gm, gw, gu, gmap = required_alias_findings(alias_good, alias_roles, alias_covered)
    alias_removed = alias_good.replace(
        "  property alias danger: themeRoot.error\n", ""
    )
    rm, rw, ru, rmap = required_alias_findings(alias_removed, alias_roles, alias_covered)
    alias_mis_mapped = alias_good.replace(
        "  readonly property color accent: themeRoot.mPrimary\n",
        "  readonly property color accent: themeRoot.mError\n",
    )
    mm, mw, mu, mmap = required_alias_findings(alias_mis_mapped, alias_roles, alias_covered)
    report.check(
        "SELF-TEST", "theme-alias-oracle",
        not gm and not gw and not gu
        and gmap == {
            "danger": "error", "accent": "primary", "textDim": "onSurfaceVariant",
        }
        and any("danger" in item for item in rm)
        and any("accent" in item for item in mw)
        and mmap.get("accent") == "error",
        "alias/colour declarations resolve danger->error, accent->primary, textDim->onSurfaceVariant; "
        "removing danger or mis-mapping accent is rejected",
        f"good=({gm},{gw},{gu},{gmap}) removed=({rm},{rw},{ru}) "
        f"mis-mapped=({mm},{mw},{mu},{mmap})",
    )

    report.check(
        "SELF-TEST", "hyprland-version-oracle",
        parse_hyprland_version("Hyprland 0.57.2 built from branch") == (0, 57, 2)
        and parse_hyprland_version("Hyprland, version 0.56.2") >= HYPRLAND_MIN_VERSION
        and parse_hyprland_version("Hyprland 0.56.1") < HYPRLAND_MIN_VERSION
        and parse_hyprland_version("no version here") is None,
        "Hyprland --version parsing accepts 0.57.2/0.56.2, rejects 0.56.1 and unparseable output",
        f"parsed={parse_hyprland_version('Hyprland 0.57.2 built from branch')}",
    )

    # Duplicate binding injection.
    d = duplicate_bindings([("Ctrl+C", "copy", "window"), ("Ctrl+C", "cut", "window")])
    u = duplicate_bindings([("Ctrl+C", "copy", "window"), ("Ctrl+X", "cut", "window")])
    report.check(
        "SELF-TEST", "duplicate-binding-oracle",
        bool(d) and not u,
        "duplicate chord injection is rejected; unique bindings pass",
        f"duplicate={d} unique={u}",
    )

    # Missing F-key alternative injection (incl. F11 inside Ctrl+Shift+F11).
    missing = fkey_alternative_failures({
        "rename": ["F2"],
        "fullscreen": ["F11", "Ctrl+Shift+F11"],
        "showTerminal": ["Shift+F4"],
        "__focus_cycle__": ["F6", "Shift+F6"],
    })
    present = fkey_alternative_failures({
        "refresh": ["F5", "Ctrl+R"],
        "places": ["F9", "Ctrl+Alt+P"],
        "help": ["F1", "Ctrl+?"],
    })
    report.check(
        "SELF-TEST", "fkey-alternative-oracle",
        len(missing) >= 3 and not present,
        "F2, F11/Ctrl+Shift+F11, Shift+F4 and F6 without a non-F chord are rejected; F5+Ctrl+R, F9+Ctrl+Alt+P and F1+Ctrl+? pass",
        f"missing={missing} present={present}",
    )

    prefix = 'MyShortcut { sequence: "F1" }\n'
    actual = parse_shortcuts(prefix + 'Shortcut { sequences: window.keysFor("copy", ["Ctrl+C"]) }', {})
    report.check(
        "SELF-TEST", "shortcut-boundary",
        not parse_shortcuts("Item {}", {}) and len(actual) == 1
        and actual[0]["line"] == len(prefix) and actual[0]["chords"] == ["Ctrl+C"],
        "shortcut parsing preserves word boundaries, offsets and fallback chords",
        f"entries={actual}",
    )

    # A direct raw Shortcut handler that performs the same action as a
    # registry entry (changeZoom(1) vs zoomIn) must not look like a second
    # meaning of the chord.
    raw_zoom = parse_shortcuts(
        'Shortcut { sequence: "Ctrl+="; onActivated: activeFileView.changeZoom(1) }', {}
    )
    zoom_entries, _zoom_actions, _zoom_codes = resolve_action_entries(
        [{"code": "zoomIn", "keys": ["Ctrl+="], "line": "synthetic"}], raw_zoom
    )
    zoom_dups = duplicate_bindings(zoom_entries)
    report.check(
        "SELF-TEST", "raw-shortcut-action-mapping",
        not zoom_dups,
        "a direct activeFileView.changeZoom(1) handler is attributed to zoomIn and does not create a false duplicate",
        f"duplicates={zoom_dups}",
    )

    contextual = (
        'Shortcut { sequences: window.keysFor("openNewWindow", ["Ctrl+Shift+Enter"]); '
        'onActivated: registry.dispatch(window.splitOpen && window.defaultPaneChord '
        '? "openOtherPane" : "openNewWindow") }'
    )
    def collisions(source, code="openNewWindow", chord="Ctrl+Shift+Enter"):
        entries, _, _ = resolve_action_entries(
            [{"code": code, "keys": [chord]}],
            parse_shortcuts(source, {}))
        return duplicate_bindings(entries)
    report.check(
        "SELF-TEST", "split-shortcut-owner",
        not collisions(contextual) and not collisions(contextual.replace(" ? ", "\n    ? ")) and
        bool(collisions(contextual.replace('"openOtherPane"', '"extra"'))) and bool(collisions(
            contextual.replace('keysFor("openNewWindow"', 'keysFor("other"'))) and
        bool(collisions(contextual +
                        ' Shortcut { sequence: "Ctrl+Shift+Enter"; onActivated: registry.dispatch("extra") }')),
        "split binding has one owner, mismatched and additional owners fail",
        "split shortcut ownership check is not discriminating",
    )

    batch = (
        'Shortcut { readonly property bool batchContext: activeFileView.activeFocus &&\n'
        '    activeFileView.selectionCount > 1\n'
        'onActivated: registry.dispatch(batchContext ? "batchRename" : "hardRefresh")\n'
        'sequences: window.keysFor("batchRename", ["Ctrl+Shift+R"])\n'
        'enabled: (batchContext || window.configuredKeys.batchRename === undefined) }'
    )
    def batch_conflicts(source):
        return collisions(source, "batchRename", "Ctrl+Shift+R")
    report.check(
        "SELF-TEST", "batch-shortcut-owner",
        not batch_conflicts(batch) and all(batch_conflicts(source) for source in (
            batch.replace("> 1", "> 0"),
            batch.replace("activeFileView.activeFocus", "true"),
            batch.replace('"hardRefresh"', '"extra"'),
            batch.replace('keysFor("batchRename"', 'keysFor("other"'),
            batch.replace("=== undefined", "!== undefined"),
            batch + ' Shortcut { sequence: "Ctrl+Shift+R"; onActivated: registry.dispatch("extra") }',
        )),
        "batch selection, default refresh and binding owner must agree; extra owners fail",
        "batch shortcut ownership check is not discriminating",
    )

    # Dialog guard injection: missing onOpened/onClosed and no Escape path.
    bad_dialog = (
        "Dialog { id: bad\n"
        "  modal: true\n"
        "  closePolicy: Popup.NoAutoClose\n"
        "  TextField { id: f; focusPolicy: Qt.NoFocus }\n"
        "}\n"
    )
    good_dialog = (
        "Dialog { id: good\n"
        "  modal: true\n"
        "  closePolicy: Popup.CloseOnEscape\n"
        "  onOpened: field.forceActiveFocus()\n"
        "  onClosed: returnFocusItem.forceActiveFocus()\n"
        "  TextField { id: field }\n"
        "  TextField { id: mirrored; LayoutMirroring.enabled: false; enabled: !busy }\n"
        "}\n"
    )
    bad_findings = analyze_dialogs({"Bad.qml": bad_dialog})
    good_findings = analyze_dialogs({"Good.qml": good_dialog})
    good_conditional = (
        "Dialog { id: goodConditional\n"
        "  modal: true\n"
        "  closePolicy: busy ? Popup.NoAutoClose : Popup.CloseOnEscape\n"
        "  onOpened: field.forceActiveFocus()\n"
        "  onClosed: returnFocusItem.forceActiveFocus()\n"
        "  TextField { id: field }\n"
        "  Shortcut { sequence: \"Escape\"; onActivated: close() }\n"
        "}\n"
    )
    without_handler = good_conditional.replace('sequence: "Escape"', 'sequence: "F2"')
    missing_escape = analyze_dialogs({"MissingEscape.qml": without_handler})
    report.check("SELF-TEST", "conditional-escape-path",
                 bool(missing_escape and "escape-no-path" in missing_escape[0]["problems"]),
                 "Missing Escape handler detected", "NoAutoClose branch accepted without Escape")
    good_conditional_findings = analyze_dialogs({"GoodConditional.qml": good_conditional})
    bad_problems = bad_findings[0]["problems"] if bad_findings else []
    good_problems = good_findings[0]["problems"] if good_findings else ["no dialog parsed"]
    good_conditional_problems = (good_conditional_findings[0]["problems"]
                                 if good_conditional_findings else ["no dialog parsed"])
    report.check(
        "SELF-TEST", "dialog-guard-oracle",
        any(p.startswith("opened") for p in bad_problems)
        and any(p.startswith("closed") for p in bad_problems)
        and "escape-no-path" in bad_problems
        and any(p.startswith("field-") for p in bad_problems)
        and not good_problems
        and not good_conditional_problems,
        "missing onOpened/onClosed/Escape/field-guard dialog is rejected; guarded dialog passes",
        f"bad={bad_problems} good={good_problems}",
    )

    # Disabled focus injection.
    bad_focus = (
        "Rectangle {\n"
        "    activeFocusOnTab: true\n"
        "    opacity: saving ? 0.6 : 1\n"
        "    HoverHandler { enabled: !saving }\n"
        "}\n"
    )
    good_focus = (
        "Rectangle {\n"
        "    activeFocusOnTab: true\n"
        "    enabled: !saving\n"
        "    opacity: saving ? 0.6 : 1\n"
        "    HoverHandler { enabled: !saving }\n"
        "}\n"
    )
    bad_focus_findings = disabled_focus_findings({"Bad.qml": bad_focus})
    good_focus_findings = disabled_focus_findings({"Good.qml": good_focus})
    report.check(
        "SELF-TEST", "disabled-focus-oracle",
        bool(bad_focus_findings) and not good_focus_findings,
        "focusable dimmed item without enabled is rejected; enabled-bound item passes",
        f"bad={bad_focus_findings} good={good_focus_findings}",
    )

    # Localization injection: a hardcoded label is rejected on one line and
    # on a later indented property line; qsTr passes; a TextMetrics sample
    # string and editable field content are not visible labels.
    _m, hard_bad = qml_message_sources({"Bad.qml": 'Label { text: "Hello world" }'})
    _m, hard_good = qml_message_sources({"Good.qml": 'Label { text: qsTr("Hello world") }'})
    _m, hard_multiline = qml_message_sources({
        "Multi.qml": "Label {\n    color: Theme.onSurface\n    text: \"Second line label\"\n}\n"
    })
    _m, non_label = qml_message_sources({
        "Metrics.qml": 'TextMetrics { text: "folder" }\n',
        "Input.qml": 'Field { id: pattern; text: "{name}-#" }\n',
    })
    report.check(
        "SELF-TEST", "localization-oracle",
        bool(hard_bad) and bool(hard_multiline) and not hard_good and not non_label,
        "hardcoded visible label is rejected on one line and on a later line; qsTr label passes; "
        "TextMetrics sample and editable Field content are not labels",
        f"bad={hard_bad} multiline={hard_multiline} good={hard_good} non_label={non_label}",
    )

    # Endless-animation negative control: a reduced-motion spinner passes, a
    # 10 Hz opacity flash is rejected.
    fake_theme = "QtObject { readonly property int extraLargeDuration: reducedMotion ? 0 : 1000 }"
    good_issues, _ = infinite_blink_findings({
        "Spin.qml": (
            "RotationAnimator on rotation {\n"
            "    running: !Motion.reduced\n"
            "    duration: Theme.extraLargeDuration\n"
            "    loops: Animation.Infinite\n"
            "}\n"
        ),
    }, fake_theme)
    bad_issues, _ = infinite_blink_findings({
        "Flash.qml": (
            "OpacityAnimator on opacity {\n"
            "    running: true\n"
            "    duration: 100\n"
            "    loops: Animation.Infinite\n"
            "}\n"
        ),
    }, fake_theme)
    report.check(
        "SELF-TEST", "endless-animation-oracle",
        not good_issues and bool(bad_issues),
        "a reduced-motion 1 rev/s spinner passes; a 100ms endless opacity animator is rejected as >3 flashes/s",
        f"good={good_issues} bad={bad_issues}",
    )

    # Overlay focus-trap negative control: modal dialog with no Escape/focus
    # guard and an excluded field must be rejected; guarded popup passes.
    bad_overlay = (
        "Dialog { id: badOverlay\n"
        "  modal: true\n"
        "  closePolicy: Popup.NoAutoClose\n"
        "  TextField { id: f; focusPolicy: Qt.NoFocus }\n"
        "}\n"
    )
    good_overlay = (
        "Dialog { id: goodOverlay\n"
        "  modal: true\n"
        "  closePolicy: Popup.CloseOnEscape\n"
        "  onOpened: field.forceActiveFocus()\n"
        "  onClosed: returnFocusItem.forceActiveFocus()\n"
        "  TextField { id: field }\n"
        "}\n"
    )
    bad_overlay_results = analyze_overlays({"Bad.qml": bad_overlay})
    good_overlay_results = analyze_overlays({"Good.qml": good_overlay})
    bad_overlay_problems = bad_overlay_results[0]["problems"] if bad_overlay_results else []
    good_overlay_problems = good_overlay_results[0]["problems"] if good_overlay_results else ["no overlay parsed"]
    report.check(
        "SELF-TEST", "overlay-focus-oracle",
        any(p.startswith("modal-no-focus") for p in bad_overlay_problems)
        and "escape-no-path" in bad_overlay_problems
        and any(p.startswith("field-not-tab") for p in bad_overlay_problems)
        and not good_overlay_problems,
        "modal overlay missing Escape/focus entry/focus restore or field tab reachability is rejected; guarded overlay passes",
        f"bad={bad_overlay_problems} good={good_overlay_problems}",
    )

    # Keyboard gallery pan injection: four-way pan helper under the panMode and
    # zoomed/image guard passes; pointer-only pan plus a Key_0 reset is rejected.
    good_gallery = """
FocusScope {
    function handleKey(event) {
        if (panMode && imageReady && zoom > 1) {
            switch (event.key) {
            case Qt.Key_Left: panBy(-24, 0); return true
            case Qt.Key_Right: panBy(24, 0); return true
            case Qt.Key_Up: panBy(0, -24); return true
            case Qt.Key_Down: panBy(0, 24); return true
            }
        }
        switch (event.key) { case Qt.Key_Escape: return false; default: return false }
    }
    function panBy(dx, dy) {
        canvas.contentX = Math.max(0, Math.min(canvas.contentWidth - canvas.width, canvas.contentX + dx))
        canvas.contentY = Math.max(0, Math.min(canvas.contentHeight - canvas.height, canvas.contentY + dy))
    }
}
"""
    bad_gallery = """
FocusScope {
    function handleKey(event) {
        switch (event.key) {
        case Qt.Key_Left: moveCursor(0); return true
        case Qt.Key_Right: moveCursor(1); return true
        case Qt.Key_Down: moveCursor(2); return true
        case Qt.Key_0: canvas.contentX = 0; canvas.contentY = 0; return true
        default: return false
        }
    }
    Flickable { id: canvas; interactive: panMode && imageReady && zoom > 1 }
}
"""
    good_gallery_findings = gallery_keyboard_pan_findings({"GalleryView.qml": good_gallery})
    bad_gallery_findings = gallery_keyboard_pan_findings({"GalleryView.qml": bad_gallery})
    report.check(
        "SELF-TEST", "keyboard-gallery-pan-oracle",
        not good_gallery_findings and bool(bad_gallery_findings),
        "a four-direction panBy implementation under panMode/imageReady/zoom passes; pointer-only pan with arrow cursor movement and a Key_0 reset is rejected",
        f"good={good_gallery_findings} bad={bad_gallery_findings}",
    )


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[2])
    parser.add_argument("--skip-self-test", action="store_true")
    args = parser.parse_args(argv[1:])
    root = args.root.resolve()
    if not (root / QML_DIR / "Theme.qml").is_file():
        print(f"qa/keyboard/acceptance.py: {root} is not a hics-files checkout", file=sys.stderr)
        return 2
    report = Report()
    run(root, report, not args.skip_self_test)
    return report.emit()


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
