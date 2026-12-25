#!/usr/bin/env python3
"""Check all nine §29.5.2 QML member-order categories for all production components."""
from pathlib import Path
import subprocess
import sys
import tempfile

from lxml import etree

ROOT = Path(__file__).resolve().parents[1]
QT = Path("/usr/lib/qt6/bin")


def name(node):
    qualified = node.find("./Node/UiQualifiedId")
    parts = []
    while qualified is not None:
        parts.append(qualified.get("name"))
        qualified = qualified.find("./Node/UiQualifiedId")
    return ".".join(parts)


def category(node):
    if node.tag == "UiPublicMember":
        if node.get("type") == "Signal":
            return 4
        if node.get("type") == "Property":
            return 2 if node.get("isRequired") == "true" else 3
    if node.tag == "UiEnumDeclaration":
        return 5
    if node.tag == "UiSourceElement" and node.find("./Node/FunctionDeclaration") is not None:
        return 5
    if node.tag in ("UiScriptBinding", "UiObjectBinding", "UiArrayBinding"):
        key = name(node)
        if key == "id":
            return 1
        if key.split(".")[-1] in ("states", "transitions"):
            return 9
        last = key.split(".")[-1]
        if last.startswith("on") and len(last) > 2 and last[2].isupper():
            return 6
        if node.tag == "UiObjectBinding" and node.get("hasOnToken") == "true":
            return 8
        return 7
    if node.tag in ("UiObjectDefinition", "UiInlineComponent"):
        key = name(node)
        if node.tag == "UiObjectDefinition" and key and key[0].islower():
            return 7
        return 8
    return 10


def inversions(path):
    raw = subprocess.check_output([QT / "qmldom", "--dump-ast", str(path)], stderr=subprocess.DEVNULL)
    tree = etree.fromstring(raw, etree.XMLParser(recover=True, huge_tree=True))
    result = []
    for obj in tree.iter("UiObjectInitializer"):
        previous = 0
        for member in obj.findall("./Node/UiObjectMemberList/Node/*"):
            current = category(member)
            if current and current < previous:
                result.append((previous, current, member.tag))
            elif current > previous:
                previous = current
    return result


def main():
    files = sorted((ROOT / "qml/Hics/Files").glob("*.qml"))
    if len(files) != 62:
        raise SystemExit(f"expected 62 production QML files, found {len(files)}")
    bad = []
    for path in files:
        found = inversions(path)
        if found:
            bad.append((path.name, found[:3]))
    if bad:
        print(bad, file=sys.stderr)
        raise SystemExit("QML member order inversions found")
    with tempfile.TemporaryDirectory(dir="/var/tmp/dpfm/tmp") as work:
        sample = Path(work) / "Broken.qml"
        sample.write_text("import QtQuick\nItem { property int value: 1; id: root }\n")
        if not inversions(sample):
            raise SystemExit("order checker failed its negative control")
    print(f"PASS qml order files={len(files)} categories=1..9")


if __name__ == "__main__":
    main()
