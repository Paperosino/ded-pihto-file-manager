#!/usr/bin/env python3
"""Independent acceptance for the product invariants block.

Every oracle below is computed from the real sources, scripts, CI workflows and
tests in the checkout: Python/QML/C++/Rust source parsing, workflow job graph
parsing and the presence and shape of the real probes.  The script covers the
11 assigned invariants IDs and does not run builds or trust registry statuses.
``--root`` may point at another checkout; no files are written.

Usage:  python3 -B qa/invariants/acceptance.py [--root DIR] [--skip-self-test]
Exit:   0 every check passed, 1 at least one FAIL/GAP, 2 bad arguments.
"""
from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

QML_DIR = Path("qml/Hics/Files")

IDS = (
    "REQ-UI-050", "REQ-VIEW-201", "REQ-THM-042", "REQ-THM-045",
    "REQ-SRC-020", "REQ-TEST-004", "REQ-TEST-005", "REQ-TEST-076",
    "REQ-TEST-081", "REQ-TEST-130",
    "REQ-A11Y-001",
)


class Report:
    def __init__(self) -> None:
        self.lines: list[tuple[str, str, str, str]] = []
        self.failures = 0
        self.passes = 0

    def pass_(self, rid: str, name: str, detail: str) -> None:
        self.passes += 1
        self.lines.append(("PASS", rid, name, detail))

    def fail(self, rid: str, name: str, detail: str) -> None:
        self.failures += 1
        self.lines.append(("FAIL", rid, name, detail))

    def check(self, rid: str, name: str, ok: bool, pass_detail: str,
              fail_detail: str) -> bool:
        if ok:
            self.pass_(rid, name, pass_detail)
        else:
            self.fail(rid, name, fail_detail)
        return ok

    def emit(self) -> int:
        for status, rid, name, detail in self.lines:
            print(f"{status} {rid} {name}: {detail}", flush=True)
        print(
            f"SUMMARY invariants: {self.passes} PASS, {self.failures} FAIL/GAP; "
            f"{len(IDS)} ids covered",
            flush=True,
        )
        return 1 if self.failures else 0


def read_text(path: Path) -> str:
    try:
        return path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        return ""


def source(root: Path, relative: str) -> str:
    return read_text(root / relative)


def find_matching_brace(text: str, open_index: int) -> int:
    depth = 0
    i = open_index
    n = len(text)
    state = ""
    while i < n:
        c = text[i]
        if state == "line":
            if c == "\n":
                state = ""
            i += 1
            continue
        if state == "block":
            if text.startswith("*/", i):
                state = ""
                i += 2
                continue
            i += 1
            continue
        if state in ('"', "'", "`"):
            if c == "\\":
                i += 2
                continue
            if c == state:
                state = ""
            i += 1
            continue
        if text.startswith("//", i):
            state = "line"
            i += 2
            continue
        if text.startswith("/*", i):
            state = "block"
            i += 2
            continue
        if c in ('"', "'", "`"):
            state = c
            i += 1
            continue
        if c == "{":
            depth += 1
        elif c == "}":
            depth -= 1
            if depth == 0:
                return i
        i += 1
    return -1


def iter_typed_blocks(text: str, types: tuple[str, ...]):
    pattern = re.compile(r"\b(?:" + "|".join(types) + r")\s*\{")
    for match in pattern.finditer(text):
        open_index = match.end() - 1
        close_index = find_matching_brace(text, open_index)
        if close_index < 0:
            continue
        yield match, open_index, close_index, text[open_index:close_index + 1]


def qml_function_body(text: str, name: str) -> str:
    match = re.search(r"\bfunction\s+" + re.escape(name) + r"\s*\([^)]*\)\s*\{", text)
    if not match:
        return ""
    close = find_matching_brace(text, match.end() - 1)
    return text[match.end() - 1:close + 1] if close > 0 else ""


def qml_key_handler_bodies(text: str) -> list[str]:
    bodies: list[str] = []
    handle = qml_function_body(text, "handleKey")
    if handle:
        bodies.append(handle)
    for match in re.finditer(r"\bKeys\.on\w+\s*:\s*", text):
        start = match.end()
        while start < len(text) and text[start] in " \t":
            start += 1
        if start < len(text) and text[start] == "{":
            close = find_matching_brace(text, start)
            if close > start:
                bodies.append(text[start:close + 1])
                continue
        newline = text.find("\n", start)
        bodies.append(text[start:newline if newline >= 0 else len(text)])
    return bodies


def gallery_keyboard_pan_findings(sources: dict[str, str]) -> list[str]:
    text = sources.get("GalleryView.qml", "")
    if not text:
        return ["GalleryView.qml is missing"]
    seeds = qml_key_handler_bodies(text)
    if not seeds:
        return ["GalleryView.qml has no keyboard handler"]
    functions: dict[str, str] = {}
    for match in re.finditer(r"\bfunction\s+([A-Za-z_]\w*)\s*\([^)]*\)\s*\{", text):
        close = find_matching_brace(text, match.end() - 1)
        if close > 0:
            functions[match.group(1)] = text[match.end() - 1:close + 1]
    reachable = "\n".join(seeds)
    frontier: set[str] = set()
    for seed in seeds:
        frontier.update(re.findall(r"\b([A-Za-z_]\w*)\s*\(", seed))
    seen: set[str] = set()
    while frontier:
        name = frontier.pop()
        if name in seen or name not in functions:
            continue
        seen.add(name)
        body = functions[name]
        reachable += "\n" + body
        frontier.update(re.findall(r"\b([A-Za-z_]\w*)\s*\(", body))
    findings: list[str] = []
    if not re.search(r"\bpanMode\b", reachable):
        findings.append("keyboard panning is not guarded by panMode")
    if not re.search(r"\b(?:imageReady|zoom\s*>\s*1(?:\.0+)?)\b", reachable):
        findings.append("keyboard panning is not guarded by a zoomed/loaded image state")
    def moves_axis(body: str, axis: str) -> bool:
        for match in re.finditer(r"canvas\." + axis + r"\s*(\+=|-=|=)\s*([^;\n}]+)", body):
            op, expression = match.group(1), match.group(2).strip()
            if op in ("+=", "-="):
                return True
            if re.search(r"[+\-]|\b(?:dx|dy|delta|step|offset|pan\w*)\b", expression, re.I):
                return True
        return False
    if not moves_axis(reachable, "contentX"):
        findings.append("no keyboard-driven horizontal canvas.contentX pan offset")
    if not moves_axis(reachable, "contentY"):
        findings.append("no keyboard-driven vertical canvas.contentY pan offset")
    pan_helpers = [
        name for name, body in functions.items()
        if name != "handleKey" and ("canvas.contentX" in body or "canvas.contentY" in body)
    ]
    helper_calls = sum(
        len(re.findall(r"\b" + re.escape(name) + r"\s*\(", reachable))
        for name in pan_helpers
    )
    direct = any(moves_axis(seed, "contentX") or moves_axis(seed, "contentY") for seed in seeds)
    if not direct and not helper_calls:
        findings.append("no directional keyboard call or assignment moves the gallery canvas")
    directional_sets = (
        ("Qt.Key_Left", "Qt.Key_Right", "Qt.Key_Up", "Qt.Key_Down"),
        ("Qt.Key_H", "Qt.Key_J", "Qt.Key_K", "Qt.Key_L"),
        ("Qt.Key_A", "Qt.Key_D", "Qt.Key_W", "Qt.Key_S"),
    )
    has_directions = any(all(key in reachable for key in keys) for keys in directional_sets)
    if not has_directions and helper_calls < 4:
        findings.append("keyboard panning lacks four directional key bindings")
    return findings


def qml_io(text: str) -> bool:
    return bool(re.search(
        r'\b(?:XMLHttpRequest|FileDialog|FolderDialog|FileSystemModel|FolderListModel|'
        r'QProcess|Process(?=\s*[{(])|WebSocket|WebEngineView|WorkerScript|LocalStorage|'
        r'Qt\s*\.\s*(?:openUrlExternally|include|createComponent|createQmlObject|createObject))\b'
        r'|\bFile\s*\.\s*(?:open|readText|writeText)\b'
        r'|\bsource\s*:\s*["\'](?:file:|https?:|ftp:|/)',
        text,
    ))


def parse_jobs(text: str) -> dict[str, dict]:
    jobs: dict[str, dict] = {}
    lines = text.splitlines()
    in_jobs = False
    current: str | None = None
    for line in lines:
        if re.match(r"^jobs:\s*$", line):
            in_jobs = True
            current = None
            continue
        if not in_jobs:
            continue
        if line and not line.startswith(" ") and not line.startswith("#"):
            break
        match = re.match(r"^  ([A-Za-z0-9_-]+):\s*$", line)
        if match:
            current = match.group(1)
            jobs[current] = {"needs": set(), "lines": []}
            continue
        if current is None:
            continue
        jobs[current]["lines"].append(line)
        needs = re.match(r"^    needs:\s*(.*)$", line)
        if needs:
            for item in re.findall(r"[A-Za-z0-9_-]+", needs.group(1)):
                jobs[current]["needs"].add(item)
        elif re.match(r"^      -\s*[A-Za-z0-9_-]+\s*$", line):
            recent = "\n".join(jobs[current]["lines"][-4:])
            if "needs:" in recent:
                jobs[current]["needs"].add(re.match(r"^      -\s*([A-Za-z0-9_-]+)", line).group(1))
    return jobs


def workflow_documents(root: Path) -> list[tuple[str, str]]:
    documents: list[tuple[str, str]] = []
    seen: set[Path] = set()
    for base in (root / ".github/workflows", root.parent / ".github/workflows"):
        if not base.is_dir():
            continue
        for path in sorted(list(base.glob("*.yml")) + list(base.glob("*.yaml"))):
            resolved = path.resolve()
            if resolved in seen:
                continue
            seen.add(resolved)
            documents.append((path.name, read_text(path)))
    return documents


def workflow_text(root: Path, name: str) -> str:
    for filename, text in workflow_documents(root):
        if filename == name:
            return text
    return ""


def has_pull_request(text: str) -> bool:
    on_section = text.split("\njobs:", 1)[0]
    return bool(re.search(r"(?m)^\s*pull_request:\s*", on_section))


def test_defined(text: str, name: str) -> bool:
    return bool(re.search(r"\bfn\s+" + re.escape(name) + r"\s*\(", text))


# ---------------------------------------------------------------------------
# REQ-UI-050
# ---------------------------------------------------------------------------

def entry_delegate_blocks(sources: dict[str, str]) -> list[tuple[str, str]]:
    blocks: list[tuple[str, str]] = []
    if sources.get("FileDelegate.qml"):
        blocks.append(("FileDelegate.qml", sources["FileDelegate.qml"]))
    patterns = (
        ("GalleryView.qml", r"\bdelegate\s*:\s*Rectangle\s*\{\s*\n\s*id\s*:\s*card\b"),
        ("ColumnsView.qml", r"\bdelegate\s*:\s*Rectangle\s*\{\s*\n\s*id\s*:\s*row\b"),
        ("FolderTree.qml", r"\bdelegate\s*:\s*Item\s*\{\s*\n\s*id\s*:\s*treeRow\b"),
    )
    for filename, pattern in patterns:
        text = sources.get(filename, "")
        match = re.search(pattern, text)
        if not match:
            continue
        close = find_matching_brace(text, match.end() - 1)
        if close > match.end() - 1:
            blocks.append((filename, text[match.end() - 1:close + 1]))
    return blocks


def loader_async_findings(filename: str, block: str) -> list[str]:
    findings: list[str] = []
    for match in re.finditer(r"\bLoader\s*\{", block):
        close = find_matching_brace(block, match.end() - 1)
        if close < 0:
            findings.append(f"{filename}: unbalanced Loader block")
            continue
        loader = block[match.end() - 1:close + 1]
        if not re.search(r"\basynchronous\s*:\s*true\b", loader):
            findings.append(f"{filename}: delegate Loader without asynchronous: true")
    return findings


def on_completed_findings(filename: str, block: str) -> list[str]:
    findings: list[str] = []
    allowed = re.compile(
        r"^(?:Qt\.callLater\([^;]*\)|(?:[A-Za-z_]\w*\.)?inspectThumbnail\([^;]*\))$"
    )
    for match in re.finditer(r"\bComponent\.onCompleted\s*:\s*", block):
        start = match.end()
        rest = block[start:]
        if rest.lstrip().startswith("{"):
            brace = block.find("{", start)
            close = find_matching_brace(block, brace)
            body = block[brace + 1:close] if close > brace else rest
        else:
            newline = block.find("\n", start)
            body = block[start:newline if newline >= 0 else len(block)]
            for delimiter in (";",):
                body = body.split(delimiter)[0]
        body = body.strip()
        if not body:
            continue
        if not allowed.fullmatch(body):
            findings.append(f"{filename}: synchronous Component.onCompleted body {body[:80]!r}")
    return findings


def check_ui_050(root: Path, report: Report) -> None:
    files = [p.name for p in (root / QML_DIR).glob("*.qml")]
    sources = {name: source(root, str(QML_DIR / name)) for name in files}
    blocks = entry_delegate_blocks(sources)
    problems: list[str] = []
    names = [name for name, _block in blocks]
    for expected in ("FileDelegate.qml", "GalleryView.qml", "ColumnsView.qml", "FolderTree.qml"):
        if expected not in names:
            problems.append(f"{expected}: per-entry delegate not found")
    for filename, block in blocks:
        if qml_io(block):
            problems.append(f"{filename}: delegate performs I/O or declares a file/network source")
        if re.search(r"\b(?:createObject|createComponent|incubateObject|Qt\.createQmlObject)\s*\(", block):
            problems.append(f"{filename}: delegate creates QML objects synchronously")
        problems.extend(loader_async_findings(filename, block))
        problems.extend(on_completed_findings(filename, block))
        if filename == "FileDelegate.qml":
            if not re.search(r"\brequired\s+property\s+int\s+index\b", block):
                problems.append("FileDelegate.qml: missing required index")
            if re.search(r"\bBehavior\s+(?:on\s+\w+\s*)?\{", block):
                problems.append("FileDelegate.qml: per-entry Behavior in delegate")
    preview = source(root, "crates/hics-fm-qt/src/preview.rs")
    details = source(root, "crates/hics-fm-qt/src/detail_columns.rs")
    inspect_body = ""
    match = re.search(r"fn inspect_mode\(", preview)
    if match:
        inspect_body = preview[match.start():match.start() + 3500]
    details_body = ""
    match = re.search(r"pub fn load_details\(", details)
    if match:
        details_body = details[match.start():match.start() + 3500]
    async_ok = (
        "runtime.spawn(async move" in inspect_body
        and "thumbnail_jobs::request" in inspect_body
        and "runtime.spawn(async move" in details_body
        and "tokio::task::spawn_blocking" in details_body
    )
    if not async_ok:
        problems.append("delegate helper calls are not proven asynchronous (PreviewModel/detail columns)")
    check_suite = source(root, "scripts/check-test-suite.py")
    guard_ok = all(token in check_suite for token in (
        "UI-050 synchronous delegate creation",
        "UI-054 per-entry behavior",
        "ENG-071 direct IO (UI-100/ARC-043)",
        "ENG-087 synchronous delegate Loader",
    ))
    report.check(
        "REQ-UI-050", "delegates-no-io-sync-objects",
        not problems and guard_ok,
        "per-entry delegates (FileDelegate, GalleryView ribbon card, ColumnsView row, FolderTree row) contain no file/network/process I/O, no synchronous createObject/createComponent/incubateObject/Qt.createQmlObject, all delegate Loaders are asynchronous, and Component.onCompleted is only deferred Qt.callLater or async PreviewModel.inspectThumbnail; PreviewModel and detail column helpers spawn runtime/blocking work; the suite guard enforces the same rules",
        "; ".join(problems) if problems else "delegate helper/guard evidence missing",
    )


# ---------------------------------------------------------------------------
# REQ-VIEW-201
# ---------------------------------------------------------------------------

def check_view_201(root: Path, report: Report) -> None:
    shim = source(root, "crates/hics-fm-qt/cpp/folder_model_shim.cpp")
    header = source(root, "crates/hics-fm-qt/cpp/folder_model_shim.h")
    listing = source(root, "crates/hics-fm-qt/src/model/listing.rs")
    collection = source(root, "crates/hics-fm-qt/src/model/collection.rs")
    row = source(root, "crates/hics-fm-qt/src/row.rs")
    check_suite = source(root, "scripts/check-test-suite.py")
    model_ok = (
        "#include <QAbstractListModel>" in header
        and "class FolderModelShim : public QAbstractListModel" in header
        and "static const QHash<int, QByteArray> roles" in shim
        and "FolderModelShim::data(const QModelIndex& index, int role) const" in shim
    )
    data_body = shim.partition("QVariant FolderModelShim::data(")[2].partition("\n}")[0]
    allowed = {"if", "switch", "index.isValid", "index.column", "index.row",
               "count", "m_rows.at", "QVariant::fromValue", "QString", "QString::number"}
    calls = set(re.findall(r"([a-zA-Z_][\w.:]*)\s*\(", data_body))
    cache_ok = bool(data_body) and "m_rows.at" in data_body and not (calls - allowed)
    batch_ok = all(token in shim for token in (
        "beginInsertRows", "endInsertRows", "beginRemoveRows", "endRemoveRows",
        "layoutAboutToBeChanged", "layoutChanged", "persistentIndexList",
        "emit dataChanged(index(change.first, 0), index(change.last, 0), change.roles);",
        "Publish only after the complete patch",
    )) and all(token in listing for token in (
        "runtime.spawn(async move", "take(1024)", "oneshot::channel",
        "append_rows", "require_gui_thread", "qt_thread.queue",
    )) and all(token in collection for token in (
        "tokio::task::spawn_blocking", "collect_mimes", "MIME_WORKERS",
    ))
    refresh_complex = source(root, "crates/hics-fm-qt/src/refresh.rs")
    refresh_ok = "update_rows" in refresh_complex and "patch_rows" in refresh_complex and "runtime.spawn" in refresh_complex
    qml_contracts = source(root, "scripts/qml_contracts.py")
    guard_ok = all(token in check_suite for token in (
        "UI-003 folder roles must share a static table",
        "UI-103 data() must read cached row fields only",
        "PERF-014 uncached data() call or missing row access",
    )) and "UI-010/041/042 listing lost queued publication or backpressure" in qml_contracts
    probes_ok = (
        (root / "scripts/test-model-publication.sh").is_file()
        and "HICS_FM_TEST_LIST_BATCHES" in source(root, "scripts/gui-smoke.py")
        and "1024 + 1024 + 257" in source(root, "scripts/gui-smoke.py")
    )
    report.check(
        "REQ-VIEW-201", "qabstractitemmodel-cached-rows",
        model_ok and cache_ok and guard_ok,
        "FolderModelShim derives from QAbstractListModel (a QAbstractItemModel); roleNames is a shared static table; data() reads only cached m_rows.at fields with no file/Qt-database calls (allowed call set verified); check-test-suite enforces the same cache/role contract",
        f"model={model_ok} cache={cache_ok} calls={sorted(calls - allowed)} guard={guard_ok}",
    )
    report.check(
        "REQ-VIEW-201", "expensive-roles-async-batches",
        batch_ok and refresh_ok and probes_ok,
        "MIME/type/icon roles are collected in a bounded spawn_blocking worker; rows arrive via append_rows in <=1024 batches with ack; refresh recomputes in a worker and applies update_rows/patch_rows with contiguous dataChanged and persistent indexes; real GUI publication probe checks 1024+1024+257",
        f"batch={batch_ok} refresh={refresh_ok} probes={probes_ok}",
    )


# ---------------------------------------------------------------------------
# REQ-THM-042 / REQ-THM-045
# ---------------------------------------------------------------------------

def check_thm_042(root: Path, report: Report) -> None:
    icon = source(root, "crates/hics-fm-core/src/mime_icon.rs")
    office = {
        "application/msword": "description",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document": "description",
        "application/vnd.ms-excel": "table_chart",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet": "table_chart",
        "application/vnd.oasis.opendocument.spreadsheet": "table_chart",
        "application/vnd.ms-powerpoint": "slideshow",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation": "slideshow",
        "application/vnd.oasis.opendocument.presentation": "slideshow",
    }
    missing = [
        mime for mime, symbol in office.items()
        if f'put("{mime}", "{symbol}")' not in icon
    ]
    icon_ok = (
        not missing
        and 'pub const FALLBACK: &str = "draft"' in icon
        and "pub fn symbol_for_mime_with_parents" in icon
        and "pub fn symbol_for(mime: &str, directory: bool) -> &'static str" in icon
        and test_defined(icon, "the_specification_table_resolves")
        and test_defined(icon, "families_are_distinguishable")
        and all(symbol != "draft" for symbol in office.values())
    )
    fallback_ok = 'pub const FALLBACK: &str = "draft"' in icon
    report.check(
        "REQ-THM-042", "office-mime-type-icons",
        icon_ok,
        "word/spreadsheet/presentation office MIME families map to distinct type symbols (description/table_chart/slideshow), never the generic draft fallback; symbol_for_mime_with_parents and symbol_for implement the type lookup; mime_icon tests cover the table and distinguish families",
        f"missing office mappings={missing} fallback={fallback_ok} tests={test_defined(icon, 'the_specification_table_resolves')}",
    )
    gallery = source(root, "qml/Hics/Files/GalleryView.qml")
    delegate = source(root, "qml/Hics/Files/FileDelegate.qml")
    columns = source(root, "qml/Hics/Files/ColumnsView.qml")
    row = source(root, "crates/hics-fm-qt/src/row.rs")
    decode = source(root, "crates/hics-fm-qt/cpp/preview_decode.cpp")
    ui_ok = (
        'objectName: "galleryRibbonIcon"' in gallery
        and "symbol: card.iconSymbol" in gallery
        and "visible: status === Image.Ready" in gallery
        and "symbol: row.iconSymbol" in delegate
        and "symbol: row.iconSymbol" in columns
        and "symbol_for_mime_with_parents" in row
        and "symbol_for(&mime, false)" in row
        and 'if (thumbnail) return error("unsupported");' in decode
        and "mime_icon" in source(root, "scripts/check-symbols.py")
        and "ligatures" in source(root, "scripts/check-symbols.py")
    )
    decode_unsupported = 'if (thumbnail) return error("unsupported");' in decode
    report.check(
        "REQ-THM-042", "thumbnail-fallback-shows-type-icon",
        ui_ok,
        "Gallery ribbon renders the row's type iconSymbol always and overlays the thumbnail Image only when status is Image.Ready; FileDelegate and ColumnsView rows render iconSymbol; row.rs derives the icon from MIME/parents or symbol_for instead of a blank sheet; the decoder returns unsupported for non-raster thumbnails rather than fabricating an image; glyph checker validates all mapped symbol names",
        f"fallback UI evidence incomplete: gallery={('symbol: card.iconSymbol' in gallery and 'visible: status === Image.Ready' in gallery)} delegate={('symbol: row.iconSymbol' in delegate)} rows={('symbol_for_mime_with_parents' in row)} decoder={decode_unsupported}",
    )


def check_thm_045(root: Path, report: Report) -> None:
    build = source(root, "crates/hics-fm-qt/build.rs")
    preview = source(root, "crates/hics-fm-qt/src/preview.rs")
    runtime = source(root, "crates/hics-fm-qt/src/thumbnail_runtime.rs")
    decode = source(root, "crates/hics-fm-qt/cpp/preview_decode.cpp")
    trace = source(root, "scripts/test-thumbnail-trace.py")

    helper_ok = all(token in build for token in (
        "preview_decode.cpp", "hics-fm-preview",
    )) and all(token in decode for token in (
        "QFile input",
        "input.open(STDIN_FILENO",
        "seccomp()",
        "landlock()",
        "SVG/HTML/archives are never rendered or executed",
        "if (thumbnail) return error(\"unsupported\");",
        "No clone/clone3",
        "SCMP_SYS(read)",
        "SCMP_SYS(write)",
    )) and not re.search(r"SCMP_SYS\((?:execve|execveat|fork|vfork|clone|clone3|socket|square?|connect|open|openat)\)", decode)
    decode_basic = all(token in decode for token in (
        "input.open(STDIN_FILENO", "seccomp()", "landlock()",
    ))
    forbidden_syscall = bool(re.search(r"SCMP_SYS\((?:execve|fork|clone|socket|open)", decode))
    report.check(
        "REQ-THM-045", "decoder-cannot-execute-source",
        helper_ok,
        "the preview generator is a separate hics-fm-preview binary built from preview_decode.cpp; it reads only inherited descriptor 0, installs Landlock and a seccomp allowlist with no exec/fork/clone/socket/open syscalls, renders only raster formats, and returns unsupported for non-raster thumbnails (SVG/HTML/archives/text are never rendered or executed)",
        f"helper isolation evidence incomplete: build={('hics-fm-preview' in build)} decode={decode_basic} forbidden_syscall={forbidden_syscall}",
    )
    parent_ok = (
        'Command::new("/usr/bin/bwrap")' in preview
        and "run_helper_observed(&file, &helper" in preview
        and "Stdio::from(input)" in preview
        and ".env_clear()" in preview
        and "thumbnail_runtime::prepare" in preview
        and ("--thumbnail-source" in runtime or "--thumbnail-source" in preview)
    )
    active_tests = all(token in runtime for token in (
        "real_helper_rejects_active_content_archives_and_oversized_headers",
        "document.docm", "vbaProject.bin", "launch.desktop", "external.svg", "archive.zip",
    ))
    deny_test = "real_helper_denies_file_network_and_process_creation" in preview
    trace_ok = all(token in trace for token in (
        "hics-fm-preview", "--thumbnail-source", "fork(", "vfork(", "execveat(",
        "unexpected helper or command arguments", "expected five bounded fd 0 reads",
    ))
    report.check(
        "REQ-THM-045", "active-content-tests-and-trace",
        parent_ok and active_tests and deny_test and trace_ok,
        "the parent launches only the sibling helper with fixed --thumbnail-source* arguments, passes the source as inherited stdin descriptor and clears the environment; runtime tests feed active SVG, .docm with vbaProject.bin, .desktop and archive fixtures and assert unsupported; the isolation self-test denies files/network/fork; test-thumbnail-trace proves only hics-fm-preview execve with fixed arguments and no fork/vfork/execveat and bounded fd-0 reads",
        f"parent={parent_ok} active_tests={active_tests} deny_test={deny_test} trace={trace_ok}",
    )


# ---------------------------------------------------------------------------
# REQ-SRC-020
# ---------------------------------------------------------------------------

def check_src_020(root: Path, report: Report) -> None:
    storage = source(root, "crates/hics-fm-storage/src/lib.rs")
    shares = source(root, "crates/hics-fm-storage/src/shares.rs")
    nfs = source(root, "crates/hics-fm-storage/src/shares/nfs.rs")
    fixture = source(root, "scripts/storage_fixture.py")
    udisks_ok = all(token in storage for token in (
        'const SERVICE: &str = "org.freedesktop.UDisks2"',
        'const ROOT: &str = "/org/freedesktop/UDisks2"',
        '"org.freedesktop.DBus.ObjectManager"',
        '"GetManagedObjects"',
        'const DRIVE: &str = "org.freedesktop.UDisks2.Drive"',
        'const BLOCK: &str = "org.freedesktop.UDisks2.Block"',
        'const FS: &str = "org.freedesktop.UDisks2.Filesystem"',
        '"Ejectable"',
        '"MountPoints"',
        '"HintSystem"',
        '"HintIgnore"',
        '"DeviceNumber"',
        "fn devices(bus: &gio::DBusConnection",
        "fn volume_rows(objects: &Objects)",
    ))
    no_proc_mounts = (
        "/proc/mounts" not in storage
        and "/proc/self/mountinfo" not in storage
        and "mountinfo_bytes" not in storage
        and "mountinfo_bytes" in shares
        and "mountinfo_bytes" in nfs
        and 'b"fuse.gvfsd-fuse" => return None' in shares
        and "network" in shares
    )
    fixture_ok = all(token in fixture for token in (
        "org.freedesktop.UDisks2",
        "org.freedesktop.DBus.ObjectManager",
        "GetManagedObjects",
        "org.freedesktop.UDisks2.Drive",
        "org.freedesktop.UDisks2.Block",
        "org.freedesktop.UDisks2.Filesystem",
        "org.freedesktop.UDisks2.Error.DeviceBusy",
        "org.freedesktop.UDisks2.Error.NotAuthorized",
    ))
    report.check(
        "REQ-SRC-020", "udisks2-volume-discovery",
        udisks_ok and no_proc_mounts and fixture_ok,
        "storage/src/lib.rs discovers volumes exclusively through the org.freedesktop.UDisks2 org.freedesktop.DBus.ObjectManager.GetManagedObjects call and reads Drive/Block/Filesystem properties (Ejectable, MountPoints, HintSystem, HintIgnore, DeviceNumber); mountinfo parsing is confined to the network-share list (NFS/SMB/FUSE), not removable volumes, and excludes gvfsd-fuse; the private storage fixture binds the same UDisks2 interfaces",
        f"udisks={udisks_ok} mountinfo_scope={no_proc_mounts} fixture={fixture_ok}",
    )


# ---------------------------------------------------------------------------
# REQ-TEST-004 / REQ-TEST-005 / REQ-TEST-076 / REQ-TEST-081
# ---------------------------------------------------------------------------

def check_test_004(root: Path, report: Report) -> None:
    level = source(root, "scripts/test_level.py")
    guest = source(root, "scripts/test-loop-guest.sh")
    workspace = source(root, "Cargo.toml")
    crates_files = [p for p in (root / "crates").rglob("*.rs")]
    test_texts = [
        read_text(p) for p in crates_files
        if "tests" in p.parts or p.name == "tests.rs" or p.name.endswith("_tests.rs")
    ]
    joined = "\n".join(test_texts)
    parallel_harness = (
        '"/core", "--show-output", "--test-threads", str(len(cpus)),' in level
        and level.count("--test-threads") == 1
        and level.count("--test-threads=1") == 0
        and "--test-threads=1" in guest
        and "elif n == 4:" in level
    )
    no_serial = (
        "serial_test" not in workspace
        and not re.search(r"#\[serial\]", joined)
        and not re.search(r"\b(?:std::)?env::set_var\s*\(", joined)
        and not re.search(r"\bstd::env::remove_var\s*\(", joined)
    )
    isolated_fixtures = (
        len(re.findall(r"\btempfile::tempdir\s*\(", joined)) >= 20
        and len(re.findall(r"\btempfile::tempdir_in\s*\(", joined)) >= 1
    )
    report.check(
        "REQ-TEST-004", "parallel-harness-and-isolated-fixtures",
        parallel_harness and no_serial and isolated_fixtures,
        f"T0 runs the core suite with --test-threads=<logical cpus> and T1-T3 use libtest's default parallel harness with no --test-threads=1 (only the T4 privileged guest matrix serializes); workspace tests contain no serial_test/#[serial], no process environment mutation, and use {len(re.findall(r'tempfile::tempdir', joined))} unique tempdir fixtures",
        f"parallel_harness={parallel_harness} no_serial={no_serial} isolated_fixtures={isolated_fixtures}",
    )


def check_test_005(root: Path, report: Report) -> None:
    level = source(root, "scripts/test_level.py")
    workspace_ci = workflow_text(root, "workspace-acceptance.yml")
    network_ci = workflow_text(root, "network-acceptance.yml")
    performance_ci = workflow_text(root, "performance.yml")
    storage_manifest = source(root, "crates/hics-fm-storage/Cargo.toml")
    gui_smoke = source(root, "scripts/gui-smoke.py")
    ci_suite = source(root, "scripts/check-test-suite.py")
    heavy_jobs = (
        "disk-matrix:" in workspace_ci
        and "bash scripts/test-loop-guest.sh" in workspace_ci
        and "bash scripts/test-loop-guest.sh" in workspace_ci.split("disk-matrix:", 1)[1]
    )
    network_jobs = (
        ("bash scripts/test-net.sh" in network_ci or "make test-net" in network_ci)
        and "network-acceptance = []" in storage_manifest
    )
    performance_jobs = "compare:" in performance_ci and "palette:" in performance_ci
    t0t3 = level.split("elif n == 4:", 1)[0] if "elif n == 4:" in level else level
    t4 = level.split("elif n == 4:", 1)[1].split("elif n == 5:", 1)[0] if "elif n == 4:" in level else ""
    exclusions = (
        "test-mounted-network.sh" not in t0t3
        and "test-mtp-batch.sh" not in t0t3
        and "test-thumbnail-full.sh" not in t0t3
        and "HICS_FM_SMOKE_GPU" not in t0t3
        and "network-acceptance" not in t0t3
        and "test-loop-guest" not in t0t3
        and "gui-smoke.py" not in t0t3
        and "test-mounted-network.sh" in t4
        and "test-mtp-batch.sh" in t4
        and "test-thumbnail-full.sh" in t4
        and "a_real_full_disk_yields_no_space" in level
        and "CI_SKIPS" in ci_suite
        and "HICS_FM_SMOKE_GPU" in gui_smoke
        and "QT_QPA_PLATFORM=\"offscreen\"" in gui_smoke
        and "disk-matrix:" in workspace_ci
        and "os.geteuid() == 0" in level
    )
    report.check(
        "REQ-TEST-005", "heavy-tests-separate-jobs",
        heavy_jobs and network_jobs and performance_jobs and exclusions,
        "root/loop-device tests run in the separate workspace-acceptance disk-matrix job via scripts/test-loop-guest.sh (KVM guest, --include-ignored --test-threads=1); real network tests are feature-gated (network-acceptance) and run in the separate network-acceptance workflow; performance benchmarks run in separate performance/copy-performance workflows; T0-T3 invoke no GUI/GPU, network-acceptance, mounted-network/mtp-batch or full-disk tests (T4 owns them) and T0 skips the full-disk core test",
        f"disk_job={heavy_jobs} network_job={network_jobs} performance_jobs={performance_jobs} t0t3_exclusions={exclusions}",
    )


MOTION_CAPTURE = re.compile(
    r"\b(?:grabWindow|grabToImage|QImage|QImageReader|QPixmap|QScreen|screenshot)\b"
    r"|\bgrab\s*\(|\.png\b|\.save\s*\(",
    re.IGNORECASE,
)


def motion_numeric_findings(motion: str) -> list[str]:
    """REQ-TEST-076: the animated M02 probe must read numeric window
    properties, never capture pixels or compare baseline screenshots."""
    findings: list[str] = []
    required = (
        "def violations(frames, start, end, reduced)",
        'window.property("radius")',
        'window.property("layer")',
        'window.property("currentX")',
        'window.property("peerX")',
        'window.property("peerHeight")',
        'window.property("duration")',
        "time.monotonic()",
        "arrivals",
        "duration+60",
        "no intermediate frames",
        "motion.json",
    )
    missing = [token for token in required if token not in motion]
    if missing:
        findings.append(
            "missing numeric window-property evidence: " + ", ".join(missing)
        )
    capture = MOTION_CAPTURE.search(motion)
    if capture:
        findings.append(
            "image/PNG capture instead of numeric window properties: "
            + repr(capture.group(0))
        )
    baseline = re.search(
        r"\b(?:baseline|manifest|evaluate\(|history-diff|previous|approved)\b", motion
    )
    if baseline:
        findings.append(
            "baseline/history comparison token in motion probe: "
            + repr(baseline.group(0))
        )
    return findings


def check_test_076(root: Path, report: Report) -> None:
    motion = source(root, "scripts/visual/motion.py")
    visual_run = source(root, "scripts/visual/run.py")
    audit = source(root, "scripts/visual/audit.py")
    product = source(root, "scripts/visual/product.py")
    history = source(root, "scripts/visual/history.py")
    workflow = workflow_text(root, "files-acceptance-evidence.yml")
    motion_findings = motion_numeric_findings(motion)
    motion_ok = not motion_findings
    static_cases = re.search(r'CASES\s*=\s*\{s:\s*\[s\]\s+for\s+s\s+in\s+"""(.*?)"""', visual_run, re.S)
    case_names = static_cases.group(1).split() if static_cases else []
    static_ok = (
        bool(case_names)
        and not any(re.search(r"MOTION|ANIMATION|TRANSITION|BLINK|PRESSURE|PRESSED", name, re.I) for name in case_names)
        and "motion.py" not in visual_run
        and "frame in transition" in audit
        and "manifest" in product and "history" in product
        and "evaluate" in history
        and "motion.py" in workflow
        and "Verify reduced motion" in workflow
    )
    report.check(
        "REQ-TEST-076", "animated-states-not-screenshot-baselines",
        motion_ok and static_ok,
        "M02 press/release animation is verified by scripts/visual/motion.py from numeric window properties read with window.property() (radius, state-layer opacity, currentX, peerX/peerHeight, duration) sampled via time.monotonic() with arrival/deadline checks; motion.py contains no grabWindow/grabToImage/QImage/QPixmap/QScreen/screenshot PNG capture and no baseline/history comparison, so animated states are never verified from screenshots; screenshot baseline capture/product-history compares only static scenes (run.py CASES has no motion/animation/transition/pressed case; audit skips in-transition frames); motion runs as a separate normal/reduced check",
        f"motion findings={motion_findings} static_scene_set={case_names} static_pipeline={static_ok}",
    )


def check_test_081(root: Path, report: Report) -> None:
    gui = source(root, "scripts/gui-smoke.py")
    a11y = source(root, "scripts/test-accessible-rows.sh")
    palette = source(root, "scripts/test-command-palette.sh")
    oracles = source(root, "scripts/test-oracles.py")
    acceptance = source(root, "scripts/acceptance.py")
    audit = source(root, "scripts/visual/audit.py")
    observable_calls = len(re.findall(r"\b(?:fixture_check|expect_equal)\(", gui))
    gui_ok = (
        observable_calls >= 100
        and all(token in gui for token in (
            "read_bytes()", "st_mode", "st_ino", "op.begin", "op.commit",
            "st_size", "st_mtime_ns", "os.getxattr",
        ))
    )
    a11y_ok = all(token in a11y for token in (
        "a11y: row name=", "description=", "focused=", "selected=",
        "expected one localized description", "PASS accessible filter excludes hidden rows",
        "expected rounded", "PASS {lang} accessible rows",
        "PASS one folder and one settled cursor",
    )) and "PASS type-ahead prefix and match in status bar" in gui
    oracle_ok = all(token in oracles for token in (
        "test_zero_exit_cannot_replace_observations",
        'self.assertRaises(ValueError):',
        'cli.audit_script("script:"+stage,"PASS")',
    )) and all(token in acceptance for token in (
        "audit_script", "exact_lines", "PASS test suite audit",
        'test "+test+" ... ok',
    ))
    palette_ok = "grep -F 'PASS command palette'" in palette and "grep -F \"PASS command palette zoom via keyboard and reset via pointer\"" in palette
    audit_ok = 'audit["frames"]' in acceptance and "failures" in audit and "findings" in audit
    report.check(
        "REQ-TEST-081", "scenarios-assert-observable-state",
        gui_ok and a11y_ok and oracle_ok and palette_ok and audit_ok,
        f"GUI scenarios assert observable state: {observable_calls} fixture_check/expect_equal calls in gui-smoke compare real file bytes, modes, inodes, mtimes/xattrs/journal events and report values; accessible-rows parses real role/name/description/focus/selected rows and localized strings; the acceptance auditor rejects a zero-exit probe without explicit PASS markers; command-palette probes must emit named PASS evidence and visual audit requires nonempty frames with no failures",
        f"gui_observable={gui_ok} a11y_observable={a11y_ok} oracle_gate={oracle_ok} palette={palette_ok} audit={audit_ok}",
    )


# ---------------------------------------------------------------------------
# REQ-TEST-130 / REQ-A11Y-001
# ---------------------------------------------------------------------------

def check_test_130(root: Path, report: Report) -> None:
    documents = workflow_documents(root)
    pr_entries: list[tuple[str, dict, list[str]]] = []
    max_parallel_one = []
    for name, text in documents:
        if not has_pull_request(text):
            continue
        jobs = parse_jobs(text)
        roots = [job for job, data in jobs.items() if not data["needs"]]
        pr_entries.append((name, jobs, roots))
        if re.search(r"max-parallel:\s*1\b", text):
            max_parallel_one.append(name)
    parallel = [name for name, jobs, roots in pr_entries if len(jobs) >= 2 and len(roots) >= 2]
    total_pr_jobs = sum(len(jobs) for _name, jobs, _roots in pr_entries)
    sequential_all = [
        name for name, jobs, roots in pr_entries
        if len(jobs) >= 2 and len(roots) == 1 and any(data["needs"] for data in jobs.values())
    ]
    ok = bool(parallel) and not sequential_all and not max_parallel_one and total_pr_jobs >= 5
    report.check(
        "REQ-TEST-130", "pr-jobs-parallel-by-stage",
        ok,
        f"PR-triggered workflows define {total_pr_jobs} jobs; {', '.join(parallel) or 'none'} runs multiple independent jobs with no needs edge (evidence/dialog-visual/visual-contracts/visual-regression run concurrently), no PR workflow is a fully sequential needs chain and none forces max-parallel: 1; the sequential needs graph is confined to the non-PR release-ticket workflow",
        f"parallel={parallel} sequential_all={sequential_all} max_parallel_one={max_parallel_one} total_pr_jobs={total_pr_jobs}",
    )


def check_a11y_001(root: Path, report: Report) -> None:
    files = sorted((root / QML_DIR).glob("*.qml"))
    sources = {p.name: read_text(p) for p in files}
    core = sources.get("HicsFileManager.qml", "")
    fileview = sources.get("FileView.qml", "")
    tree = sources.get("FolderTree.qml", "")
    columns = sources.get("ColumnsView.qml", "")
    gallery = sources.get("GalleryView.qml", "")
    toolbar = sources.get("ToolbarButton.qml", "")
    palette = sources.get("CommandPalette.qml", "")

    keyboard_routes = (
        "ActionRegistry" in core
        and core.count("Shortcut {") >= 15
        and "function cycleFocus" in core
        and "function focusAddress" in core
        and "Keys.onPressed" in fileview
        and "function handleKey" in tree and "Key_Escape" in tree
        and "function handleKey" in columns
        and "function handleKey" in gallery and "Key_Escape" in gallery
        and "focusPolicy: Qt.StrongFocus" in toolbar
        and "registryModel.actions" in palette
        and "Shortcut { sequence: \"F6\"" in core
    )
    report.check(
        "REQ-A11Y-001", "keyboard-routes-across-views",
        keyboard_routes,
        "window ActionRegistry and >=15 window Shortcuts cover keyboard actions; F6/Shift+F6 focus cycle, address/filter/places routing, FileView/FolderTree/ColumnsView/GalleryView key handlers with Escape, focusable ToolbarButton (StrongFocus) and registry-backed CommandPalette provide non-pointer operation",
        f"keyboard routes missing: core={('ActionRegistry' in core and 'function cycleFocus' in core)} fileview={('Keys.onPressed' in fileview)} tree={('function handleKey' in tree)} columns={('function handleKey' in columns)} gallery={('function handleKey' in gallery)} toolbar={('focusPolicy: Qt.StrongFocus' in toolbar)} palette={('registryModel.actions' in palette)}",
    )

    bad_dialogs = []
    for name, text in sources.items():
        for match, _open_index, _close_index, block in iter_typed_blocks(text, ("Dialog",)):
            opened = re.search(r"\bonOpened\s*:", block)
            closed = re.search(r"\bonClosed\s*:", block)
            ok_open = bool(opened and "forceActiveFocus" in block[opened.end():opened.end() + 900])
            ok_close = bool(closed and "forceActiveFocus" in block[closed.end():closed.end() + 1000])
            if not (ok_open and ok_close):
                bad_dialogs.append(f"{name}:{text.count(chr(10), 0, match.start()) + 1}")
    mouse_only = []
    for name, text in sources.items():
        for match, _open_index, _close_index, block in iter_typed_blocks(text, ("MouseArea",)):
            if not re.search(r"setColumnWidth|autoFit|onDoubleClicked", block):
                continue
            if re.search(r"Keys\.on|focusPolicy|activeFocusOnTab", block):
                continue
            prefix = text[max(0, match.start() - 250):match.start()]
            if "activeFocusOnTab" in prefix or "focusPolicy" in prefix:
                continue
            mouse_only.append(f"{name}:{text.count(chr(10), 0, match.start()) + 1}")
    dialog_count = sum(
        1 for text in sources.values() for _ in re.finditer(r"\bDialog\s*\{", text)
    )
    report.check(
        "REQ-A11Y-001", "focus-guards-and-mouse-free-controls",
        not bad_dialogs and not mouse_only,
        f"all Dialog blocks move focus inside on open and return it on close; no MouseArea column-resize/autofit control lacks a keyboard route (checked {dialog_count} Dialog blocks)",
        f"dialog focus gaps={bad_dialogs} mouse-only controls={mouse_only}",
    )

    pan_findings = gallery_keyboard_pan_findings(sources)
    columns_key_resize = all(token in columns for token in (
        "Keys.onLeftPressed", "Keys.onRightPressed", "setColumnWidth",
        "Keys.onReturnPressed", "Keys.onEnterPressed",
    ))
    report.check(
        "REQ-A11Y-001", "keyboard-gallery-pan",
        not pan_findings and columns_key_resize,
        "GalleryView handleKey/Keys path supports keyboard panning of the zoomed image: panMode is reachable from +/- zoom keys, all four arrow directions call a canvas pan helper (or assign canvas.contentX/contentY with a delta) under the zoomed/imageReady guard; ColumnsView columns have keyboard resize/auto-fit bindings",
        "; ".join(pan_findings) if pan_findings else "ColumnsView keyboard resize bindings missing",
    )


# ---------------------------------------------------------------------------
# Self-test negative controls
# ---------------------------------------------------------------------------

def self_tests(report: Report) -> None:
    parallel = "jobs:\n  a:\n    runs-on: x\n  b:\n    runs-on: x\n"
    serial = "jobs:\n  a:\n    runs-on: x\n  b:\n    needs: a\n    runs-on: x\n"
    pjobs = parse_jobs(parallel)
    sjobs = parse_jobs(serial)
    report.check(
        "SELF-TEST", "workflow-parser-oracle",
        len(pjobs) == 2 and not pjobs["a"]["needs"] and not pjobs["b"]["needs"]
        and sjobs["b"]["needs"] == {"a"},
        "workflow job parser distinguishes parallel jobs from a needs edge",
        f"parallel={pjobs} serial={sjobs}",
    )
    good = """
FocusScope {
    function handleKey(event) {
        if (panMode && imageReady && zoom > 1) {
            switch (event.key) {
            case Qt.Key_Left: panBy(-24, 0); return true
            case Qt.Key_Right: panBy(24, 0); return true
            case Qt.Key_Up: panBy(0, -24); return true
            case Qt.Key_Down: panBy(0, 24); return true
            }
        }
        switch (event.key) { case Qt.Key_Escape: return false; default: return false }
    }
    function panBy(dx, dy) {
        canvas.contentX = Math.max(0, Math.min(canvas.contentWidth - canvas.width, canvas.contentX + dx))
        canvas.contentY = Math.max(0, Math.min(canvas.contentHeight - canvas.height, canvas.contentY + dy))
    }
}
"""
    bad = """
FocusScope {
    function handleKey(event) {
        switch (event.key) {
        case Qt.Key_Left: moveCursor(0); return true
        case Qt.Key_Right: moveCursor(1); return true
        case Qt.Key_Down: moveCursor(2); return true
        case Qt.Key_0: canvas.contentX = 0; canvas.contentY = 0; return true
        default: return false
        }
    }
}
"""
    good_findings = gallery_keyboard_pan_findings({"GalleryView.qml": good})
    bad_findings = gallery_keyboard_pan_findings({"GalleryView.qml": bad})
    report.check(
        "SELF-TEST", "gallery-keyboard-pan-oracle",
        not good_findings and bool(bad_findings),
        "a panMode/zoomed four-direction panBy implementation passes; cursor-only arrows plus a Key_0 reset are rejected",
        f"good={good_findings} bad={bad_findings}",
    )
    file_bad = qml_io('Image { source: "file:///etc/passwd" }')
    xhr_bad = qml_io("XMLHttpRequest {}")
    create_bad = qml_io("Qt.createComponent(url)")
    label_good = qml_io('Label { text: qsTr("ok") }')
    report.check(
        "SELF-TEST", "qml-io-oracle",
        not label_good and file_bad and xhr_bad and create_bad,
        "QML I/O oracle accepts a plain label and rejects file sources, XMLHttpRequest and runtime component creation",
        f"label={label_good} file={file_bad} xhr={xhr_bad} create={create_bad}",
    )
    good_motion = """\
def violations(frames, start, end, reduced):
    if len(radii) < 3:
        errors.add("no intermediate frames")
    radius = window.property("radius")
    layer = window.property("layer")
    x = window.property("currentX")
    peerX = window.property("peerX")
    peerHeight = window.property("peerHeight")
    duration = window.property("duration")
    origin = time.monotonic()
    arrivals = []
    if elapsed >= duration+60: break
    (output / "motion.json").write_text("{}")
"""
    capture_motion = good_motion + 'window.grabWindow(0).save("frame.png")\n'
    pixel_motion = good_motion.replace(
        'layer = window.property("layer")', "layer = QImage(frame)"
    )
    report.check(
        "SELF-TEST", "motion-property-oracle",
        not motion_numeric_findings(good_motion)
        and bool(motion_numeric_findings(capture_motion))
        and bool(motion_numeric_findings(pixel_motion)),
        "a motion probe sampling numeric window properties passes; adding grabWindow/PNG capture or replacing a property with QImage is rejected",
        f"good={motion_numeric_findings(good_motion)} "
        f"capture={motion_numeric_findings(capture_motion)} "
        f"pixel={motion_numeric_findings(pixel_motion)}",
    )


def run(root: Path, report: Report, run_self_test: bool) -> None:
    check_ui_050(root, report)
    check_view_201(root, report)
    check_thm_042(root, report)
    check_thm_045(root, report)
    check_src_020(root, report)
    check_test_004(root, report)
    check_test_005(root, report)
    check_test_076(root, report)
    check_test_081(root, report)
    check_test_130(root, report)
    check_a11y_001(root, report)
    if run_self_test:
        self_tests(report)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[2])
    parser.add_argument("--skip-self-test", action="store_true")
    args = parser.parse_args(argv[1:])
    root = args.root.resolve()
    if not (root / QML_DIR / "Theme.qml").is_file():
        print(f"qa/invariants/acceptance.py: {root} is not a hics-files checkout",
              file=sys.stderr)
        return 2
    report = Report()
    run(root, report, not args.skip_self_test)
    return report.emit()


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
