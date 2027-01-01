"""REQ-ARC-041 source inventory. --strict fails on missing C++ macros."""
import argparse
import json
import subprocess
import tempfile
import qml_tooling
from pathlib import Path
import re
import sys
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
QT = ROOT / "crates/hics-fm-qt"
UI = ROOT / "qml/Hics/Files"
RUST = set("""BatchRenameModel SearchModel StorageModel DetailColumns PropertiesModel
FolderModel TrashModel PreferencesModel RecoveryModel PlacesModel PasteJob PreviewModel
FileActivation CopyJob FolderComparison""".split())
BLOBS = {"BlobGroup", "BlobShape", "BlobInvertedRect"}
NATIVE = {"OwnershipClient", "ThumbnailItem", "MenuControl", "PassiveTapObserver", "FilenamePastePolicy"}
ALIASES = {"BatchRenameModel", "SearchModel", "StorageModel"}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def compare(actual, expected, label):
    require(len(actual) == len(set(actual)), f"{label}: duplicate")
    found = set(actual)
    require(found == expected,
            f"{label}: missing {sorted(expected - found)}, extra {sorted(found - expected)}")


def sources():
    files = [QT / "build.rs", QT / "cpp/application.cpp", ROOT / "qml/ui.qrc",
             UI / "qmldir", *UI.glob("*.qml"), *(QT / "src").rglob("*.rs"),
             *(QT / "cpp").rglob("*.h")]
    return {path: path.read_text(encoding="utf-8") for path in files}


def inspect(data):
    qml = {p.stem: body for p, body in data.items() if p.suffix == ".qml"}
    require(qml, "empty QML directory")
    entries = []
    for line in data[UI / "qmldir"].splitlines():
        if line.strip():
            entries.append(" ".join(line.split()))
    expected = set()
    for name, body in qml.items():
        singleton = re.search(r"(?m)^\s*pragma\s+Singleton\b", body)
        expected.add(("singleton " if singleton else "") + f"{name} 1.0 {name}.qml")
    compare(entries, expected, "qmldir")
    xml = ET.fromstring(data[ROOT / "qml/ui.qrc"])
    resources = [(f.get("alias", ""), f.text or "")
                 for f in xml.findall("./qresource[@prefix='/hics/files']/file")
                 if f.get("alias", "").endswith(".qml") or f.get("alias") == "qmldir"
                 or (f.text or "").endswith((".qml", "/qmldir"))]
    aliases = {"qmldir"} | {name + ".qml" for name in qml}
    compare(resources, {(a, "Hics/Files/" + a) for a in aliases}, "ui.qrc")

    build = re.sub(r"//[^\n]*", "", data[QT / "build.rs"])
    module = re.search(r'::new_qml_module\(\s*cxx_qt_build::QmlModule::new\("Hics\.Files"\)'
                       r'.*?\.files\(\[(.*?)\]\)', build, re.S)
    require(module and '.qrc("../../qml/ui.qrc")' in build, "build.rs: module or qrc")
    rust_files = re.findall(r'"([^"]+\.rs)"', module[1])
    rust, macros = [], []
    for path, body in data.items():
        if path.suffix not in {".rs", ".h"}:
            continue
        body = re.sub(r"//[^\n]*|/\*.*?\*/", "", body, flags=re.S)
        if path.suffix == ".rs":
            for attrs, name in re.findall(
                    r"((?:#\[[^\]]+\]\s*)*)type\s+(\w+)\s*=\s*super::", body):
                require("#[qobject]" in attrs and "#[qml_element]" in attrs,
                        f"{name}: missing CXX-Qt attributes")
                require(rust_files.count(str(path.relative_to(QT))) == 1,
                        f"{name}: build.rs rust_files")
                rust.append(name)
        else:
            for name, block in re.findall(r"class\s+(\w+)\s*:[^{;]+\{([^}]*)", body):
                if re.search(r"\bQML_ELEMENT\b", block) or re.search(
                        rf"\bQML_NAMED_ELEMENT\s*\(\s*{name}\s*\)", block):
                    macros.append(name)
    compare(rust, RUST, "Hics.Files")
    compare(macros, BLOBS | (NATIVE & set(macros)), "C++ macros")
    app = re.sub(r"//[^\n]*|/\*.*?\*/", "", data[QT / "cpp/application.cpp"], flags=re.S)
    registrations = re.findall(
        r'qmlRegisterType\s*<([\w:]+)>\s*\(\s*"([^"]+)"\s*,[^,]+,[^,]+,\s*"(\w+)"\s*\)', app)
    require(len(registrations) == len(re.findall(r"\bqmlRegisterType\b", app)),
            "unparsed qmlRegisterType")
    compare(registrations,
            {("dpfm::blobs::" + n, "Hics.Blobs", n) for n in BLOBS}
            | {("hics::" + n, "Hics.Native", n) for n in NATIVE | ALIASES},
            "qmlRegisterType")
    return sorted(qml), sorted(rust), sorted(registrations), sorted(NATIVE - set(macros))


def self_test(data):
    for path, old, new, diagnostic in [
        (UI / "qmldir", "singleton Theme", "Theme", "qmldir"),
        (UI / "qmldir", "Motion.qml", "Motion.qml\nsingleton Motion 1.0 Motion.qml", "duplicate"),
        (ROOT / "qml/ui.qrc", 'alias="Theme.qml"', 'alias="Other.qml"', "ui.qrc"),
        (QT / "build.rs", '"src/model.rs"', '"src/other.rs"', "rust_files"),
        (QT / "src/properties.rs", "#[qml_element]", "// #[qml_element]", "DetailColumns"),
        (QT / "cpp/blobs/blobshape.h", "QML_ELEMENT", "// QML_ELEMENT", "C++ macros"),
        (QT / "cpp/application.cpp", '"Hics.Blobs"', '"Other"', "qmlRegisterType"),
    ]:
        require(old in data[path], f"stale fixture: {old}")
        try:
            inspect({**data, path: data[path].replace(old, new)})
        except ValueError as error:
            require(diagnostic in str(error), f"unexpected error: {error}")
        else:
            raise ValueError(f"mutation survived: {old}")
    module = "module Hics.Files\ntypeinfo plugin.qmltypes\n"
    exports = "".join(f'exports: ["Hics.Files/{name} 1.0"]\n' for name in sorted(RUST))
    generated_exports(module, exports)
    for directory, types in ((module.replace("plugin.", "old."), exports),
                             (module, exports.replace("CopyJob", "Removed")),
                             (module, exports + exports)):
        try:
            generated_exports(directory, types)
        except ValueError:
            continue
        raise ValueError("invalid generated QML manifest accepted")
    print("10 negative checks passed")
    fixtures = [f'class {n} : public QObject {{ Q_CLASSINFO("QML.Element", "{n}") }};'
                for n in sorted(RUST)]
    classinfo_exports(fixtures)
    for broken in (fixtures[1:], fixtures + fixtures[:1],
                   [fixtures[0].replace('", "', '", "Wrong')] + fixtures[1:]):
        try:
            classinfo_exports(broken)
        except ValueError:
            continue
        raise ValueError("invalid CXX-Qt element survived")
    named = [f'class {n} : public QObject {{ QML_NAMED_ELEMENT({n}) }};' for n in sorted(RUST)]
    classinfo_exports(named)
    for broken in (named[1:], named + named[:1],
                   [re.sub(r'QML_NAMED_ELEMENT\(\w+\)', 'QML_NAMED_ELEMENT(Wrong)', named[0])] + named[1:]):
        try:
            classinfo_exports(broken)
        except ValueError:
            continue
        raise ValueError("invalid named CXX-Qt element survived")
    print("3 negative QML_NAMED_ELEMENT checks passed")
    print("3 negative classinfo checks passed")


def generated_exports(qmldir, types):
    lines = [line.strip() for line in qmldir.splitlines()]
    require(lines.count("module Hics.Files") == 1 and
            [line for line in lines if line.startswith("typeinfo ")] == ["typeinfo plugin.qmltypes"],
            "missing generated Hics.Files module or typeinfo")
    blocks = re.findall(r"^\s*exports:\s*(\[[^\]]*\])", types, re.M)
    exports = [name for block in blocks for name in json.loads(block)]
    compare(exports, {"Hics.Files/" + name + " 1.0" for name in RUST}, "generated Hics.Files")


def cargo_module(stream):
    # Only use this invocation's build script. Previous targets may still exist.
    matches = []
    finished = False
    for line in stream:
        row = json.loads(line)
        if row.get("reason") == "build-finished":
            finished = row.get("success") is True
        if row.get("reason") == "build-script-executed" and re.search(
                r"/hics-fm-qt#(?:hics-fm-qt@)?[0-9]", row["package_id"]):
            matches.append(Path(row["out_dir"]))
    require(finished and len(matches) == 1, "need a successful build and one hics-fm-qt output")
    return matches[0]


def classinfo_exports(headers):
    # CXX-Qt emits the expansion of QML_NAMED_ELEMENT directly. Pair each
    # value with its own class so that a swap cannot pass a set comparison.
    names = []
    for header in headers:
        clean = re.sub(r"//[^\n]*|/\*.*?\*/", "", header, flags=re.S)
        for name, body in re.findall(r"class\s+(\w+)\s*:[^{;]+\{([^}]*)", clean):
            elements = re.findall(r'Q_CLASSINFO\s*\(\s*"QML\.Element"\s*,\s*"(\w+)"\s*\)', body)
            elements += re.findall(r'QML_NAMED_ELEMENT\s*\(\s*(\w+)\s*\)', body)
            for value in elements:
                require(value == name, f"QML.Element: {name} exports {value}")
                names.append(name)
    compare(names, RUST, "generated QML.Element")


def check_output(out, destination, registrar):
    headers = out / "cxxqtbuild/include/hics-fm-qt/src"
    classinfo_exports(path.read_text() for path in headers.rglob("*.cxxqt.h"))
    print("Verified named CXX-Qt elements:", len(RUST))
    root = out / "qt-build-utils/qml_modules/Hics/Files"
    generated_exports((root / "qmldir").read_text(), (root / "plugin.qmltypes").read_text())
    version = subprocess.check_output(["pkg-config", "--modversion", "Qt6Core"], text=True)
    qt = tuple(map(int, version.strip().split(".")[:2]))
    qml_tooling.generate(out, destination, registrar, qt)
    check_installed(destination, qt)


def check_installed(destination, qt):
    app = (QT / "cpp/application.cpp").read_text()
    versions = re.findall(r'qmlRegisterType<hics::(\w+)>\("Hics.Native",\s*QT_VERSION_MAJOR,\s*QT_VERSION_MINOR,', app)
    compare(versions, NATIVE | ALIASES, "Hics.Native manual version")
    for name, names, major in (("Blobs", BLOBS, 1), ("Native", NATIVE | ALIASES, qt[0]),
                               ("Files", RUST, 1)):
        path = destination / "Hics" / name
        uri = "Hics." + name
        require((path / "qmldir").read_text().splitlines() ==
                ["module " + uri, "typeinfo plugin.qmltypes"], f"invalid {uri} typeinfo")
        items = qml_tooling.exports(path / "plugin.qmltypes")
        minor = qt[1] if name == "Native" else 0
        compare(items, {f"{uri}/{item} {major}.{minor}" for item in names}, uri + " metadata")



def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--strict", action="store_true")
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--cargo-json", action="store_true", help="read cargo build JSON on stdin")
    parser.add_argument("--out-dir", type=Path, help="exact OUT_DIR from the Qt build script")
    parser.add_argument("--installed", type=Path, help="verify installed import root without regenerating it")
    parser.add_argument("--destination", type=Path)
    parser.add_argument("--registrar", default="qmltyperegistrar")
    args = parser.parse_args()
    if args.installed and (args.out_dir or args.cargo_json or args.destination):
        parser.error("--installed cannot regenerate metadata")
    data = sources()
    qml, rust, registrations, missing = inspect(data)
    if args.self_test:
        self_test(data)
    print(f"qmldir + qrc ({len(qml)}):", *qml)
    print(f"Hics.Files CXX-Qt ({len(rust)}):", *rust)
    for cls, uri, name in registrations:
        print(f"{uri}.{name} <- {cls}")
    print("Missing C++ macros:", *missing)
    out = cargo_module(sys.stdin) if args.cargo_json else args.out_dir
    if args.installed:
        version = subprocess.check_output(["pkg-config", "--modversion", "Qt6Core"], text=True)
        check_installed(args.installed, tuple(map(int, version.strip().split(".")[:2])))
        print("Verified installed exports:", len(rust) + len(registrations))
    elif out:
        if args.destination:
            check_output(out, args.destination, args.registrar)
        else:
            with tempfile.TemporaryDirectory(dir=out) as tmp:
                check_output(out, Path(tmp), args.registrar)
        print("Verified tooling exports:", len(rust) + len(registrations))
    else:
        print("Native exports with unchecked generated qmldir:", len(rust) + len(registrations))
    return int(args.strict and bool(missing))


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, ET.ParseError) as error:
        sys.exit(str(error))
