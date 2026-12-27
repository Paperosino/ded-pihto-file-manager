#!/usr/bin/env python3
"""REQ-INT-162. Check core markers and audit known shell contracts (§18.3.2).

Lexical checks complement the workspace graph. Review matching lines, including
smoke fixtures, before deciding whether code belongs behind the adapter traits.
"""
import argparse
from pathlib import Path
import re
import tomllib

from fixture_checks import expect_equal

ROOT = Path(__file__).resolve().parents[1]
CORE = ROOT / "crates/hics-fm-core"
ADAPTER = ROOT / "crates/hics-fm-hics"
SOURCES = {".rs", ".cpp", ".cc", ".h", ".hpp", ".inc", ".qml", ".js"}
# Project package names and HICS_FM_* settings are independent of the shell.
CORE_MARKER = re.compile(r"(?<![a-z0-9])hics(?![-_]fm(?:_|\b))", re.I)
SHELL_CONTRACT = re.compile(r"hics-launch\b|hics/scheme\.json")


def scan(directory, pattern):
    for path in sorted(directory.rglob("*")):
        if path.is_relative_to(ADAPTER) or path.suffix not in SOURCES:
            continue
        yield from matches(path, pattern)


def matches(path, pattern):
    for number, line in enumerate(path.read_text().splitlines(), 1):
        if match := pattern.search(line):
            yield f"{path.relative_to(ROOT)}:{number}: {match.group()}"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--core-only", action="store_true", help="check the core boundary only")
    args = parser.parse_args()
    for sample, expected in [
        ("hics_fm_unicode::prepare", False), ("HICS_FM_LOG", False),
        ("hics-fm-core", False), ("graphics", False), ("hics-fm-hics", True),
        ("hics_fm_hics::Theme", True), ('#[cfg(feature = "hics")]', True),
        ("HicsTheme", True), ("hics-launch", True), ("hics/scheme.json", True),
    ]:
        expect_equal(bool(CORE_MARKER.search(sample)), expected, case=sample)

    expect_equal((CORE / "src/lib.rs").is_file(), True, case="core source present")
    errors = list(matches(CORE / "Cargo.toml", CORE_MARKER))
    errors.extend(scan(CORE, CORE_MARKER))
    if errors:
        raise SystemExit("Unexpected shell markers in core:\n" + "\n".join(errors))
    print("PASS core shell marker check", flush=True)
    if args.core_only:
        return

    workspace = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]
    if str(ADAPTER.relative_to(ROOT)) not in workspace["members"]:
        errors.append("Cargo.toml: missing workspace member crates/hics-fm-hics")
    for directory in ("crates", "native", "qml"):
        errors.extend(scan(ROOT / directory, SHELL_CONTRACT))
    if errors:
        raise SystemExit("Adapter boundary requires review (includes fixtures):\n" + "\n".join(errors))
    print("PASS known shell contract markers confined to adapter")


if __name__ == "__main__":
    main()
