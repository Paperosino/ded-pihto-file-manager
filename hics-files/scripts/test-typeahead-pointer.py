#!/usr/bin/env python3
"""Compare actual type-ahead keyboard/mouse actions with real Qt controls and state."""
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


def block(source, indent, start):
    pad = " " * indent
    match = re.search(rf"^{pad}{re.escape(start)}[^\n]*\{{\n.*?^{pad}\}}", source, re.M | re.S)
    if match is None:
        raise ValueError(f"missing QML block {start}")
    return match.group()


methods = "\n".join(block(view, 4, name) for name in ("function clearTypeAhead(", "function searchPrefix("))
def named_block(source, indent, start, needle):
    pad = " " * indent
    pattern = re.compile(rf"^{pad}{re.escape(start)}[^\n]*\{{\n.*?^{pad}\}}", re.M | re.S)
    return next(match.group() for match in pattern.finditer(source) if needle in match.group())


expiry = named_block(view, 4, "Timer", "id: prefixTimer")
focus = block(view, 4, "onActiveFocusChanged:")
key = block(view, 8, 'if (event.key === root.windowKey("typeAheadNextKey"))')
input_change = block(view[view.index("id: typeInput"):], 12, "onTextEdited:")
status = re.search(r"^        RowLayout \{\n            id: statusBar\n.*?^        \}", manager, re.M | re.S)
if not (status):
    raise ValueError('Missing QML contract: status')
fixture = r'''import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtTest
import Hics.Files 1.0
Item {
    id: window
    width: 640; height: 480
    property bool anyModalOpen: false
    property Item selectionStatusView: root
    property var selectionStatusModel: directory
    QtObject {
        id: directory
        property bool busy: false
        property bool sorting: false
        property bool clipboardBusy: false
        property bool refreshing: false
        property string watchMechanism: ""
        property string volumeFreeBytes: "1024"
        property var requests: []
        property int clears: 0
        function clearTypeAhead() { ++clears }
        function findTypeAhead(prefix, index, reverse, includeCurrent) {
            requests = requests.concat([{prefix:prefix, index:index, reverse:reverse, includeCurrent:includeCurrent}])
        }
    }
    FocusScope {
        id: root
        width: parent.width; height: 320
        property bool newFolderEditing: false
        property bool simulatedPreedit: false
        property bool typeAheadComposing: simulatedPreedit || typeInput.inputMethodComposing
        readonly property string typeAheadText: typeInput.text
        readonly property string typeAheadStatus: typeAheadText.length ? qsTranslate("FileView", "Prefix: \"%1\" → %2").arg(typeAheadText).arg("needle.txt") : ""
        property int statusTotal: 10
        property int selectionCount: 1
        property string selectionSizeBytes: "12"
        property var activeDirectoryModel: directory
        property int currentIndex: 2
        property int previousPrefixLength: 0
        property bool typeAheadReverse: false
        property bool typeAheadIncludeCurrent: false
        property bool externalModalOpen: window.anyModalOpen
        function resetVim() {}
        function activated() {}
        function windowKey(name) { return name === "typeAheadNextKey" ? Qt.Key_F3 : -1 }
        function focusInput() { typeInput.forceActiveFocus() }
        METHODS
        EXPIRY
        FOCUS_HANDLER
        Keys.onPressed: event => { KEY_HANDLER }
        TextInput {
            id: typeInput
            width: 1; height: 1
            opacity: 0; focus: true
            Keys.forwardTo: [root]
            INPUT_CHANGE
        }
    }
    ColumnLayout {
        y: 335; width: parent.width
        STATUS_BAR
    }
    TextField { id: other; y: 400; width: 200 }
    TestCase {
        name: "TypeAheadPointer"
        when: windowShown
        function latest(reverse, count) {
            compare(directory.requests.length, count)
            const request = directory.requests[count-1]
            compare(request.prefix, "n")
            compare(request.index, 2)
            compare(request.reverse, reverse)
            compare(request.includeCurrent, false)
            verify(root.activeFocus)
            compare(root.typeAheadText, "n")
        }
        function test_pointer() {
            for (const scale of [100, 200]) {
                Theme.fixturePreferences.uiScale = scale
                tryCompare(Theme, "uiScalePercent", scale)
                root.focusInput()
                keyClick("n")
                tryVerify(() => root.typeAheadText === "n")
                const initial = directory.requests.length
                keyClick(Qt.Key_F3)
                latest(false, initial + 1)
                keyClick(Qt.Key_F3, Qt.ShiftModifier)
                latest(true, initial + 2)
                const previous = findChild(statusBar, "typeAheadPreviousMatch")
                const next = findChild(statusBar, "typeAheadNextMatch")
                verify(!!previous && !!next, "match actions must have visible pointer controls")
                compare(previous.Accessible.name, EXPECTED_PREVIOUS)
                compare(next.Accessible.name, EXPECTED_NEXT)
                compare(previous.Accessible.description, qsTranslate("HicsFileManager", "Keyboard shortcut: %1").arg("Shift+F3"))
                compare(next.Accessible.description, qsTranslate("HicsFileManager", "Keyboard shortcut: %1").arg("F3"))
                verify(previous.toolTipText.includes("Shift+F3") && next.toolTipText.includes("F3"))
                verify(previous.visible && next.visible && previous.enabled && next.enabled)
                verify(previous.width >= 44 && previous.height >= 44 && next.width >= 44 && next.height >= 44)
                tryVerify(() => previous.x + previous.width <= next.x + 1, 200, "pointer targets overlap")
                const status = findChild(statusBar, "statusLabel")
                const selectionSize = findChild(statusBar, "statusSelectionSize")
                verify(previous.x >= 0 && next.x + next.width <= statusBar.width + 1, "targets must fit compact status bar")
                verify(status.width > 0 && status.x + status.width <= previous.x + 1 && next.x + next.width <= selectionSize.x + 1)
                console.log("typeahead status geometry", scale, status.width, status.contentWidth, "truncated", status.truncated,
                            "targets", previous.width, next.width, "status width", statusBar.width)
                verify(!status.truncated, "short representative prefix and selection count fit compact status")
                mouseClick(next)
                latest(false, initial + 3)
                mouseClick(previous)
                latest(true, initial + 4)
                directory.busy = true
                verify(!previous.enabled && !next.enabled)
                mouseClick(next)
                compare(directory.requests.length, initial + 4)
                directory.busy = false
                directory.sorting = true
                verify(!previous.enabled && !next.enabled)
                mouseClick(previous)
                compare(directory.requests.length, initial + 4)
                directory.sorting = false
                root.newFolderEditing = true
                verify(!previous.enabled && !next.enabled)
                root.newFolderEditing = false
                window.anyModalOpen = true
                verify(!previous.enabled && !next.enabled)
                window.anyModalOpen = false
                root.simulatedPreedit = true
                verify(!previous.enabled && !next.enabled)
                mouseClick(previous)
                compare(directory.requests.length, initial + 4)
                root.simulatedPreedit = false
                verify(previous.enabled && next.enabled)
                mouseClick(next)
                latest(false, initial + 5)
                other.forceActiveFocus()
                compare(root.typeAheadText, "")
                verify(!next.visible && !previous.visible)
                root.focusInput(); keyClick("n")
                tryCompare(root, "typeAheadText", "n")
                verify(next.visible)
                tryCompare(root, "typeAheadText", "", 1500)
                verify(!next.visible && !previous.visible)
            }
        }
    }
}
'''
for marker, value in {
    "METHODS": methods, "EXPIRY": expiry, "FOCUS_HANDLER": focus,
    "KEY_HANDLER": key, "INPUT_CHANGE": input_change,
    "STATUS_BAR": status.group().replace('qsTr(', 'qsTranslate("HicsFileManager", '),
}.items():
    fixture = fixture.replace(marker, value)
with tempfile.TemporaryDirectory(prefix="typeahead-pointer-", dir=scratch) as directory:
    work = Path(directory)
    module = work / "Hics/Files"
    module.mkdir(parents=True)
    for name in ("ToolbarButton.qml", "MaterialIcon.qml", "Motion.qml", "TokenValues.js"):
        shutil.copyfile(a.source / name, module / name)
    (module / "qmldir").write_text("module Hics.Files\nsingleton Theme 1.0 Theme.qml\nsingleton Motion 1.0 Motion.qml\nToolbarButton 1.0 ToolbarButton.qml\nMaterialIcon 1.0 MaterialIcon.qml\nsingleton Format 1.0 Format.qml\n")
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
    path = work / "tst_typeahead_pointer.qml"
    env = dict(os.environ, XDG_RUNTIME_DIR=directory, QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software")
    for language in ("en", "ru"):
        expected = ("Previous match", "Next match") if language == "en" else ("Предыдущее совпадение", "Следующее совпадение")
        path.write_text(fixture.replace("EXPECTED_PREVIOUS", json.dumps(expected[0])).replace("EXPECTED_NEXT", json.dumps(expected[1])))
        translation = a.catalog_dir.resolve(strict=True) / f"hics-files_{language}.qm"
        result = sp.run([runner, "-input", path, "-import", work, "-translation", translation], env=env, capture_output=True, text=True, timeout=30)
        print(language, result.stdout + result.stderr, end="\n")
        if result.returncode or "TypeAheadPointer::test_pointer()" not in result.stdout:
            raise SystemExit(result.returncode or 1)
