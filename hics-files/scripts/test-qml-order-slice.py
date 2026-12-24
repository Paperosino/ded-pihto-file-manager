#!/usr/bin/env python3
"""Check all nine §29.5.2 categories for a specified ordinary QML slice."""
import argparse
import os
from pathlib import Path
import subprocess as sp
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser()
parser.add_argument("--source", type=Path, default=ROOT / "qml/Hics/Files")
parser.add_argument("--before", type=Path, help="compare stable category-normalized AST and exact comments to pre-reorder files")
args = parser.parse_args()
qt = Path(os.environ.get("QT_BIN_DIR", "/usr/lib/qt6/bin"))
FILES = ("EmptyState.qml", "ToolbarButton.qml")


def name(node):
    qualified = node.find("./Node/UiQualifiedId")
    result = []
    while qualified is not None:
        result.append(qualified.get("name"))
        qualified = qualified.find("./Node/UiQualifiedId")
    return ".".join(result)


def category(node):
    if node.tag == "UiPublicMember":
        if node.get("type") == "Signal":
            return 4, node.get("name")
        if node.get("type") == "Property":
            return (2 if node.get("isRequired") == "true" else 3), node.get("name")
    if node.tag == "UiSourceElement" and node.find("./Node/FunctionDeclaration") is not None:
        return 5, "function"
    if node.tag in ("UiScriptBinding", "UiObjectBinding", "UiArrayBinding"):
        key = name(node)
        if key == "id":
            return 1, key
        if key.split(".")[-1] in ("states", "transitions"):
            return 9, key
        last = key.split(".")[-1]
        if last.startswith("on") and len(last) > 2 and last[2].isupper():
            return (6.1 if key.startswith("Component.") else 6), key
        if node.tag == "UiObjectBinding" and node.get("hasOnToken") == "true":
            return 8, key
        return 7, key
    if node.tag in ("UiObjectDefinition", "UiInlineComponent"):
        key = name(node)
        # Lowercase grouped property (e.g. anchors) is an inherited binding.
        if node.tag == "UiObjectDefinition" and key and key[0].islower():
            return 7, key
        return 8, key or node.tag
    raise ValueError(f"unclassified QML AST member: {node.tag}")


def ast(path):
    return ET.fromstring(sp.check_output([qt / "qmldom", "--dump-ast", path], stderr=sp.DEVNULL, timeout=30))

def normalize(node):
    # Preserve values, order within every category and all JavaScript AST nodes.
    # Drop only source location tokens. Stable sorting is used solely for each
    # object's member list, never general JS expressions or statement lists.
    attrs = tuple(sorted((k, v) for k, v in node.attrib.items() if not k.endswith("Token")))
    children = list(node)
    if node.tag == "UiObjectMemberList":
        children.sort(key=lambda member: category(member[0])[0] if member.tag == "Node" else 8)
    return node.tag, attrs, tuple(normalize(child) for child in children)

def comments(path):
    return sorted(line.strip() for line in path.read_text().splitlines() if line.strip().startswith("//"))

def check(path):
    tree = ast(path)
    count = 0
    errors = []
    for obj in tree.iter("UiObjectInitializer"):
        count += 1
        previous = (0, "")
        for member in obj.findall("./Node/UiObjectMemberList/Node/*"):
            current = category(member)
            if current[0] < previous[0]:
                errors.append(f"{obj.get('lbraceToken')}: {current[1]} category {current[0]} after {previous[1]} category {previous[0]}")
            if current[0] > previous[0]:
                previous = current
    return count, errors


failed = False
for file in FILES:
    count, errors = check(args.source / file)
    print(f"{file}: {count} objects, {len(errors)} order inversions")
    for error in errors:
        print(error)
    failed |= bool(errors)
    if args.before:
        before, after = args.before / file, args.source / file
        same = normalize(ast(before)) == normalize(ast(after)) and comments(before) == comments(after)
        print(f"{file}: category-normalized AST and exact comments equal: {same}")
        failed |= not same
raise SystemExit(int(failed))
