#!/usr/bin/env python3
"""Exercise named search palette actions with real Qt Quick Test input and actual QML handlers."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess as sp
import tempfile
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser()
parser.add_argument("--source", type=Path, default=ROOT / "qml/Hics/Files")
a = parser.parse_args()
manager = (a.source / "HicsFileManager.qml").read_text()
palette = (a.source / "CommandPalette.qml").read_text()
# Search session test already exercises the underlying dialog methods. Here
# record calls at that boundary, using the actual registry and palette logic.
# Preserve the original HicsFileManager translation context for its qsTr label
# when embedding that action in a differently named Qt Quick Test fixture.
runner = Path(os.environ.get("QT_BIN_DIR", "/usr/lib/qt6/bin")) / "qmltestrunner"
scratch = Path(os.environ.get("TMPDIR", "/var/tmp/dpfm/tmp")).resolve(strict=True)
if not runner.is_file() or not scratch.is_dir() or any(p in scratch.parents or p == scratch for p in (Path("/tmp"), Path("/dev/shm"))):
    parser.error("Qt qmltestrunner and private disk-backed TMPDIR required")
mount = sp.check_output(["findmnt", "-n", "-o", "FSTYPE", "-T", scratch], text=True).split()
if not mount or any(kind in ("tmpfs", "ramfs") for kind in mount):
    parser.error("disk-backed TMPDIR required")


def block(source, indent, start):
    pad = " " * indent
    match = re.search(rf"^{pad}{re.escape(start)}[^\n]*\{{\n.*?^{pad}\}}", source, re.M | re.S)
    if match is None:
        raise ValueError(f"missing QML block {start}")
    return match.group()


palette = sp.check_output([runner.with_name("qmlformat"), a.source / "CommandPalette.qml"], text=True)
actions = re.findall(r'action\(\s*"search",.*?(?=,\s*action\(\s*"refresh",)', manager, re.S)
if len(actions) != 1 or any(actions[0].count(f'"{code}",') != 1 for code in ("searchHome", "recentFiles")):
    raise ValueError('Missing QML contract: actions')
registry_methods = "\n".join(block(manager, 8, f"function {name}(") for name in ("action", "routed", "dispatch"))
palette_methods = "\n".join(block(palette, 4, name) for name in (
    "function rank(", "readonly property var matches:", "readonly property var displayed:", "function execute(", "onOpened:", "onClosed:"))
term = re.search(r"^    readonly property string term:.*$", palette, re.M).group()
selected = re.search(r"^    readonly property string selectedCode:.*$", palette, re.M).group()
query_handlers = re.search(r"^                onTextChanged:.*$", palette, re.M).group() + "\n" + block(palette, 16, "Keys.onPressed:")
click_handler = re.search(r"^                onClicked: popup.execute\(command.code\)$", palette, re.M).group()
row_keys = "\n".join(re.findall(r"^                Keys.on(?:Return|Enter|Space)Pressed: if \(enabled\)\s+popup.execute\(command.code\)$", palette, re.M))
if not (row_keys):
    raise ValueError('Missing QML contract: row_keys')
run_handler = block(manager, 8, "onRunning:")

fixture = r'''import QtQuick
import QtQuick.Controls
import QtTest
Item {
    id: window
    width: 650; height: 480
    property var bindingNames: ({})
    function keysFor(binding, keys) { return keys }
    property Item activeFileView: Item { }
    property alias registry: registry
    QtObject { id: folder; property bool volumeReadOnly: false }
    QtObject {
        id: searchDialog
        property bool everywhere: false
        property string last: ""
        property string lastQuery: ""
        property int runs: 0
        function showFor(view, query) {
            if (view !== window.activeFileView) throw Error("wrong search owner")
            last = everywhere ? "home" : "folder"; lastQuery = query; ++runs
        }
        function showRecent(view) {
            if (view !== window.activeFileView) throw Error("wrong recent owner")
            last = "recent"; ++runs
        }
    }
    QtObject {
        id: filterBar
        property int opened: 0
        property QtObject navigationItem: QtObject { property string text: "" }
        function open() { ++opened }
    }
    QtObject { id: keyModel; function commandKey(text) { return text.toLowerCase() } }
    QtObject { id: queryPaste; function invalidateScope() {} }
    QtObject {
        id: registry
        readonly property var actions: [ ACTIONS ]
        REGISTRY_METHODS
    }
    Dialog {
        id: popup
        parent: window
        width: 560; height: 360
        modal: true
        property Item previous: null
        property var recent: []
        property string pending: ""
        property bool helpMode: false
        readonly property bool exMode: !helpMode && query.text.trim().startsWith(":")
        property var pendingEx: null
        property var exContext: null
        readonly property int tabKeyCode: 0x01000001
        readonly property int backtabKeyCode: 0x01000002
        property var registryModel: registry
        signal running(string code, string text)
        TERM
        SELECTED
        PALETTE_METHODS
        RUN_HANDLER
        contentItem: Column {
            TextField {
                id: query
                width: parent.width
                QUERY_HANDLERS
            }
            ListView {
                id: list
                width: parent.width; height: parent.height - query.height
                model: popup.displayed
                activeFocusOnTab: true
                keyNavigationEnabled: true
                delegate: ItemDelegate {
                    required property var modelData
                    readonly property var command: modelData.item
                    objectName: "command-" + command.code
                    width: ListView.view.width; height: 48
                    text: command.title
                    enabled: !command.reason
                    focusPolicy: Qt.StrongFocus
                    activeFocusOnTab: true
                    ROW_KEYS
                    CLICK_HANDLER
                }
            }
        }
    }
    TestCase {
        name: "NamedSearchPalette"
        when: windowShown
        function selectTitle(title, code) {
            popup.open()
            tryVerify(() => popup.opened)
            query.text = title
            tryVerify(() => popup.matches.length > 0, 1000, "named command must be discoverable: " + title)
            compare(popup.matches[0].item.code, code)
            tryCompare(list, "count", popup.displayed.length)
            list.currentIndex = 0
        }
        function test_commands() {
            const home = qsTranslate("FolderPlaceholder", "Search home folder")
            const recent = qsTranslate("SearchDialog", "Recent files")
            compare(home, EXPECTED_HOME)
            compare(recent, EXPECTED_RECENT)
            selectTitle(home, "searchHome")
            query.forceActiveFocus()
            keyClick(Qt.Key_Return)
            tryCompare(searchDialog, "last", "home")
            compare(searchDialog.runs, 1)
            tryVerify(() => !popup.visible)
            selectTitle(recent, "recentFiles")
            tryVerify(() => list.itemAtIndex(0) !== null)
            mouseClick(list.itemAtIndex(0))
            tryCompare(searchDialog, "last", "recent")
            compare(searchDialog.runs, 2)
            tryVerify(() => !popup.visible)
            // Home scope must not contaminate ordinary Find files.
            searchDialog.everywhere = true
            selectTitle(qsTranslate("HicsFileManager", "Find in subfolders"), "search")
            query.forceActiveFocus()
            keyClick(Qt.Key_Return)
            tryCompare(searchDialog, "last", "folder")
            compare(searchDialog.runs, 3)
            tryVerify(() => !popup.visible)
            // Existing prefix route must still dispatch query and home scope.
            popup.open(); tryVerify(() => popup.opened); query.text = "/needle"
            tryCompare(popup, "selectedCode", "global")
            query.forceActiveFocus(); keyClick(Qt.Key_Return)
            tryCompare(searchDialog, "lastQuery", "needle")
            compare(searchDialog.last, "home"); compare(searchDialog.runs, 4)
        }
        function cleanup() {
            if (popup.visible) popup.close()
            tryVerify(() => !popup.visible)
        }
        function test_route_tab_global() {
            tryVerify(() => !popup.visible)
            popup.open(); tryVerify(() => popup.opened)
            const oldRuns = searchDialog.runs
            query.text = "/draft needle"; query.forceActiveFocus()
            tryCompare(popup, "selectedCode", "global")
            keyClick(Qt.Key_Tab)
            compare(query.text, "/draft needle", "Tab must not replace the global query payload")
            compare(popup.selectedCode, "global")
            tryVerify(() => !query.activeFocus, 1000, "route Tab must permit focus traversal")
            for (let attempt = 0; attempt < 4 && !query.activeFocus; ++attempt)
                keyClick(Qt.Key_Tab, Qt.ShiftModifier)
            verify(query.activeFocus, "Backtab should return to the query")
            compare(query.text, "/draft needle")
            keyClick(Qt.Key_Tab)
            tryVerify(() => list.itemAtIndex(0) !== null)
            for (let attempt = 0; attempt < 4 && !list.itemAtIndex(0).activeFocus; ++attempt)
                keyClick(Qt.Key_Tab)
            verify(list.itemAtIndex(0).activeFocus, "Tab should reach the routed result")
            keyClick(Qt.Key_Return)
            tryCompare(searchDialog, "lastQuery", "draft needle")
            compare(searchDialog.last, "home"); compare(searchDialog.runs, oldRuns + 1)
            tryVerify(() => !popup.visible)
        }
        function test_route_tab_local() {
            popup.open(); tryVerify(() => popup.opened)
            const oldOpened = filterBar.opened
            query.text = "@draft filter"; query.forceActiveFocus()
            tryCompare(popup, "selectedCode", "local")
            keyClick(Qt.Key_Tab)
            compare(query.text, "@draft filter")
            compare(popup.selectedCode, "local")
            tryVerify(() => !query.activeFocus)
            tryVerify(() => list.itemAtIndex(0) !== null)
            for (let attempt = 0; attempt < 4 && !list.itemAtIndex(0).activeFocus; ++attempt)
                keyClick(Qt.Key_Tab)
            verify(list.itemAtIndex(0).activeFocus)
            keyClick(Qt.Key_Return)
            tryCompare(filterBar.navigationItem, "text", "draft filter")
            compare(filterBar.opened, oldOpened + 1)
            tryVerify(() => !popup.visible)
        }
        function test_route_tab_normal() {
            popup.open(); tryVerify(() => popup.opened)
            // Ordinary action name completion remains unchanged, including
            // locale-specific title and a second Tab exiting the field.
            const title = qsTranslate("FolderPlaceholder", "Search home folder")
            query.text = title.slice(0, title.length - 1); query.forceActiveFocus()
            tryCompare(popup, "selectedCode", "searchHome")
            keyClick(Qt.Key_Tab)
            compare(query.text, title)
            verify(query.activeFocus)
            keyClick(Qt.Key_Tab)
            tryVerify(() => !query.activeFocus)
            popup.close()
        }
    }
}
'''
for name, text in {"ACTIONS": "\n".join(actions).strip().rstrip(",").replace('qsTr("Find in subfolders")', 'qsTranslate("HicsFileManager", "Find in subfolders")'), "REGISTRY_METHODS": registry_methods,
                   "TERM": term, "SELECTED": selected, "PALETTE_METHODS": palette_methods,
                   "RUN_HANDLER": run_handler, "QUERY_HANDLERS": query_handlers, "CLICK_HANDLER": click_handler, "ROW_KEYS": row_keys}.items():
    fixture = fixture.replace(name, text)
with tempfile.TemporaryDirectory(prefix="search-palette-", dir=scratch) as directory:
    path = Path(directory) / "tst_search_palette.qml"
    env = dict(os.environ, XDG_RUNTIME_DIR=directory, QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software")
    for language in ("en", "ru"):
        translation = ROOT / "i18n" / f"hics-files_{language}.qm"
        catalog = ET.parse(translation.with_suffix(".ts")).getroot()
        localized = {}
        for context, source, marker in (("FolderPlaceholder", "Search home folder", "EXPECTED_HOME"),
                                        ("SearchDialog", "Recent files", "EXPECTED_RECENT")):
            matches = [m.findtext("translation") for c in catalog.findall("context") if c.findtext("name") == context
                       for m in c.findall("message") if m.findtext("source") == source]
            if not (len(matches) == 1 and matches[0]):
                raise ValueError(f"Unexpected translations for {context}/{source}: {matches!r}")
            localized[marker] = json.dumps(matches[0])
        path.write_text(fixture.replace("EXPECTED_HOME", localized["EXPECTED_HOME"]).replace("EXPECTED_RECENT", localized["EXPECTED_RECENT"]))
        result = sp.run([runner, "-input", path, "-translation", translation], env=env, capture_output=True, text=True, timeout=30)
        print(language, result.stdout + result.stderr, end="\n")
        if result.returncode or "NamedSearchPalette::test_commands()" not in result.stdout:
            raise SystemExit(result.returncode or 1)
