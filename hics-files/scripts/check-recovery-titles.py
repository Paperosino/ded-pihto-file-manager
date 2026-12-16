#!/usr/bin/env python3
"""Compare the persisted operation names with the localized recovery dialog."""
from pathlib import Path
import re
import xml.etree.ElementTree as ET

root = Path(__file__).resolve().parents[1]
rust = (root / "crates/hics-fm-ops/src/journal.rs").read_text()
body = rust.split('#[serde(rename_all = "snake_case")]\npub enum MutationKind {', 1)[1].split("\n}", 1)[0]
body = re.sub(r"(?m)^\s*///.*$", "", body)
kinds = set()
for line in body.strip().rstrip(",").split(","):
    variant = re.fullmatch(r'(?:#\[serde\(rename = "(\w+)"\)\]\s*)?(\w+)', line.strip())
    if not variant:
        raise SystemExit(f"unrecognized MutationKind declaration: {line!r}")
    key = variant[1] or re.sub(r"(?<!^)([A-Z])", r"_\1", variant[2]).lower()
    if key in kinds:
        raise SystemExit(f"duplicate wire name: {key}")
    kinds.add(key)
qml = (root / "qml/Hics/Files/RecoveryDialog.qml").read_text()
function = qml.split("function operationTitle(entry)", 1)[1].split("default:", 1)[0]
cases = re.findall(r'case "(\w+)": return qsTr\("([^"]+)"\)', function)
if {key for key, _ in cases} != kinds or len(cases) != len(kinds):
    raise SystemExit(f"recovery dialog and journal disagree: {kinds ^ dict(cases).keys()}")
for language in ["ru", "en"]:
    tree = ET.parse(root / f"i18n/hics-files_{language}.ts")
    catalog = {m.findtext("source"): m.findtext("translation") for m in
               tree.findall(".//context[name='RecoveryDialog']/message")}
    labels = [catalog.get(source) for _, source in cases]
    if not all(labels) or len(set(labels)) != len(kinds):
        raise SystemExit(f"{language}: ambiguous or missing recovery title: {labels}")
print(f"PASS {len(kinds)} distinct journal operations in ru/en")
