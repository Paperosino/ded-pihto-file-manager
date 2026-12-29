"""Public Qt Quick surface and publication checks for chapter 04 and 11."""
from pathlib import Path
import re
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
QT = ROOT / "crates/hics-fm-qt"
QML = ROOT / "qml/Hics/Files"
MANIFEST = ROOT / "tooling/qml-api-v1.txt"


def module_surface():
    resources = {node.attrib["alias"]: node.text for node in ET.parse(ROOT / "qml/ui.qrc").iter("file")
                 if "alias" in node.attrib}
    names = []
    problems = []
    files = {p.name for p in QML.glob("*.qml")}
    for line in (QML / "qmldir").read_text().splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        decl = re.fullmatch(r"(singleton )?(\w+) (1\.\d+) (\w+\.qml)", line)
        if not decl:
            problems.append(f"unexpected qmldir declaration {line}")
            continue
        singleton, name, version, file = decl.groups()
        if (file != f"{name}.qml" or file not in files
                or resources.get(file) != f"Hics/Files/{file}"):
            problems.append(f"{name}: mismatched, duplicate or unbundled QML type")
            continue
        files.remove(file)
        if bool(singleton) != ("pragma Singleton" in (QML / file).read_text()):
            problems.append(f"{file}: singleton mismatch")
        names.append(f"Hics.Files {version} {name} {'singleton' if singleton else 'qml'}")
    problems.extend(f"{file} missing from qmldir" for file in sorted(files))
    build = (QT / "build.rs").read_text()
    if build.count('::new_qml_module(') != 1 or 'QmlModule::new("Hics.Files")' not in build:
        problems.append("expected one Hics.Files registration in build.rs")
    for path in sorted((QT / "src").rglob("*.rs")):
        source = path.read_text()
        if "#[qml_element]" not in source:
            continue
        if f'"{path.relative_to(QT)}"' not in build:
            problems.append(f"{path.name}: missing CXX-Qt registration")
        types = re.findall(r'#\[qml_element\](?:(?!#\[qml_element\]).)*?\btype\s+(\w+)\s*=', source, re.S)
        if len(types) != source.count("#[qml_element]"):
            problems.append(f"{path.name}: unresolved exported Rust type")
        names.extend(f"Hics.Files 1.0 {t} rust" for t in types)
    for path in sorted((QT / "cpp").rglob("*")):
        if path.suffix not in (".cpp", ".h", ".hpp", ".inc", ".cc"):
            continue
        source = path.read_text()
        if not re.search(r"\bqmlRegister\w*\s*[<(]", source):
            continue
        if path != QT / "cpp/application.cpp":
            problems.append(f"{path.name}: registration outside application.cpp")
        entries = re.findall(r'qmlRegisterType<[^>]+>\("([^"]+)",\s*([^,]+),\s*([^,]+),\s*"(\w+)"\)', source)
        if len(entries) != source.count("qmlRegisterType<"):
            problems.append(f"{path.name}: unversioned native type")
        names.extend(f"{uri} {major}.{minor} {name} cpp" for uri, major, minor, name in entries)
    if len(set(names)) != len(names):
        problems.append("duplicate module export")
    return sorted(names), problems


def check_exports(names, previous):
    return [f"ARC-042 removed v1 export: {item}" for item in sorted(set(previous)-set(names))]


def qml_io(text):
    return re.search(r'\b(?:XMLHttpRequest|FileDialog|FolderDialog|FileSystemModel|FolderListModel|'
                     r'QProcess|Process(?=\s*[{(])|WebSocket|WebEngineView|WorkerScript|LocalStorage|'
                     r'Qt\s*\.\s*(?:openUrlExternally|include|createComponent|createQmlObject))\b'
                     r'|\bsource\s*:\s*["\x27](?:file:|https?:|ftp:|/)', text)


def publication_problems(shim, listing):
    errors = []
    for name in ("update_selection", "reorder_rows", "update_rows", "patch_rows", "clear_rows", "append_rows"):
        if not re.search(r"FolderModelShim::"+name+r"\([^{}]*\)\s*\{\s*requireGuiThread\(this\);", shim):
            errors.append(f"UI-040 unguarded model mutation {name}")
    helper = listing.partition("fn listing_batches<T>")[2].split("\n}", 1)[0]
    if not re.search(r"const LIMIT: usize = 1024;.*?entries\.len\(\) <= LIMIT.*?"
                     r"rest\.by_ref\(\)\.take\(LIMIT\)\.collect\(\)", helper, re.S):
        errors.append("UI-010 listing batch cap or split missing")
    if not re.search(r"let mut batches = listing_batches\(entries\);.*?batches\.next\(\).*?"
                     r"oneshot::channel\(\).*?\.queue\(.*?require_gui_thread\(\).*?"
                     r"append_batch\(entries, batch, total\);.*?"
                     r"append_rows\(.*?ack\.send\(\(\)\).*?tokio::select!\s*\{[^{}]*"
                     r"cancellation\.cancelled\(\)\s*=>\s*return,[^{}]*"
                     r"result\s*=\s*received\s*=>\s*if\s+result\.is_err\(\)\s*\{\s*return;"
                     r"\s*\}\s*\}\s*next_delivery\s*=\s*Some\([^;]*from_millis\(16\)", listing, re.S):
        errors.append("UI-010/041/042 listing lost queued publication or backpressure")
    return errors


def audit():
    names, problems = module_surface()
    for path in QML.glob("*.qml"):
        if re.search(r"""["'`](?:file://|/(?:home|tmp|var|etc|usr|run)/)""", path.read_text()):
            problems.append(f"ENG-073 {path.name}: use the model for local file locations")
    problems.extend(check_exports(names, MANIFEST.read_text().splitlines()))
    problems.extend(publication_problems((QT / "cpp/folder_model_shim.cpp").read_text(),
                                         (QT / "src/model/listing.rs").read_text()))
    return problems
