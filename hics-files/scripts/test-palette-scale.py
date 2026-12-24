#!/usr/bin/env python3
"""Actual CommandPalette delegate layout at product minimum and larger window sizes."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import tempfile

ROOT = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser()
parser.add_argument("--source", type=Path, default=ROOT / "qml/Hics/Files")
a = parser.parse_args()
runner = Path(os.environ.get("QT_BIN_DIR", "/usr/lib/qt6/bin")) / "qmltestrunner"
scratch = Path(os.environ.get("TMPDIR", "/var/tmp/dpfm/tmp")).resolve(strict=True)
if not runner.is_file() or not scratch.is_dir() or any(p in scratch.parents or p == scratch for p in (Path("/tmp"), Path("/dev/shm"))):
    parser.error("Qt qmltestrunner and private disk-backed TMPDIR required")
mount = sp.check_output(["findmnt", "-n", "-o", "FSTYPE", "-T", scratch], text=True).split()
if not mount or any(kind in ("tmpfs", "ramfs") for kind in mount):
    parser.error("disk-backed TMPDIR required")

fixture = r'''import QtQuick
import QtQuick.Controls
import QtQuick.Window
import QtTest
import Hics.Files 1.0
Item {
    id: root
    width: 850; height: 620
    property string last: ""
    property int calls: 0
    property var queryFontTarget: null
    property var keyFontTarget: null
    TextMetrics { id: queryMetrics; font: root.queryFontTarget ? root.queryFontTarget.font : Qt.application.font; text: "Search commands" }
    TextMetrics { id: keyMetrics; font: root.keyFontTarget ? root.keyFontTarget.font : Qt.application.font; text: "Ctrl+Shift+Down" }
    QtObject {
        id: registry
        readonly property var actions: [
            { code: "renameSelectBasenameOnly", title: qsTranslate("HicsFileManager", "Select only the name when renaming files"),
              symbol: "edit", keys: [], reason: "" },
            { code: "addRange", title: qsTranslate("HicsFileManager", "Add range to selection"),
              symbol: "select_all", keys: ["Ctrl+Shift+Down", "Ctrl+Shift+Up"], reason: "" },
            { code: "openNewWindow", title: qsTranslate("HicsFileManager", "Open in new window"), symbol: "open_in_new", keys: ["Ctrl+Shift+Enter"], reason: "" },
            { code: "copyPath", title: qsTranslate("HicsFileManager", "Copy path"), symbol: "link", keys: ["Ctrl+Shift+C"], reason: "" },
            { code: "singleClickOpen", title: qsTranslate("HicsFileManager", "Open files and folders with one click"), symbol: "touch_app", keys: [], reason: "" },
            { code: "zoomIn", title: qsTranslate("HicsFileManager", "Increase icon size"), symbol: "zoom_in", keys: ["Ctrl+=", "Ctrl++"], reason: "" }
        ]
        function routed(text) { return null }
    }
    QtObject { id: keyModel; function commandKey(text) { return text.toLowerCase() } }
    CommandPalette {
        id: popup
        registryModel: registry
        keyModel: keyModel
        onRunning: (code, text) => { root.last = code; ++root.calls }
    }
    TestCase {
        name: "PaletteScale"
        when: windowShown
        function textItem(item, value) {
            if (item.text === value && item.font !== undefined) return item
            for (const child of item.children) {
                const found = textItem(child, value)
                if (found) return found
            }
            return null
        }
        function cleanup() {
            if (popup.visible) popup.close()
            tryVerify(() => !popup.visible)
        }
        function placeWindow(dimensions) {
            const w = root.Window.window
            const x = dimensions[0] === 850 ? 47 : 137
            const y = dimensions[0] === 850 ? 31 : 59
            root.width = dimensions[0]; root.height = dimensions[1]
            w.width = dimensions[0]; w.height = dimensions[1]
            w.x = x; w.y = y
            tryCompare(w, "width", dimensions[0])
            tryCompare(w, "height", dimensions[1])
            tryCompare(w, "x", x); tryCompare(w, "y", y)
            compare(root.Screen.width, SCREEN_WIDTH)
            compare(root.Screen.height, SCREEN_HEIGHT)
            console.log("palette actual window", w.x, w.y, w.width, w.height, "screen", root.Screen.width, root.Screen.height)
        }
        function test_scale() {
            let baseQuery = 0
            let baseKeys = 0
            for (const scale of [100, 200]) {
                Theme.fixturePreferences.uiScale = scale
                tryCompare(Theme, "uiScalePercent", scale)
                for (const dimensions of [[850, 620], [640, 480]]) {
                    placeWindow(dimensions)
                    popup.showFor(root, false)
                    tryVerify(() => popup.opened)
                    const query = findChild(popup, "commandQuery")
                    const list = findChild(popup, "commandResults")
                    verify(!!query && !!list && list.height > 0)
                    for (const action of registry.actions.slice(0, 2)) {
                        query.text = action.title
                        tryVerify(() => list.count > 0 && list.itemAtIndex(0) !== null)
                        const row = list.itemAtIndex(0)
                        const label = textItem(row, action.title)
                        verify(!!label)
                        wait(30)
                        console.log("palette row", scale, dimensions[0], dimensions[1], action.code,
                                    "title", label.width, label.contentWidth, label.height, label.contentHeight,
                                    "truncated", label.truncated, "row", row.height, "list", list.height)
                        verify(!label.truncated, "translated command title must not be elided")
                        verify(label.contentWidth <= label.width + 1 && label.contentHeight <= label.height + 1,
                               "command title must fit its layout")
                        verify(row.contentItem.height + 1 >= label.contentHeight, "row must fit wrapped title")
                        const keys = textItem(row, action.keys.join(" · ") || "—")
                        verify(!!keys && keys.contentWidth <= keys.width + 1 && keys.contentHeight <= keys.height + 1,
                               "shortcut label must fit its layout")
                        const titleRight = label.mapToItem(row, label.width, 0).x
                        const keysLeft = keys.mapToItem(row, 0, 0).x
                        verify(titleRight <= keysLeft + 1, "title must not overlap shortcut")
                        if (action.code === "addRange" && dimensions[0] === 850) {
                            root.queryFontTarget = query; root.keyFontTarget = keys
                            wait(15)
                            if (scale === 100) { baseQuery = queryMetrics.advanceWidth; baseKeys = keyMetrics.advanceWidth }
                            else {
                                console.log("palette font advance", baseQuery, queryMetrics.advanceWidth, baseKeys, keyMetrics.advanceWidth)
                                verify(queryMetrics.advanceWidth >= baseQuery * 1.9, "query font must scale")
                                verify(keyMetrics.advanceWidth >= baseKeys * 1.9, "shortcut font must scale")
                            }
                        }
                        list.positionViewAtIndex(0, ListView.Contain)
                        const oldCalls = root.calls
                        if (action.code === "renameSelectBasenameOnly") {
                            query.forceActiveFocus(); keyClick(Qt.Key_Return)
                        } else {
                            // Derive coordinates from the real delegate, not the
                            // screen. Click inside the visible portion if needed.
                            const y = Math.max(2, Math.min(row.height / 2, list.height / 2))
                            mouseClick(row, row.width / 2, y)
                        }
                        tryCompare(root, "last", action.code)
                        compare(root.calls, oldCalls + 1)
                        tryVerify(() => !popup.visible)
                        if (action.code !== "addRange") { popup.showFor(root, false); tryVerify(() => popup.opened) }
                    }
                }
            }
        }
        function test_scroll() {
            Theme.fixturePreferences.uiScale = 200
            placeWindow([640, 480])
            popup.recent = []
            popup.showFor(root, false)
            tryVerify(() => popup.opened)
            const list = findChild(popup, "commandResults")
            tryCompare(list, "count", registry.actions.length)
            list.forceActiveFocus()
            verify(list.activeFocus)
            tryCompare(list, "currentIndex", 0)
            for (let i = 1; i < list.count; ++i) {
                keyClick(Qt.Key_Down)
                tryCompare(list, "currentIndex", i)
                tryVerify(() => list.itemAtIndex(i) !== null)
                const row = list.itemAtIndex(i)
                tryVerify(() => {
                    const y = row.mapToItem(list, 0, 0).y
                    return y >= -1 && y + row.height <= list.height + 1
                }, 1000, "keyboard current wrapped row must be visible")
                // No vertical overlap with previous visible row.
                const prev = list.itemAtIndex(i - 1)
                if (prev) verify(prev.y + prev.height <= row.y + 1, "wrapped rows overlap")
            }
            verify(list.activeFocus, "keyboard result list keeps focus")
            keyClick(Qt.Key_Return)
            tryCompare(root, "last", registry.actions[registry.actions.length - 1].code)
            tryVerify(() => !popup.visible)
        }
    }
}
'''
with tempfile.TemporaryDirectory(prefix="palette-scale-", dir=scratch) as directory:
    work = Path(directory)
    module = work / "Hics/Files"
    native = work / "Hics/Native"
    module.mkdir(parents=True)
    native.mkdir(parents=True)
    for name in ("CommandPalette.qml", "ToolbarButton.qml", "MaterialIcon.qml", "Motion.qml", "TokenValues.js"):
        shutil.copyfile(a.source / name, module / name)
    (module / "qmldir").write_text("module Hics.Files\nsingleton Theme 1.0 Theme.qml\nsingleton Motion 1.0 Motion.qml\nToolbarButton 1.0 ToolbarButton.qml\nMaterialIcon 1.0 MaterialIcon.qml\nCommandPalette 1.0 CommandPalette.qml\nTextPasteMenu 1.0 TextPasteMenu.qml\nTextPasteStatus 1.0 TextPasteStatus.qml\n")
    # The clipboard policy is unexercised: ordinary idle GUI layout only.
    (native / "qmldir").write_text("module Hics.Native\nFilenamePastePolicy 1.0 FilenamePastePolicy.qml\n")
    (native / "FilenamePastePolicy.qml").write_text("import QtQuick\nQtObject { property var target; property bool plainText: false; function invalidateScope() {} }\n")
    (module / "TextPasteMenu.qml").write_text("import QtQuick\nimport QtQuick.Controls\nMenu { property var editor; property var policy }\n")
    (module / "TextPasteStatus.qml").write_text("import QtQuick\nItem { property var policy; visible: false; implicitHeight: 0 }\n")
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
    path = work / "tst_palette_scale.qml"
    for width, height in ((1024, 768), (1600, 900)):
        # Official Qt offscreen QPA configfile schema. Verify the actual screen
        # metrics from the QML window, not simply the requested configuration.
        config = work / f"screen-{width}.json"
        config.write_text(json.dumps({"windowFrameMargins": False, "screens": [{"name": "fixture", "x": 0, "y": 0,
            "width": width, "height": height, "logicalDpi": 96, "logicalBaseDpi": 96, "dpr": 1.0}]}))
        path.write_text(fixture.replace("SCREEN_WIDTH", str(width)).replace("SCREEN_HEIGHT", str(height)))
        env = dict(os.environ, XDG_RUNTIME_DIR=directory, QT_QPA_PLATFORM=f"offscreen:configfile={config}", QT_QUICK_BACKEND="software")
        for language in ("en", "ru"):
            translation = ROOT / "i18n" / f"hics-files_{language}.qm"
            result = sp.run([runner, "-input", path, "-import", work, "-translation", translation], env=env, capture_output=True, text=True, timeout=30)
            print(language, width, height, result.stdout + result.stderr, end="\n")
            if result.returncode or "PaletteScale::test_scale()" not in result.stdout:
                raise SystemExit(result.returncode or 1)
