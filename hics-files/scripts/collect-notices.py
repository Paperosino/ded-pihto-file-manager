#!/usr/bin/env python3
"""Build the third-party notice bundle for an unpacked installation.

Reads only local Cargo sources described by the locked workspace metadata and
the bundled fonts, vendored patches and product license. No network access is
used. The output is deterministic: packages, files and license texts are
sorted and identical texts are stored once. Packages whose upstream archive
does not ship a license file are listed explicitly instead of being dropped.
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
PREFIXES = ("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT")
BUNDLED = (
    ("Product license", ("LICENSE",)),
    ("Bundled fonts", (
        "data/fonts/GoogleSansFlex-LICENSE",
        "data/fonts/MaterialSymbols-LICENSE",
    )),
    ("Vendored patches", (
        "vendor/lopdf/LICENSE",
        "vendor/qt-build-utils/LICENSE-Apache-2.0",
        "vendor/qt-build-utils/LICENSE-MIT",
        "vendor/suppaftp/LICENSE-APACHE",
        "vendor/suppaftp/LICENSE-MIT",
        "vendor/webpki-root-certs/LICENSE",
        "vendor/xxhash-rust/LICENSE",
    )),
)


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def notice_files(directory: Path) -> list[Path]:
    try:
        entries = sorted(directory.iterdir(), key=lambda item: item.name)
    except OSError:
        return []
    return [item for item in entries if item.is_file() and not item.is_symlink()
            and item.name.upper().startswith(PREFIXES)]


def metadata(root: Path) -> dict:
    return json.loads(subprocess.check_output([
        "cargo", "metadata", "--locked", "--offline", "--all-features",
        "--format-version", "1",
    ], cwd=root, text=True))


def collect(meta: dict, root: Path) -> dict:
    packages = []
    texts: dict[str, dict] = {}
    missing = []

    def add_text(name: str, data: bytes) -> str:
        checksum = digest(data)
        entry = texts.setdefault(checksum, {"names": set(), "data": data})
        entry["names"].add(name)
        return checksum

    for pkg in sorted(meta.get("packages", []),
                      key=lambda row: (row["name"], row["version"], row["id"])):
        directory = Path(pkg["manifest_path"]).parent
        files = notice_files(directory)
        if pkg.get("source") and not files:
            missing.append({"name": pkg["name"], "version": pkg["version"],
                            "license": pkg.get("license") or ""})
        refs = []
        for item in files:
            data = item.read_bytes()
            refs.append({"file": item.name, "sha256": add_text(item.name, data)})
        packages.append({"name": pkg["name"], "version": pkg["version"],
                         "license": pkg.get("license") or "",
                         "source": pkg.get("source") or "workspace", "files": refs})
    assets = []
    for label, names in BUNDLED:
        for relative in names:
            path = root / relative
            if not path.is_file() or path.is_symlink():
                assets.append({"section": label, "path": relative, "missing": True})
                continue
            data = path.read_bytes()
            assets.append({"section": label, "path": relative,
                           "sha256": add_text(path.name, data)})
    return {"packages": packages, "missing": missing, "assets": assets,
            "texts": texts}


def render(report: dict) -> str:
    lines = [
        "# Third-party notices for HICS Files (Дед Пихто)",
        "",
        "Generated from the locked Cargo metadata by `scripts/collect-notices.py`.",
        "The product is licensed under GPL-3.0-or-later; see the bundled `LICENSE`.",
        "Package entries follow SPDX declarations from each manifest. Identical",
        "license texts are stored once and referenced by SHA-256.",
        "",
        "## Bundled assets",
        "",
    ]
    for item in sorted(report["assets"], key=lambda row: row["path"]):
        if item.get("missing"):
            lines.append(f"- {item['section']}: `{item['path']}` — MISSING")
        else:
            lines.append(f"- {item['section']}: `{item['path']}` — text `{item['sha256']}`")
    lines += ["", "## Rust packages", "",
              "| Package | Version | SPDX declaration | License files |",
              "|---|---|---|---|"]
    for pkg in report["packages"]:
        files = ", ".join(f"{item['file']} ({item['sha256'][:12]})"
                          for item in pkg["files"]) or "—"
        lines.append(f"| {pkg['name']} | {pkg['version']} | {pkg['license'] or '—'} | {files} |")
    if report["missing"]:
        lines += ["", "## Declared packages without a bundled license file", "",
                  "These upstream packages declare a license but ship no license text",
                  "inside the crate archive; the SPDX declaration above remains the",
                  "authoritative identifier and the package source is available from",
                  "its registry or repository.", ""]
        for item in report["missing"]:
            lines.append(f"- {item['name']} {item['version']} — {item['license'] or 'undeclared'}")
    lines += ["", "## License texts", ""]
    for checksum in sorted(report["texts"]):
        entry = report["texts"][checksum]
        names = ", ".join(sorted(entry["names"]))
        text = entry["data"].decode("utf-8", "replace").strip()
        lines += [f"### {checksum}", "", f"Used by: {names}", "", "```text", text, "```", ""]
    return "\n".join(lines) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--metadata", type=Path, help="read cargo metadata from this JSON file")
    parser.add_argument("--output", type=Path, help="write the notice bundle here")
    args = parser.parse_args()
    meta = json.loads(args.metadata.read_text(encoding="utf-8")) if args.metadata \
        else metadata(args.root)
    output = render(collect(meta, args.root))
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(output, encoding="utf-8")
    else:
        sys.stdout.write(output)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
