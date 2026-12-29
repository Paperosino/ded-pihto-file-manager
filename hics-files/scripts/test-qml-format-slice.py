#!/usr/bin/env python3
"""Check canonical formatting and exact AST/catalog equivalence for the ordinary slice."""
import argparse
import os
import re
from pathlib import Path
import subprocess as sp
import tempfile
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser()
parser.add_argument("--source", type=Path, default=ROOT / "qml/Hics/Files")
parser.add_argument("--before", type=Path, help="original pre-format component directory")
parser.add_argument("--all", action="store_true", help="compare every production component")
args = parser.parse_args()
qt = Path(os.environ.get("QT_BIN_DIR", "/usr/lib/qt6/bin"))
files = ("EmptyState.qml", "ToolbarButton.qml", "MaterialIcon.qml", "MenuPlate.qml", "HicsMenuItem.qml", "Motion.qml", "Theme.qml")


if args.all:
    def components(directory):
        return sorted(p.name for p in directory.glob("*.qml"))
    files = components(ROOT / "qml/Hics/Files")
    if not files or any(components(d) != files for d in (args.source, args.before) if d):
        parser.error("component inventory differs from the production module")


def ast(path):
    raw = sp.check_output([qt / "qmldom", "--dump-ast", path], stderr=sp.DEVNULL, timeout=30)
    # qmldom emits XML-like attributes with C escapes and raw < and &.
    # Encode bytes losslessly, including even/odd runs of backslashes.
    # Fail on malformed markup instead of dropping nodes via recovery.
    raw = re.sub(rb'="((?:[^"\\]|\\.)*)"', lambda m: b'="' + m[1].hex().encode() + b'"', raw)
    tree = ET.fromstring(raw)
    def shape(node):
        # Do not normalize object/JS order, token values, names or statements.
        attrs = tuple(sorted((k, v) for k, v in node.attrib.items() if not k.endswith("Token")))
        return node.tag, attrs, tuple(shape(child) for child in node)
    return shape(tree)


def comments(path):
    source = path.read_text()
    if "/*" in source:
        raise ValueError(f"{path}: block comment requires review")
    return [line.strip() for line in source.splitlines() if line.strip().startswith("//")]


def catalog(directory, output):
    sp.check_call([qt / "lupdate", *[directory / name for name in files], "-no-obsolete", "-ts", output], stdout=sp.DEVNULL, timeout=30)
    return sorted((ctx.findtext("name"), m.findtext("source"), m.findtext("comment") or "", m.findtext("extracomment") or "", m.get("numerus") or "")
                  for ctx in ET.parse(output).getroot().findall("context") for m in ctx.findall("message"))


failed = False
for name in files:
    path = args.source / name
    formatted = sp.check_output([qt / "qmlformat", "-s", ROOT / "qmlformat.ini", path], timeout=30)
    exact = formatted == path.read_bytes()
    print(f"{name}: formatter exact bytes: {exact}")
    failed |= not exact
    if args.before:
        orig = args.before / name
        same = ast(orig) == ast(path) and comments(orig) == comments(path)
        print(f"{name}: exact AST excluding locations + comments: {same}")
        failed |= not same
if args.before:
    scratch = Path(os.environ.get("TMPDIR", "/var/tmp/dpfm/tmp")).resolve(strict=True)
    if any(p in scratch.parents or p == scratch for p in (Path("/tmp"), Path("/dev/shm"))):
        parser.error("private disk-backed TMPDIR required")
    mount = sp.check_output(["findmnt", "-n", "-o", "FSTYPE", "-T", scratch], text=True).split()
    if not mount or any(kind in ("tmpfs", "ramfs") for kind in mount):
        parser.error("private disk-backed TMPDIR required")
    with tempfile.TemporaryDirectory(prefix="qml-format-slice-", dir=scratch) as work:
        before = catalog(args.before, Path(work) / "before.ts")
        after = catalog(args.source, Path(work) / "after.ts")
        print(f"lupdate semantic keys: {len(before)}, equality: {before == after}")
        failed |= before != after
raise SystemExit(int(failed))
