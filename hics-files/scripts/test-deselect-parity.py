#!/usr/bin/env python3
"""Compare actual explicit deselection routes with independent projection states."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess as sp
import tempfile

ROOT = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser()
parser.add_argument("--source", type=Path, default=ROOT / "qml/Hics/Files")
parser.add_argument("--catalog-dir", type=Path, default=ROOT / "i18n")
a = parser.parse_args()
manager = (a.source / "HicsFileManager.qml").read_text()
view = (a.source / "FileView.qml").read_text()
runner = Path(os.environ.get("QT_BIN_DIR", "/usr/lib/qt6/bin")) / "qmltestrunner"
scratch = Path(os.environ.get("TMPDIR", "/var/tmp/dpfm/tmp")).resolve(strict=True)
if not runner.is_file() or not scratch.is_dir() or any(p in scratch.parents or p == scratch for p in (Path("/tmp"), Path("/dev/shm"))):
    parser.error("Qt qmltestrunner and private disk-backed TMPDIR required")
mount = sp.check_output(["findmnt", "-n", "-o", "FSTYPE", "-T", scratch], text=True).split()
if not mount or any(kind in ("tmpfs", "ramfs") for kind in mount):
    parser.error("disk-backed TMPDIR required")


# The production attachSelectionContext shares the owner's Arc; clear_selection
# checks its own projecting flag before clearing that shared context. Reproduce
# this documented native boundary, not the native model or complete FileView.
helper = re.search(r"^    function clearVisibleSelection\(\) \{(?:[^\n]*\}|\n.*?^    \})", view, re.M | re.S).group()
active = re.search(r"^    readonly property var activeDirectoryModel:.*\n.*$", view, re.M).group()
retained = re.search(r"^    readonly property int retainedSelectionCount:.*$", view, re.M).group()
key = re.search(r"^            if \(\(event.modifiers & Qt.ControlModifier\) && \(event.modifiers & Qt.ShiftModifier\)\) .*clear(?:Visible)?Selection\(\)", view, re.M).group()
status = re.search(r"^        ToolbarButton \{\n            objectName: \"clearAllSelectionButton\".*?^        \}", manager, re.M | re.S).group()
context = re.findall(r'^            HicsMenuItem \{ actionId: "clear";.*$', view, re.M)[-1]
action = re.search(r'^            action\("clear",.*$', manager, re.M).group()
registry = "\n".join(re.search(rf"^        function {name}\(.*?^        \}}", manager, re.M | re.S).group() for name in ("action", "dispatch"))
fixture = r'''import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtTest
import Hics.Files 1.0
Item {
    id: window
    width: 640; height: 480
    property bool anyModalOpen: false
    property bool secondaryActive: false
    readonly property Item activeFileView: secondaryActive ? secondary : primary
    readonly property Item selectionStatusView: activeFileView
    readonly property var selectionStatusModel: selectionStatusView.activeDirectoryModel
    readonly property var folder: activeFileView.activeDirectoryModel
    property var bindingNames: ({})
    function keysFor(binding, keys) { return keys }
    component RecordingModel: QtObject {
        required property QtObject state
        property bool projecting: false
        property bool busy: false
        property bool creatingDirectory: false
        property bool volumeReadOnly: false
        property int clears: 0
        readonly property int retainedSelectionCount: state.retained
        function clearSelection() { ++clears; if (!projecting) state.retained = 0 }
    }
    component RecordedView: FocusScope {
        id: root
        width: 300; height: 240
        property QtObject state: QtObject { property int retained: 3 }
        property RecordingModel directoryModel: RecordingModel { state: root.state }
        property RecordingModel columnModel: RecordingModel { state: root.state }
        property bool columnsActive: true
        property bool switching: false
        property bool newFolderEditing: false
        property bool externalModalOpen: window.anyModalOpen
        property bool typeAheadComposing: false
        property var contextCommands: ({})
        property alias contextMenu: contextMenu
        property var loader: ({item: {activeDirectoryModel: columnModel}})
        ACTIVE
        RETAINED
        HELPER
        Keys.onPressed: event => {
            if (newFolderEditing || typeAheadComposing || event.isAutoRepeat) return
            if (event.key !== Qt.Key_Space || event.modifiers !== (Qt.ControlModifier | Qt.ShiftModifier)) return
            KEY
            event.accepted = true
        }
        Menu {
            id: contextMenu
            x: 10; y: 30
            CONTEXT
        }
    }
    RecordedView { id: primary; x: 0; y: 0 }
    RecordedView { id: secondary; x: 310; y: 0 }
    ColumnLayout {
        y: 300; width: window.width
        STATUS
    }
    QtObject {
        id: registry
        readonly property string selection: qsTranslate("HicsFileManager", "Select a file or folder first")
        readonly property string unavailable: qsTranslate("HicsFileManager", "Wait for the folder to finish loading")
        readonly property string busy: folder.busy || folder.creatingDirectory ? unavailable : ""
        readonly property var actions: [ ACTION ]
        REGISTRY
    }
    TestCase {
        name: "DeselectParity"
        when: windowShown
        function init() {
            window.secondaryActive = false
            window.anyModalOpen = false
            for (const v of [primary, secondary]) {
                v.columnsActive = true; v.switching = false; v.newFolderEditing = false; v.typeAheadComposing = false
                v.directoryModel.busy = false; v.directoryModel.projecting = false
                v.columnModel.busy = false; v.columnModel.projecting = false
                v.state.retained = 3
            }
        }
        function reset(v) { v.state.retained = 3; wait(0) }
        function route(v, kind, expected) {
            reset(v)
            v.forceActiveFocus()
            if (kind === "keyboard") {
                keyClick(Qt.Key_Space, Qt.ControlModifier | Qt.ShiftModifier)
            } else if (kind === "status") {
                const button = findChild(window, "clearAllSelectionButton")
                verify(button.visible)
                compare(button.Accessible.name, EXPECTED_STATUS)
                mouseClick(button)
            } else if (kind === "context") {
                v.contextMenu.open()
                tryCompare(v.contextMenu, "opened", true)
                const item = v.contextMenu.itemAt(0)
                compare(item.text, EXPECTED_DESELECT)
                mouseClick(item)
                if (v.contextMenu.opened) v.contextMenu.close()
                tryCompare(v.contextMenu, "opened", false)
            } else {
                compare(registry.actions[0].title, EXPECTED_DESELECT)
                compare(registry.actions[0].keys[0], "Ctrl+Shift+Space")
                registry.dispatch("clear")
            }
            compare(v.state.retained, expected, kind)
        }
        function routes(v, expected) {
            for (const kind of ["keyboard", "status", "context", "palette"]) route(v, kind, expected)
        }
        function test_rootProjecting() { primary.directoryModel.projecting = true; routes(primary, 0) }
        function test_activeProjecting() { primary.columnModel.projecting = true; routes(primary, 3) }
        function test_ordinaryRoot() { primary.columnsActive = false; routes(primary, 0); primary.directoryModel.projecting = true; routes(primary, 3) }
        function test_split() {
            window.secondaryActive = true
            secondary.directoryModel.projecting = true
            routes(secondary, 0)
            compare(primary.state.retained, 3)
            secondary.columnModel.projecting = true
            routes(secondary, 3)
            compare(primary.state.retained, 3)
        }
        function test_guards() {
            primary.columnModel.busy = true; routes(primary, 3); primary.columnModel.busy = false
            primary.switching = true; routes(primary, 3); primary.switching = false
            primary.newFolderEditing = true; routes(primary, 3); primary.newFolderEditing = false
            primary.typeAheadComposing = true; routes(primary, 3); primary.typeAheadComposing = false
            window.anyModalOpen = true; routes(primary, 3); window.anyModalOpen = false
            routes(primary, 0)
        }
        function test_empty() {
            primary.state.retained = 0
            wait(0)
            verify(!findChild(window, "clearAllSelectionButton").visible)
            verify(!primary.contextMenu.itemAt(0).enabled)
            verify(!registry.dispatch("clear"))
            primary.forceActiveFocus()
            keyClick(Qt.Key_Space, Qt.ControlModifier | Qt.ShiftModifier)
            compare(primary.state.retained, 0)
        }
    }
}
'''
for marker, value in {"ACTIVE": active, "RETAINED": retained, "HELPER": helper, "KEY": key,
                      "STATUS": status.replace('qsTr(', 'qsTranslate("HicsFileManager", '),
                      "CONTEXT": context.replace('qsTr(', 'qsTranslate("FileView", '),
                      "ACTION": action.replace('qsTr(', 'qsTranslate("HicsFileManager", '),
                      "REGISTRY": registry}.items():
    fixture = re.sub(r"\b" + marker + r"\b", lambda _: value, fixture)
with tempfile.TemporaryDirectory(prefix="deselect-parity-", dir=scratch) as directory:
    work = Path(directory)
    module = work / "Hics/Files"
    module.mkdir(parents=True)
    for name in ("ToolbarButton.qml", "MaterialIcon.qml", "Motion.qml", "TokenValues.js", "HicsMenuItem.qml", "MenuPlate.qml"):
        shutil.copyfile(a.source / name, module / name)
    (module / "qmldir").write_text("module Hics.Files\nsingleton Theme 1.0 Theme.qml\nsingleton Motion 1.0 Motion.qml\nToolbarButton 1.0 ToolbarButton.qml\nMaterialIcon 1.0 MaterialIcon.qml\nHicsMenuItem 1.0 HicsMenuItem.qml\nMenuPlate 1.0 MenuPlate.qml\nsingleton Format 1.0 Format.qml\n")
    (module / "Format.qml").write_text('pragma Singleton\nimport QtQuick\nQtObject { function pair(pattern, first, second) { return pattern.arg(first).arg(second) } function number(value) { return String(value) } function dataSizeText(value) { return String(value) + " B" } }\n')
    theme = (a.source / "Theme.qml").read_text()
    theme = theme.replace("id: themeRoot", '''id: themeRoot
    property QtObject fixturePreferences: QtObject {
        property int uiScale: 100
        property bool reduceMotion: true
        property bool highContrast: false
        property bool compactRows: false
        property int themeMode: 0
    }
    readonly property var hicsPreferences: fixturePreferences
    readonly property bool hicsReducedMotion: true
    readonly property bool hicsHighContrast: false
    readonly property QtObject hicsPalette: QtObject { property var colours: ({}) }
''', 1)
    for font in ("GoogleSansFlex.ttf", "MaterialSymbolsRounded.ttf"):
        theme = theme.replace("qrc:/hics/files/fonts/" + font, (ROOT / "data/fonts" / font).as_uri())
    (module / "Theme.qml").write_text(theme)
    path = work / "tst_deselect_parity.qml"
    env = dict(os.environ, XDG_RUNTIME_DIR=directory, QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software")
    # The fixture tests both compiled catalogues even when one fails.
    failed = False
    for language in ("en", "ru"):
        expected = ("Clear all selection", "Deselect") if language == "en" else ("Снять всё выделение", "Снять выделение")
        path.write_text(fixture.replace("EXPECTED_STATUS", json.dumps(expected[0])).replace("EXPECTED_DESELECT", json.dumps(expected[1])))
        result = sp.run([runner, "-input", path, "-import", work, "-translation", a.catalog_dir.resolve(strict=True) / f"hics-files_{language}.qm"], env=env, capture_output=True, text=True, timeout=30)
        print(language, result.stdout + result.stderr, end="\n")
        failed |= bool(result.returncode) or "DeselectParity::test_rootProjecting()" not in result.stdout
    raise SystemExit(int(failed))
