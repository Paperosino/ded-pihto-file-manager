#!/usr/bin/env python3
"""Qt Quick Test of real ToolbarButton and EmptyState at product UI scale 100/200%."""
import argparse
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
import QtQuick.Layouts
import QtTest
import Hics.Files 1.0
Item {
    id: root
    width: 650; height: 480
    ToolbarButton {
        id: normal
        x: 15; y: 10
        text: "Open folder"
        symbol: "folder"
        property int clicks: 0
        onClicked: ++clicks
    }
    ToolbarButton {
        id: pointOverride
        x: 250; y: 10
        text: "Open folder"
        font.pointSize: Theme.bodySmallPointSize
        font.variableAxes: ({ "opsz": Theme.bodySmallPointSize })
    }
    ToolbarButton {
        id: pixelOverride
        x: 450; y: 10
        text: "Open folder"
        font.pixelSize: Theme.fontLarge
    }
    RiskDialog {
        id: risk
        width: Math.min(330, parent ? parent.width - 32 : 330)
        fileName: "photo.sh"
        execChoice: true
    }
    RowLayout {
        id: actions
        y: 350
        width: 310
        DialogActionButton { text: "Отмена" }
        DialogActionButton { text: "Показать отчёт в папке" }
        DialogActionButton { text: "Закрыть" }
    }
    ToolbarButton {
        id: narrow
        x: 360; y: 160; width: 110
        text: "Открыть папку назначения"
        hoverEnabled: true
    }
    EmptyState {
        id: state
        x: 20; y: 130; width: 300; height: 210
        reason: qsTranslate("FolderPlaceholder", "The folder did not respond in time. Retry or go to the parent folder.")
        primaryText: qsTranslate("FolderPlaceholder", "Go to parent folder")
        primarySymbol: "arrow_upward"
        secondaryText: qsTranslate("FolderPlaceholder", "Search home folder")
        secondarySymbol: "search"
        property int firstCalls: 0
        property int secondCalls: 0
        onPrimaryRequested: ++firstCalls
        onSecondaryRequested: ++secondCalls
    }
    property var label: normal.contentItem.item?.children.find(item => item.text === normal.text)
    property var glyph: normal.contentItem.item?.children.find(item => item.symbol === normal.symbol)
    TextMetrics { id: metrics; font: label.font; text: "Open folder" }
    TextMetrics { id: pointMetrics; font: pointOverride.contentItem.item?.children.find(item => item.text === pointOverride.text).font; text: "Open folder" }
    TextMetrics { id: pixelMetrics; font: pixelOverride.contentItem.item?.children.find(item => item.text === pixelOverride.text).font; text: "Open folder" }
    TestCase {
        name: "EmptyStateScale"
        when: windowShown
        function textItem(button) { return button.contentItem.item?.children.find(item => item.text === button.text) }
        function visibleButton(button) {
            const y = button.mapToItem(state, 0, 0).y
            return y >= -1 && y + button.height <= state.height + 1
        }
        function test_order_runtime() {
            normal.hoverEnabled = true
            normal.compact = true
            normal.destructive = true
            const tooltip = findChild(normal, "toolbarToolTip")
            verify(!!tooltip)
            mouseMove(root, root.width - 4, root.height - 4)
            mouseMove(normal, Math.floor(normal.width / 2), Math.floor(normal.height / 2))
            tryCompare(normal, "hovered", true)
            tooltip.delay = 0
            mouseMove(root, root.width - 4, root.height - 4)
            mouseMove(normal, Math.floor(normal.width / 2), Math.floor(normal.height / 2))
            tryVerify(() => tooltip.visible, 1500)
            compare(tooltip.text, normal.text)
            mouseMove(root, root.width - 4, root.height - 4)
            tryVerify(() => !tooltip.visible)
            normal.forceActiveFocus()
            const before = normal.clicks
            keyClick(Qt.Key_Return)
            compare(normal.clicks, before)
            keyClick(Qt.Key_Enter)
            compare(normal.clicks, before)
            keyClick(Qt.Key_Space)
            compare(normal.clicks, before + 1)
            mouseClick(normal)
            compare(normal.clicks, before + 2)
            normal.compact = false
            normal.destructive = false
        }
        function verifyActions() {
            tryVerify(() => actions.children.every(button => {
                const caption = textItem(button)
                return caption && caption.contentWidth <= caption.width + 1 &&
                       caption.contentHeight <= button.height + 1 &&
                       button.width >= 44 && button.x >= 0 &&
                       button.x + button.width <= actions.width + 1
            }), 1500, "wrapped actions stay within the row")
        }
        function test_risk_data() {
            return [{tag: "100", scale: 100}, {tag: "200", scale: 200}]
        }
        function test_risk(data) {
            Theme.fixturePreferences.uiScale = data.scale
            tryCompare(Theme, "uiScalePercent", data.scale)
            risk.open()
            tryCompare(risk, "opened", true)
            const choice = findChild(risk, "riskChooseButton")
            const document = findChild(risk, "riskOpenButton")
            verify(!!choice && !!document)
            for (const button of [choice, document]) {
                tryVerify(() => !!textItem(button) && textItem(button).contentWidth > 0 && textItem(button).contentWidth <= textItem(button).width + 1)
                verify(button.width >= 44 && button.height >= 44)
                verify(button.mapToItem(risk.footer, button.width, button.height).x <= risk.footer.width + 1)
                verify(button.mapToItem(risk.footer, button.width, button.height).y <= risk.footer.height + 1)
            }
            keyClick(Qt.Key_Escape)
            tryCompare(risk, "visible", false)
            Theme.fixturePreferences.uiScale = 100
        }
        function test_row() {
            verifyActions()
            tryVerify(() => textItem(narrow).truncated)
            mouseMove(narrow, 15, 15)
            const tip = findChild(narrow, "toolbarToolTip")
            verify(!!tip)
            tryVerify(() => tip.visible, 1500)
            compare(tip.text, narrow.text)
            narrow.width = narrow.implicitWidth + 2
            tryVerify(() => !textItem(narrow).truncated && !findChild(narrow, "toolbarToolTip"))
            mouseMove(root, root.width - 4, root.height - 4)
        }
        function test_scale() {
            compare(Theme.uiScalePercent, 100)
            tryVerify(() => Theme.fontFamily.length > 0 && Theme.symbolFamily.length > 0)
            verify(!!label && !!glyph)
            const base = metrics.advanceWidth
            const icon = glyph.font.pixelSize
            const pointAdvance = pointMetrics.advanceWidth
            const pixelAdvance = pixelMetrics.advanceWidth
            verify(base > 0 && icon > 0)
            compare(pointOverride.font.pointSize, Theme.bodySmallPointSize)
            compare(pointOverride.font.variableAxes.opsz, Theme.bodySmallPointSize)
            compare(pixelOverride.font.pixelSize, Theme.fontLarge)
            Theme.fixturePreferences.uiScale = 200
            tryCompare(Theme, "uiScalePercent", 200)
            wait(50)
            verifyActions()
            console.log("font advance", base, metrics.advanceWidth, "glyph pixels", icon, glyph.font.pixelSize)
            verify(metrics.advanceWidth >= base * 1.9, "effective button label must grow with UI scale")
            verify(glyph.font.pixelSize >= icon * 1.9, "icon size must grow with UI scale")
            verify(pointMetrics.advanceWidth >= pointAdvance * 1.9, "point override effective metrics must scale")
            verify(pixelMetrics.advanceWidth >= pixelAdvance * 1.9, "pixel override effective metrics must scale")
            compare(pointOverride.font.pointSize, Theme.bodySmallPointSize)
            compare(pointOverride.font.variableAxes.opsz, Theme.bodySmallPointSize)
            compare(pixelOverride.font.pixelSize, Theme.fontLarge)
            const primary = findChild(state, "emptyStatePrimary")
            const secondary = findChild(state, "emptyStateSecondary")
            verify(!!primary && !!secondary)
            for (const button of [primary, secondary]) {
                const text = textItem(button)
                verify(text.contentWidth <= text.width + 1, "label wider than available width")
                verify(text.contentHeight <= text.height + 1, "label taller than available height")
                verify(button.width <= state.width, "button wider than viewport")
                verify(button.width >= 44 && button.height >= 44, "touch target too small")
                console.log(button.objectName, button.width, button.height, "text", text.width, text.height, text.contentWidth, text.contentHeight)
            }
            primary.forceActiveFocus()
            tryVerify(() => primary.activeFocus && visibleButton(primary))
            keyClick(Qt.Key_Space)
            compare(state.firstCalls, 1)
            keyClick(Qt.Key_Tab)
            tryVerify(() => secondary.activeFocus && visibleButton(secondary))
            keyClick(Qt.Key_Space)
            compare(state.secondCalls, 1)
            verify(state.contentY >= state.originY - 1 && state.contentY <= state.originY + Math.max(0, state.contentHeight - state.height) + 1, "scroll exceeds viewport bounds")
            primary.forceActiveFocus()
            tryVerify(() => primary.activeFocus && visibleButton(primary))
            mouseClick(primary)
            compare(state.firstCalls, 2)
            secondary.forceActiveFocus()
            tryVerify(() => secondary.activeFocus && visibleButton(secondary))
            mouseClick(secondary)
            compare(state.secondCalls, 2)
            const alreadyVisible = state.contentY
            state.reveal(secondary)
            compare(state.contentY, alreadyVisible, "visible button must not scroll again")
            // Resize while focused and scrolled, with the target still shorter
            // than the viewport. Changing scale also changes content height.
            state.height = 150
            tryVerify(() => secondary.activeFocus && visibleButton(secondary), 1000, "focused button must remain visible after viewport shrink")
            state.height = 210
            tryVerify(() => secondary.activeFocus && visibleButton(secondary), 1000, "focused button must remain visible after viewport expansion")
            Theme.fixturePreferences.uiScale = 100
            tryCompare(Theme, "uiScalePercent", 100)
            wait(50)
            verify(Math.abs(metrics.advanceWidth - base) < 1, "effective label scale must restore")
            compare(glyph.font.pixelSize, icon)
            compare(pointOverride.font.pointSize, Theme.bodySmallPointSize)
            compare(pointOverride.font.variableAxes.opsz, Theme.bodySmallPointSize)
            compare(pixelOverride.font.pixelSize, Theme.fontLarge)
            tryVerify(() => secondary.activeFocus && visibleButton(secondary))
            verify(state.contentY <= state.originY + Math.max(0, state.contentHeight - state.height) + 1)
        }
    }
}
'''
with tempfile.TemporaryDirectory(prefix="empty-state-scale-", dir=scratch) as directory:
    work = Path(directory)
    module = work / "Hics/Files"
    module.mkdir(parents=True)
    for name in ("ToolbarButton.qml", "DialogActionButton.qml", "RiskDialog.qml", "EmptyState.qml", "MaterialIcon.qml", "Motion.qml", "TokenValues.js"):
        shutil.copyfile(a.source / name, module / name)
    (module / "qmldir").write_text("module Hics.Files\nsingleton Theme 1.0 Theme.qml\nsingleton Motion 1.0 Motion.qml\nToolbarButton 1.0 ToolbarButton.qml\nDialogActionButton 1.0 DialogActionButton.qml\nRiskDialog 1.0 RiskDialog.qml\nsingleton Format 1.0 Format.qml\nEmptyState 1.0 EmptyState.qml\nMaterialIcon 1.0 MaterialIcon.qml\n")
    (module / "Format.qml").write_text("pragma Singleton\nimport QtQuick\nQtObject { function displayName(name) { return name } }\n")
    theme = (a.source / "Theme.qml").read_text()
    # Native context properties/resource paths only are supplied by the isolated
    # fixture. Product Theme/TokenValues sizing, button and state logic are real.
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
    path = work / "tst_empty_state_scale.qml"
    path.write_text(fixture)
    env = dict(os.environ, XDG_RUNTIME_DIR=directory, QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software")
    for language in ("en", "ru"):
        translation = ROOT / "i18n" / f"hics-files_{language}.qm"
        result = sp.run([runner, "-input", path, "-import", work, "-translation", translation], env=env, capture_output=True, text=True, timeout=30)
        print(language, result.stdout + result.stderr, end="\n")
        if result.returncode or "Binding loop detected" in result.stdout + result.stderr or "EmptyStateScale::test_scale()" not in result.stdout or "Both point size and pixel size set" in result.stderr:
            raise SystemExit(result.returncode or 1)
