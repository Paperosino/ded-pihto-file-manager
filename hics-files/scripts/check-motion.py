#!/usr/bin/env python3
"""Guard the motion contract (VIS-171..VIS-190).

Every animation in the QML must take its timing from the `Motion` singleton, which
implements passports M01-M12. A raw literal duration or a direct `Theme.*Duration`
reference inside an animation silently bypasses reduced motion and the passport
profiles, so this script fails the build when it finds one.

Usage:  python3 scripts/check-motion.py [qml_dir]
Exit:   0 ok, 1 violations found (printed), 2 bad arguments.
"""
from __future__ import annotations

import re
import sys
from pathlib import Path

ANIMATION = re.compile(
    r"\b(NumberAnimation|PropertyAnimation|ColorAnimation|Vector3dAnimation|"
    r"RotationAnimation|ScaleAnimator|OpacityAnimator|Behavior\s+on\s+\w+)\b"
)
# Anything that sets timing must go through Motion.*
# `duration:` must be followed by `Motion.` (passports); `0` is the reduced-motion value.
RAW_DURATION = re.compile(r"(?<![\.\w])duration\s*:\s*(?!Motion\.)(?!0\b)")
ALLOWED_DURATION_LITERAL = re.compile(r"duration\s*:\s*0\b")
PASSPORT_DURATION = re.compile(r"(?<![.\w])duration\s*:\s*Motion\.")
RAW_DURATION_AFTER = re.compile(r"(?<![.\w])duration\s*:\s*(\S+)")


def scan(path: Path) -> list[str]:
    problems: list[str] = []
    text = path.read_text(encoding="utf-8")
    for number, line in enumerate(text.splitlines(), start=1):
        stripped = line.strip()
        if stripped.startswith("//") or stripped.startswith("*"):
            continue
        if ANIMATION.search(line) and "duration" in line and not PASSPORT_DURATION.search(line):
            raw = RAW_DURATION_AFTER.search(line)
            value = raw.group(1).rstrip(";}") if raw else "?"
            problems.append(
                f"{path}:{number}: animation duration '{value}' must come from Motion.<passport>(): {stripped}"
            )
        if re.search(r"easing\.bezierCurve\s*:\s*Theme\.", line):
            problems.append(
                f"{path}:{number}: animation uses a raw Theme curve instead of Motion.<passport>Curve: {stripped}"
            )
    return problems


def token_references(path: Path, declarations: dict[str, set[str]]) -> list[str]:
    """Static singleton references must resolve; undefined spacing can make geometry NaN."""
    problems: list[str] = []
    for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if line.lstrip().startswith(("//", "*")):
            continue
        for singleton, declared in declarations.items():
            for member in re.findall(r"\b" + singleton + r"\.(\w+)", line):
                if member not in declared:
                    problems.append(f"{path}:{number}: undefined {singleton}.{member}")
    return problems


def main(argv: list[str]) -> int:
    root = Path(argv[1]) if len(argv) > 1 else Path("qml/Hics/Files")
    if not root.is_dir():
        print(f"check-motion: {root} is not a directory", file=sys.stderr)
        return 2
    problems: list[str] = []
    files = sorted(root.glob("*.qml"))
    if not files:
        print(f"check-motion: no QML files under {root}", file=sys.stderr)
        return 2
    declarations: dict[str, set[str]] = {}
    for singleton in ("Theme", "Motion"):
        source = root / (singleton + ".qml")
        if not source.is_file():
            print(f"check-motion: missing {source}", file=sys.stderr)
            return 2
        text = source.read_text(encoding="utf-8")
        declarations[singleton] = set(re.findall(r"property\s+\S+\s+(\w+)\s*:", text)) | set(re.findall(r"function\s+(\w+)\s*\(", text))
    for path in files:
        problems.extend(token_references(path, declarations))
        if path.name == "Motion.qml":
            continue  # the passport table itself defines the durations
        problems.extend(scan(path))
    if problems:
        print("check-motion: violations\n" + "\n".join(problems))
        return 1
    print(f"check-motion: PASS ({len(files)} QML files, animations use Motion passports; static Theme/Motion references resolve)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))