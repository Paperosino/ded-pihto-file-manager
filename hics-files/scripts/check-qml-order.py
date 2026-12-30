#!/usr/bin/env python3
"""Check all nine §29.5.2 QML member-order categories for all production components."""
from pathlib import Path
import re
import json
import subprocess
import sys
import tempfile

from xml.etree import ElementTree
from xml.sax.saxutils import escape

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
    # Only the full Qt AST needs lxml. CI also reads the QRC without Qt.
    from lxml import etree

    raw = subprocess.check_output([QT / "qmldom", "--dump-ast", str(path)],
                                  stderr=subprocess.DEVNULL, timeout=30).decode()
    # qmldom quotes JavaScript strings with C escapes. Raw operators such
    # as && and < invalidate XML; recovery silently discarded later members.
    def attribute(match):
        return '="' + escape(match[1], {'"': '&quot;'}) + '"'
    xml = re.sub(r'="((?:[^"\\]|\\.)*)"', attribute, raw)
    tree = etree.fromstring(xml.encode(), etree.XMLParser(huge_tree=True, resolve_entities=False))
    if tree.find(".//UiObjectInitializer") is None:
        raise ValueError(f"{path}: missing QML initializer")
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


def production_files(root):
    qml = root / "qml"
    files = sorted((qml / "Hics/Files").rglob("*.qml"))
    resources = ElementTree.parse(qml / "ui.qrc")
    packaged = sorted(qml / entry.text for entry in resources.iter("file")
                      if entry.text and entry.text.endswith(".qml"))
    inventory = json.loads((root / "tooling/qml-members-v1.json").read_text())["types"]
    expected = sorted(qml / "Hics/Files" / (name + ".qml") for name in inventory)
    if len(expected) < 67 or files != packaged or files != expected:
        raise SystemExit(f"QML inventory mismatch: contract={len(expected)}, disk={len(files)}, "
                         f"ui.qrc={len(packaged)}, disk vs contract={sorted(set(files) ^ set(expected))}, "
                         f"disk vs package={sorted(set(files) ^ set(packaged))}")
    return files


def main():
    files = production_files(ROOT)
    with tempfile.TemporaryDirectory(dir="/var/tmp") as work:
        sample = Path(work) / "Broken.qml"
        sample.write_text("import QtQuick\nItem { visible: width < 2 && height > 0; id: root }\n")
        if not inversions(sample):
            raise SystemExit("order checker failed its negative control")
    bad = []
    for path in files:
        found = inversions(path)
        if found:
            bad.append((path.name, found[:3]))
    if bad:
        print(bad, file=sys.stderr)
        raise SystemExit("QML member order inversions found")
    print(f"PASS qml order files={len(files)} categories=1..9")


if __name__ == "__main__":
    main()
