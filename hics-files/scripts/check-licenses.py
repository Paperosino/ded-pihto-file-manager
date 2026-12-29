#!/usr/bin/env python3
"""Reproducible license inventory check for REQ-UX-026.

Checks the declared licenses of every locked Cargo package against the
GPL-3.0-or-later compatibility policy, verifies that bundled fonts and
vendored patches keep their primary license texts, that the CMake install
rules ship the product license and third-party notices, and that every
system package in the Arch recipe is recorded in the component inventory.
The optional ``--staged`` mode verifies an unpacked installation produced by
``cmake --install --component Licenses``.
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import re
import runpy
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
INVENTORY = "docs/implementation/LICENSE_INVENTORY.md"
# Licenses accepted as GPL-3.0-or-later compatible alternatives. The CDLA
# data exception is restricted to the exact wasm32 root-certificate package.
ALLOWED = frozenset({
    "GPL-3.0-or-later", "MIT", "Apache-2.0", "Apache-2.0 WITH LLVM-exception",
    "BSD-2-Clause", "BSD-3-Clause", "Unicode-3.0", "Zlib", "ISC", "CC0-1.0",
    "bzip2-1.0.6",
})
HASH_EXCEPTION = ("xxhash-rust", "0.8.21", "BSL-1.0")
DATA_EXCEPTION = ("webpki-root-certs", "1.0.12", "CDLA-Permissive-2.0")
FONTS = (
    ("data/fonts/GoogleSansFlex-LICENSE", "SIL Open Font License, Version 1.1"),
    ("data/fonts/MaterialSymbols-LICENSE", "Apache License"),
)
VENDOR = (
    "vendor/lopdf/LICENSE",
    "vendor/qt-build-utils/LICENSE-Apache-2.0",
    "vendor/qt-build-utils/LICENSE-MIT",
    "vendor/suppaftp/LICENSE-APACHE",
    "vendor/suppaftp/LICENSE-MIT",
    "vendor/webpki-root-certs/LICENSE",
    "vendor/xxhash-rust/LICENSE",
)
INSTALLED = (
    "LICENSE",
    "fonts/GoogleSansFlex-LICENSE",
    "fonts/MaterialSymbols-LICENSE",
    "vendor/lopdf/LICENSE",
    "vendor/qt-build-utils/LICENSE-Apache-2.0",
    "vendor/qt-build-utils/LICENSE-MIT",
    "vendor/suppaftp/LICENSE-APACHE",
    "vendor/suppaftp/LICENSE-MIT",
    "vendor/webpki-root-certs/LICENSE",
    "vendor/xxhash-rust/LICENSE",
    "THIRD_PARTY_NOTICES.md",
)


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def tokenize(expression: str) -> list[str]:
    text = expression.replace("/", " OR ")
    tokens = re.findall(r"\(|\)|AND|OR|WITH|[A-Za-z0-9][A-Za-z0-9.+-]*", text)
    result = []
    index = 0
    while index < len(tokens):
        token = tokens[index]
        if index + 1 < len(tokens) and tokens[index + 1] == "WITH":
            if index + 2 >= len(tokens) or not re.fullmatch(r"[A-Za-z][A-Za-z0-9.+-]*", tokens[index + 2]):
                raise ValueError(f"incomplete WITH in {expression!r}")
            result.append(f"{token} WITH {tokens[index + 2]}")
            index += 3
        else:
            result.append(token)
            index += 1
    return result


def compatible(expression: str, name: str = "", version: str = "") -> bool:
    """Evaluate an SPDX expression for a GPL-3.0-or-later compatible choice."""
    if (name, version, expression) == HASH_EXCEPTION:
        return True
    tokens = tokenize(expression)
    position = 0

    def peek() -> str | None:
        return tokens[position] if position < len(tokens) else None

    def eat(expected: str | None = None) -> str:
        nonlocal position
        token = peek()
        if token is None or (expected is not None and token != expected):
            raise ValueError(f"malformed license expression {expression!r}")
        position += 1
        return token

    def alternative() -> bool:
        nonlocal position
        if peek() == "(":
            eat("(")
            value = disjunction()
            eat(")")
            return value
        token = eat()
        if token in ALLOWED:
            return True
        return ((name, version, token) == DATA_EXCEPTION)

    def conjunction() -> bool:
        value = alternative()
        while peek() == "AND":
            eat("AND")
            value = alternative() and value
        return value

    def disjunction() -> bool:
        value = conjunction()
        while peek() == "OR":
            eat("OR")
            value = conjunction() or value
        return value

    value = disjunction()
    if position != len(tokens):
        raise ValueError(f"trailing tokens in license expression {expression!r}")
    return value


def cargo_metadata(root: Path) -> dict:
    return json.loads(subprocess.check_output([
        "cargo", "metadata", "--locked", "--offline", "--all-features",
        "--format-version", "1",
    ], cwd=root, text=True))


def check(root: Path, meta: dict) -> list[tuple[str, bool, str]]:
    results: list[tuple[str, bool, str]] = []

    def record(name: str, ok: bool, detail: str) -> None:
        results.append((name, bool(ok), detail))

    license_text = (root / "LICENSE").read_text(encoding="utf-8")
    manifest = (root / "Cargo.toml").read_text(encoding="utf-8")
    package = (root / "packaging/arch/PKGBUILD").read_text(encoding="utf-8")
    record("product license",
           "GNU GENERAL PUBLIC LICENSE" in license_text and "Version 3, 29 June 2007" in license_text
           and 'license = "GPL-3.0-or-later"' in manifest
           and "license=('GPL-3.0-or-later')" in package,
           f"LICENSE sha256={digest(license_text.encode())}, GPL-3.0-or-later")

    bad = []
    total = 0
    for pkg in sorted(meta.get("packages", []), key=lambda item: (item["name"], item["version"])):
        total += 1
        expression = (pkg.get("license") or "").strip()
        if not expression:
            bad.append(f"{pkg['name']} {pkg['version']}: missing SPDX")
            continue
        try:
            ok = compatible(expression, pkg["name"], pkg["version"])
        except ValueError as error:
            bad.append(f"{pkg['name']} {pkg['version']}: {error}")
            continue
        if not ok:
            bad.append(f"{pkg['name']} {pkg['version']}: {expression}")
    record("dependency licenses", not bad,
           f"{total} locked packages declare GPL-compatible alternatives"
           if not bad else "; ".join(bad[:8]))

    missing_assets = []
    for relative, marker in FONTS:
        path = root / relative
        if not path.is_file() or marker not in path.read_text(encoding="utf-8", errors="replace"):
            missing_assets.append(relative)
    for relative in VENDOR:
        path = root / relative
        if not path.is_file() or path.stat().st_size == 0:
            missing_assets.append(relative)
    for note in ("vendor/lopdf/UPSTREAM.md", "vendor/suppaftp/HICS.md",
                 "vendor/qt-build-utils/UPSTREAM.md"):
        if not (root / note).is_file():
            missing_assets.append(note)
    record("bundled notices", not missing_assets,
           "fonts OFL-1.1/Apache-2.0 and vendored license texts present"
           if not missing_assets else "missing/incomplete: " + ", ".join(missing_assets))

    cmake = (root / "CMakeLists.txt").read_text(encoding="utf-8")
    install_missing = []
    for relative in ("LICENSE", "data/fonts/GoogleSansFlex-LICENSE",
                     "data/fonts/MaterialSymbols-LICENSE", *VENDOR):
        if relative not in cmake:
            install_missing.append(relative)
    for marker in ("collect-notices.py", "THIRD_PARTY_NOTICES.md",
                   "licenses/hics-files", "COMPONENT Licenses"):
        if marker not in cmake:
            install_missing.append(marker)
    record("install wiring", not install_missing,
           "CMake installs product, fonts, vendored texts and generated notices"
           if not install_missing else "not installed: " + ", ".join(install_missing))

    inventory = (root / INVENTORY).read_text(encoding="utf-8") if (root / INVENTORY).is_file() else ""
    depends = re.search(r"^depends=\((.*?)\)", package, re.M | re.S)
    packages = re.findall(r"'([^']+)'", depends[1]) if depends else []
    undocumented = [name for name in packages if f"`{name}`" not in inventory]
    record("component inventory", bool(inventory) and not undocumented,
           f"{len(packages)} Arch dependencies documented in {INVENTORY}"
           if not undocumented else "undocumented: " + ", ".join(undocumented))

    notices_module = runpy.run_path(str(Path(__file__).with_name("collect-notices.py")))
    report = notices_module["collect"](meta, root)
    rendered = notices_module["render"](report)
    names = {pkg["name"] for pkg in report["packages"]}
    expected = {pkg["name"] for pkg in meta.get("packages", [])}
    absent = sorted(expected - names)
    absent_assets = [item["path"] for item in report["assets"] if item.get("missing")]
    record("notices bundle", not absent and not absent_assets
           and all(f"`{item}`" in rendered for item, _ in FONTS),
           f"{len(names)} packages and {len(report['assets'])} bundled assets rendered"
           if not absent and not absent_assets
           else f"missing packages: {absent[:6]} missing assets: {absent_assets}")
    return results


def check_staged(staged: Path, root: Path, meta: dict) -> list[tuple[str, bool, str]]:
    candidates = [staged / "share/licenses/hics-files", staged / "usr/share/licenses/hics-files"]
    base = next((path for path in candidates if path.is_dir()), None)
    if base is None:
        return [("staged install", False, f"no license directory under {staged}")]
    missing = [relative for relative in INSTALLED if not (base / relative).is_file()]
    changed = []
    for relative in ("LICENSE",):
        if (base / relative).is_file() and (base / relative).read_bytes() != (root / relative).read_bytes():
            changed.append(relative)
    sources = {"fonts/GoogleSansFlex-LICENSE": "data/fonts/GoogleSansFlex-LICENSE",
               "fonts/MaterialSymbols-LICENSE": "data/fonts/MaterialSymbols-LICENSE",
               **{f"vendor/{p.split('/', 1)[1]}": p for p in VENDOR}}
    for relative, source in sources.items():
        if (base / relative).is_file() and (base / relative).read_bytes() != (root / source).read_bytes():
            changed.append(relative)
    ok = not missing and not changed
    detail = (f"{len(INSTALLED)} files under {base}" if ok else
              f"missing={missing} changed={changed}")
    return [("staged install", ok, detail)]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--metadata", type=Path)
    parser.add_argument("--staged", type=Path, help="DESTDIR of cmake --install --component Licenses")
    args = parser.parse_args()
    meta = json.loads(args.metadata.read_text(encoding="utf-8")) if args.metadata \
        else cargo_metadata(args.root)
    results = check(args.root, meta)
    if args.staged:
        results += check_staged(args.staged, args.root, meta)
    failed = 0
    for name, ok, detail in results:
        if ok:
            print(f"PASS REQ-UX-026 {name}: {detail}")
        else:
            failed += 1
            print(f"FAIL REQ-UX-026 {name}: {detail}")
    print(f"SUMMARY REQ-UX-026: {len(results) - failed} PASS, {failed} FAIL/GAP")
    return int(bool(failed))


if __name__ == "__main__":
    raise SystemExit(main())
