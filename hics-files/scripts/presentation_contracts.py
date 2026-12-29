"""Audit the Qt 6 code model. No expression is evaluated by this parser."""
from pathlib import Path
import json
import os
import re
import subprocess as sp
import xml.etree.ElementTree as ET

from qml_contracts import QML, module_surface

QT = Path(os.environ.get("QT_BIN_DIR", "/usr/lib/qt6/bin"))
BASE = Path("tooling/qml-members-v1.json")


def require(ok, message):
    if not ok:
        raise ValueError(message)


def parse(path):
    data = sp.check_output([QT/"qmldom", "-d", path], timeout=30)
    file = json.loads(data)["currentItem"]
    require(file["isValid"], f"{path}: invalid file")
    roots = []
    for name in sorted(file["components"]):
        for component in file["components"][name]:
            root = component["objects"][0]
            root["enums"] = component["enumerations"]
            roots.append(root)
    return roots


def objects(value):
    if isinstance(value, list):
        for item in value:
            yield from objects(item)
    elif isinstance(value, dict) and value.get("~type~") == "QmlObject":
        yield value
        yield from objects(value["children"])
        for bindings in value["bindings"].values():
            for binding in bindings:
                yield from objects(binding["value"])


def members(root):
    result = ["base " + root["name"]]
    for enum, groups in root["enums"].items():
        for item in groups[0]["values"]:
            result.append(f"enum {enum}.{item['name']}={item['value']}")
    for name, defs in root["propertyDefs"].items():
        prop = defs[0]
        flags = [key[2:] for key in ("isReadonly","isRequired","isDefaultMember","isList") if prop[key]]
        # Keep the declaration and expose the underlying public type when
        # the readonly alias has an unambiguous explicitly typed target.
        if prop["typeName"] == "alias" and prop["isReadonly"]:
            code = root["bindings"][name][0]["value"]["code"].strip()
            owner, _, field = code.partition(".")
            targets = [node for node in objects(root) if node.get("idStr") == owner]
            if len(targets) == 1 and field in targets[0]["propertyDefs"]:
                target = targets[0]["propertyDefs"][field][0]
                if target["typeName"] != "alias" and not target["isList"]:
                    result.append(" ".join(["property", name, target["typeName"], *flags]))
        result.append(" ".join(["property", name, prop["typeName"], *flags]))
    for name, methods in root["methods"].items():
        for method in methods:
            params = ",".join(p.get("typeName","") or "var" for p in method["parameters"])
            result.append(f"{method['methodType']} {name}({params}) {method['typeName'] or 'var'}")
    return sorted(result)


def compatible(old, new):
    before, after = (tuple(map(int, x["version"].split("."))) for x in (old, new))
    require(len(before) == len(after) == 3 and before[0] == after[0] == 1 and before <= after,
            "incompatible QML surface version")
    if old["types"] != new["types"]:
        require(after[1] > before[1], "new QML members require a minor bump")
    for name, entries in old["types"].items():
        current = new["types"].get(name, [])
        missing = set(entries) - set(current)
        require(not missing, f"{name}: removed or changed API {sorted(missing)}")
        for extra in set(current) - set(entries):
            require("Required" not in extra.split(), f"{name}: new required member {extra}")


def inspect_object(key, obj, roots):
    bindings = obj["bindings"]
    groups = {name.split(".")[0] for name in bindings}
    require(not {"anchors", "Layout"} <= groups, key + ": mixed geometry")
    for name, props in obj["propertyDefs"].items():
        if props[0]["isAlias"]:
            value = bindings[name][0]["value"]["code"]
            require("." in value, f"{key}: direct object alias {name}")
    delegates = [binding["value"] for binding in bindings.get("delegate", [])]
    if obj["name"] in ("Repeater", "Instantiator") and not delegates:
        delegates = obj["children"]
    for child in delegates:
        require(child.get("~type~") == "QmlObject", key + ": unverified delegate")
        base = roots.get(child["name"], {})
        props = {**base.get("propertyDefs", {}), **child["propertyDefs"]}
        required = {name for name, defs in props.items() if defs[0]["isRequired"]}
        # Menu's presentation delegate is driven by the action, not a row model.
        if child["name"] in ("HicsMenuItem", "MenuOption") and obj["name"] == "MenuControl":
            require(not re.search(r"\b(modelData|index|model)\b", str([i["value"].get("code","")
                    for b in child["bindings"].values() for i in b])), "menu relies on row context")
            continue
        require(required, f"{key}: delegate without explicit model inputs")
        for group in child["bindings"].values():
            for item in group:
                code = item["value"].get("code","") if isinstance(item["value"],dict) else ""
                for role in re.findall(r"(?<![\w.])(index|modelData|model)\b", code):
                    require(role in required, f"{key}: implicit {role}")


def snapshot():
    require(not module_surface()[1], "qmldir or type registration mismatch")
    components = {p.stem:parse(p) for p in sorted(QML.glob("*.qml"))}
    roots = {name:parts[0] for name,parts in components.items()}
    for key,parts in components.items():
        for obj in objects(parts):
            inspect_object(key, obj, roots)
    return dict(version="1.10.0",types={name:members(o) for name,o in roots.items()})


def mnemonic(text):
    # No authored accelerators in this release. Do not silently duplicate a
    # translated Alt key. A literal ampersand in a control is escaped as &&.
    require(not re.search(r"&[^\s&]", text.replace("&&","")), "mnemonic: "+text[:70])


def catalogs():
    for path in Path("i18n").glob("*.ts"):
        for tag in ET.parse(path).iter():
            if tag.tag in ("source","translation","numerusform") and tag.text:
                mnemonic(tag.text)
    for path in QML.glob("*.qml"):
        for literal in re.findall(r'\b(?:text|title)\s*:\s*"([^"]*)"', path.read_text()):
            mnemonic(literal)


def names(text):
    # Test attributes only. Helpers such as test_request() are not libtest cases.
    tests = re.findall(r'#\[(?:(?:tokio|async_std)::)?test(?:\([^\]]*\))?\]\s*'
                       r'(?:#\[[^\]]+\]\s*)*(?:async\s+)?fn\s+(\w+)',text)
    for name in tests:
        require("_" in name and not re.fullmatch(r"(test_.*|[a-z]+_and_[a-z]+|(?:case|req|issue|bug)_?\d+)",name),
                f"describe the behaviour: {name}")
    return len(tests)


def rationale(text):
    for line in text.splitlines():
        if line.lstrip().startswith("//"):
            require(not re.search(r"\b(раньше|было так|добавил[аи]? \w+ \d+\.|previously (the|we)|"
                                  r"used to (call|be|skip|write|fail|name)|formerly (the|we)|added by)\b",
                                  line, re.I), "historical comment: "+line[:120])


def test_theme():
    import tempfile
    with tempfile.TemporaryDirectory() as work:
        imports = Path(work)/"Hics"
        imports.mkdir()
        (imports/"Test").symlink_to(Path("tests/qml").resolve())
        for lang, locale, style in (("ru","ru_RU.UTF-8","Fusion"),("en","en_US.UTF-8","Material")):
            env = dict(os.environ, LC_ALL=locale, QT_FORCE_STDERR_LOGGING="1",
                       QT_QUICK_BACKEND="software", QT_QUICK_CONTROLS_STYLE=style)
            output = sp.check_output([QT/"qmltestrunner", "-platform", "offscreen", "-input",
                "tests/qml", "-import",work,"-import",QML.parents[1],
                "-translation",Path(f"i18n/hics-files_{lang}.qm").resolve(),"-o","-,txt"],
                text=True,env=env,stderr=sp.STDOUT,timeout=60)
            for test in ("test_fixed_theme","test_plural_categories"):
                require(f"BatchEstimate::{test}()" in output, output)
            require("0 failed, 0 skipped" in output and "QWARN" not in output, output)
            print("PASS QtTest",lang,style)


def rejects(f, *args):
    try:
        f(*args)
    except ValueError:
        return
    raise AssertionError("missed invalid input in "+f.__name__)


def main():
    import tempfile
    catalogs()
    mnemonic("Bread && butter")
    rejects(mnemonic,"&Open")
    rejects(mnemonic,"&Файл")
    print("PASS KBD-071")
    total = 0
    for folder in (Path("crates"),QML):
        for path in folder.rglob("*"):
            if path.suffix not in (".rs",".qml",".cpp",".h",".inc"):
                continue
            text = path.read_text()
            rationale(text)
            if path.suffix == ".rs":
                total += names(text)
    require(total >= 1400, f"test discovery incomplete: {total}")
    rejects(names, "#[tokio::test]\nasync fn test_123() {}")
    rejects(rationale, "// Previously we used a timer.")
    print("Rust tests",total)
    print("PASS ENG-045")
    print("PASS ENG-096")
    actual = snapshot()
    with tempfile.TemporaryDirectory() as work:
        path = Path(work)/"Broken.qml"
        for fragment in ("anchors.fill: parent; Layout.fillWidth: true",
                         "property alias leak: self",
                         "delegate: Text { text: modelData }",
                         "delegate: Text { required property int index; text: modelData }"):
            path.write_text("import QtQuick\nimport QtQuick.Layouts\nListView { id: self; "+fragment+" }\n")
            root = parse(path)[0]
            rejects(inspect_object, "Broken", root, {})
    print("PASS ENG-076")
    print("PASS ENG-080")
    print("PASS ENG-082")
    base = json.loads(BASE.read_text())
    compatible(base,actual)
    require(actual == base, "update API inventory and bump minor for additions")
    broken = dict(actual,types={**actual["types"],"FilePicker":[]})
    rejects(compatible, base, broken)
    print("PASS UX-021")
    test_theme()
    print("PASS TEST-075")
    print("PASS I18N-009")
    files = sorted(QML.glob("*.qml"))
    require(len(files) >= 67 and {path.stem for path in files} == set(base["types"]),
            "production QML files differ from reviewed member inventory")
    for path in files:
        formatted = sp.check_output([QT/"qmlformat", "-s", "qmlformat.ini", str(path)], timeout=30)
        require(formatted == path.read_bytes(), f"{path}: not qmlformat canonical")
    print("PASS ENG-074")


def compare_base(revision):
    require(re.fullmatch("[0-9a-f]{40}",revision), "invalid base revision")
    ref = "hics-files/" + str(BASE)
    if not sp.check_output(["git","ls-tree","--full-tree",revision,"--",ref]):
        # Bootstrap only. Check the original registry for removed types.
        prior = sp.check_output(["git","show",revision+":hics-files/tooling/qml-api-v1.txt"],text=True)
        require(set(prior.splitlines()) <= set(Path("tooling/qml-api-v1.txt").read_text().splitlines()),
                "removed existing exports")
        return
    old = json.loads(sp.check_output(["git","show",revision+":"+ref]))
    compatible(old, json.loads(BASE.read_text()))


if __name__ == "__main__":
    import sys
    if sys.argv[1:] == ["--export-compatible"]:
        candidate = snapshot()
        compatible(json.loads(BASE.read_text()), candidate)
        print(json.dumps(candidate, indent=2, ensure_ascii=False))
    elif len(sys.argv) == 3 and sys.argv[1] == "--compare-base":
        compare_base(sys.argv[2])
    else:
        main()
