#!/usr/bin/env python3
"""Run the actual SearchDialog state methods in Qt with a recording SearchModel substitute.

This isolated state test is not a full native application or search-index acceptance.
"""
from pathlib import Path
import argparse
import os
import re
import subprocess as sp
import tempfile

ROOT = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser()
parser.add_argument("--source", type=Path, default=ROOT / "qml/Hics/Files",
                    help="QML source directory; permits the unchanged red control")
a = parser.parse_args()
source = (a.source / "SearchDialog.qml").read_text()
qml = Path(os.environ.get("QT_BIN_DIR", "/usr/lib/qt6/bin")) / "qml"
if not qml.is_file():
    parser.error("Qt 6 qml tool is required")
scratch = Path(os.environ.get("TMPDIR", "/var/tmp/dpfm/tmp")).resolve(strict=True)
if not scratch.is_dir() or any(p in scratch.parents or p == scratch for p in (Path("/tmp"), Path("/dev/shm"))):
    parser.error("private disk-backed TMPDIR required")
mount = sp.check_output(["findmnt", "-n", "-o", "FSTYPE", "-T", scratch], text=True).split()
if not mount or any(kind in ("tmpfs", "ramfs") for kind in mount):
    parser.error("disk-backed TMPDIR required")


def method(name, indent=4):
    pad = " " * indent
    match = re.search(rf"^{pad}function {name}\([^\n]*\) \{{\n.*?^{pad}\}}", source, re.M | re.S)
    if match is None:
        raise ValueError(f"missing SearchDialog method {name}")
    return match.group()


def handler(name):
    match = re.search(rf"^    {name}: (\{{.*?^    \}}|\{{[^\n]*\}})", source, re.M | re.S)
    if match is None:
        raise ValueError(f"missing SearchDialog handler {name}")
    # Prefer the same-line handler when present; multiline handlers close at indent 4.
    first = source[source.index(f"    {name}: "):].splitlines()[0]
    if first.rstrip().endswith("}"):
        return first.split(": ", 1)[1]
    return match.group(1)


fixture = r'''import QtQuick
QtObject {
    id: dialog
    property bool visible: false
    property bool opened: false
    property bool savingHere: false
    property string saveNotice: ""
    property var recentIssues: ({})
    property var opening: null
    property QtObject saveName: QtObject { property bool shown: false; function clear() {} }
    property QtObject namePaste: QtObject { function invalidateScope() {} }
    property QtObject deletion: QtObject { function close() {} }
    QUERY_BINDINGS
    property var owner
    property string folderUri: ""
    property bool recentMode: false
    property bool everywhere: false
    property bool byContent: false
    property bool walk: false
    property bool branchMode: false
    property bool loadingDefinition: false
    property bool unavailable: false
    property var unavailableUris: []
    property string resolvingUri: ""
    property string portableUri: ""
    property string portableTitle: ""
    property bool systemSleeping: false
    property bool usageVisible: false
    readonly property bool fullText: !recentMode && !branchMode && (byContent || input.text.trim().startsWith("content:"))
    property QtObject inputFixture: QtObject {
        id: input
        property string text: ""
        property bool inputMethodComposing: false
        function forceActiveFocus() {}
        function selectAll() {}
        function clear() { text = "" }
        onTextChanged: dialog.restart()
    }
    property QtObject debounceFixture: QtObject {
        id: debounce
        property bool pending: false
        function stop() { pending = false }
        function restart() { pending = true }
        function fire() { if (pending) { pending = false; dialog.submit() } }
    }
    property QtObject searchPasteFixture: QtObject { id: searchPaste; function invalidateScope() {} }
    property QtObject searchFixture: QtObject {
        id: search
        property int runs: 0
        property int recentCalls: 0
        property string actualRoot: ""
        property string actualQuery: ""
        property string loadedUri: ""
        function run(root, text, walk) { actualRoot = root; actualQuery = text; ++runs }
        function cancel() {}
        function idle() {}
        function recent() { ++recentCalls }
        function loadPortable(uri) { loadedUri = uri }
    }
    property QtObject firstFixture: QtObject {
        id: first
        property string activeLocation: "file:///fixture/first"
        property var activeDirectoryModel: QtObject { function canonicalLocation(value) { return value } }
        property var directoryModel: QtObject { function homeLocation() { return "file:///fixture/home" } }
        property bool visible: true
        function forceActiveFocus() {}
        function transferProblem(message) { throw new Error(message) }
    }
    property QtObject secondFixture: QtObject {
        id: second
        property string activeLocation: "file:///fixture/second"
        property var activeDirectoryModel: QtObject { function canonicalLocation(value) { return value } }
        property var directoryModel: QtObject { function homeLocation() { return "file:///fixture/home" } }
        property bool visible: true
        function forceActiveFocus() {}
        function transferProblem(message) { throw new Error(message) }
    }
    function expect(ok, label) { if (!ok) throw new Error(label) }
    function scope(root, query, label) {
        expect(search.actualRoot === root && search.actualQuery === query,
               label + ": got " + search.actualRoot + " / " + search.actualQuery)
    }
    function open() {
        if (opened) return
        visible = true; opened = true
        OPENED_HANDLER
    }
    property QtObject definitions: QtObject { property bool visible: true; function close() { visible = false } }
    function close() {
        ABOUT_TO_HIDE_HANDLER
        opened = false; visible = false
        CLOSED_HANDLER
    }
    ACTUAL_METHODS
    PORTABLE_HANDLER
    Component.onCompleted: {
        try {
            everywhere = true
            showFor(first, "same"); debounce.fire()
            scope("file:///fixture/home", "same", "global search")
            close()
            expect(!definitions.visible, "smart folders closed with parent")
            const previousRuns = search.runs
            showFor(second, "same"); debounce.fire()
            expect(search.runs === previousRuns + 1, "reopened search must actually run a new query")
            scope("file:///fixture/second", "same", "normal search after closing home")
            const beforeReentry = search.runs
            showFor(first, "same"); debounce.fire()
            expect(search.runs === beforeReentry + 1, "visible re-entry must run again")
            scope("file:///fixture/first", "same", "same-query visible re-entry")
            everywhere = true
            showFor(second, "same"); debounce.fire()
            scope("file:///fixture/home", "same", "explicit home request while visible")
            everywhere = false
            showFor(second, "same"); debounce.fire()
            scope("file:///fixture/second", "same", "explicit normal request while visible")
            showPortable(second, "file:///fixture/saved.hicsquery")
            expect(loadingDefinition && search.loadedUri === "file:///fixture/saved.hicsquery" && !everywhere,
                   "portable search must start in visible dialog")
            onPortableReady("Saved title", "file:///fixture/saved", "portable")
            scope("file:///fixture/saved", "portable", "saved search scope")
            expect(!loadingDefinition && portableTitle === "Saved title", "portable title")
            showRecent(first)
            expect(recentMode && search.recentCalls === 1 && !portableUri && !portableTitle && !folderUri,
                   "recent mode must not retain the portable definition")
            showFor(second, "normal"); debounce.fire()
            scope("file:///fixture/second", "normal", "normal search after recent")
            close()
            expect(!owner && !everywhere && !branchMode && !recentMode && !loadingDefinition && !folderUri,
                   "closing must release previous search state")
            const oldRuns = search.runs
            submit()
            onPortableReady("Late result", "file:///fixture/stale", "late")
            expect(search.runs === oldRuns && !folderUri && !portableTitle,
                   "closed dialog must not execute or display a stale query")
            console.log("PASS search-session scope, visible re-entry, portable and recent transitions")
            Qt.exit(0)
        } catch (error) {
            console.error("FAIL search-session", error.toString())
            Qt.exit(1)
        }
    }
}
'''
bindings = source[source.index("    readonly property string queryRoot:"):source.index("    function beginSave()")]
fixture = fixture.replace("QUERY_BINDINGS", bindings)
fixture = fixture.replace("OPENED_HANDLER", handler("onOpened"))
fixture = fixture.replace("ABOUT_TO_HIDE_HANDLER", handler("onAboutToHide"))
fixture = fixture.replace("CLOSED_HANDLER", handler("onClosed"))
fixture = fixture.replace("ACTUAL_METHODS", "\n".join(method(name) for name in (
    "showPortable", "showRecent", "showFor", "submit", "restart")))
fixture = fixture.replace("PORTABLE_HANDLER", method("onPortableReady", 8))
with tempfile.TemporaryDirectory(prefix="search-session-", dir=scratch) as work:
    work = Path(work)
    path = work / "SearchSession.qml"
    path.write_text(fixture)
    env = dict(os.environ, QT_FORCE_STDERR_LOGGING="1", XDG_RUNTIME_DIR=str(work), QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software")
    result = sp.run([qml, path], env=env, capture_output=True, text=True, timeout=30)
    print(result.stdout + result.stderr, end="")
    if result.returncode or "PASS search-session" not in result.stderr + result.stdout:
        raise SystemExit(result.returncode or 1)
manager = (a.source / "HicsFileManager.qml").read_text()
if not re.search(r'action\(\s*"search"[^{}]*\["Ctrl\+Shift\+F"\][^{}]*\{\s*searchDialog\.everywhere = false;?\s*searchDialog\.showFor\(activeFileView, ""\)', manager, re.S):
    raise SystemExit("ordinary Ctrl+Shift+F route does not explicitly request the current folder")
print("PASS ordinary search action scope")
