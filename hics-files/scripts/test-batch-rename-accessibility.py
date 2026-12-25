#!/usr/bin/env python3
"""Qt Quick Test of actual batch-rename form labels, option names and focus/activation."""
import argparse
import os
from pathlib import Path
import re
import shutil
import subprocess as sp
import tempfile

ROOT = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser()
parser.add_argument("--source", type=Path, default=ROOT / "qml/Hics/Files")
parser.add_argument("--accessible-probe", type=Path, help="optional compiled qa/interaction/batch-rename-accessibility.cpp executable")
a = parser.parse_args()
source = (a.source / "BatchRenameDialog.qml").read_text()
runner = Path(os.environ.get("QT_BIN_DIR", "/usr/lib/qt6/bin")) / "qmltestrunner"
scratch = Path(os.environ.get("TMPDIR", "/var/tmp/dpfm/tmp")).resolve(strict=True)
if not runner.is_file() or not scratch.is_dir() or any(p in scratch.parents or p == scratch for p in (Path("/tmp"), Path("/dev/shm"))):
    parser.error("Qt qmltestrunner and private disk-backed TMPDIR required")
mount = sp.check_output(["findmnt", "-n", "-o", "FSTYPE", "-T", scratch], text=True).split()
if not mount or any(kind in ("tmpfs", "ramfs") for kind in mount):
    parser.error("disk-backed TMPDIR required")

def block_end(text, open_index):
    depth = 0
    i = open_index
    while i < len(text):
        c = text[i]
        if c == "/" and text.startswith("//", i):
            i = text.find("\n", i)
            if i < 0:
                return -1
            continue
        if c == "/" and text.startswith("/*", i):
            i = text.find("*/", i + 2)
            if i < 0:
                return -1
            i += 2
            continue
        if c == '"':
            i += 1
            while i < len(text) and text[i] != '"':
                i += 2 if text[i] == "\\" else 1
            i += 1
            continue
        if c == "{":
            depth += 1
        elif c == "}":
            depth -= 1
            if depth == 0:
                return i + 1
        i += 1
    return -1


def named_blocks(pattern, needle):
    for match in re.finditer(pattern, source, re.M):
        end = block_end(source, source.index("{", match.start()))
        block = source[match.start():end]
        if needle in block:
            yield block, match.start(), end


components = []
for name in ("FieldSurface", "Choice", "StepIndicator", "Counter"):
    match = re.search(rf"^    component {name}: [^\n]+\{{", source, re.M)
    assert match, name
    end = block_end(source, source.index("{", match.start()))
    components.append(source[match.start():end])
# Exercise the TextField background without its unrelated clipboard controller.
field_background = next(named_blocks(r"(?m)^        background: FieldSurface \{", "field"))[0]
fields = []
for name in ("mode", "scope", "start", "step", "numberPadding", "letterCase", "conflicts"):
    match = next(named_blocks(r"(?m)^\s*(?:Choice|Counter) \{", f"id: {name}"))
    block, choice_start, choice_end = match
    label_start = source.rfind("Label {", 0, choice_start)
    if not (label_start >= 0):
        raise ValueError(f"Missing visible label for {name}")
    label_end = block_end(source, source.index("{", label_start))
    fields.append(source[label_start:label_end] + "\n" + block)
# Preserve original translation context for embedded qsTr calls.
adapt = lambda text: text.replace('qsTr(', 'qsTranslate("BatchRenameDialog", ')
fixture = r'''pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtTest
import Hics.Files 1.0
Pane {
    id: dialog
    padding: 0
    width: 850; height: 620
    font.family: Theme.fontFamily
    font.pixelSize: Theme.fontLarger
    property string transformLocale: Qt.locale().name
    property int updates: 0
    property QtObject renameModel: QtObject { property bool busy: false; property bool canApply: true }
    function updatePreview() { ++updates }
    fontDummy
    COMPONENTS
    Component { id: fieldFixture; TextField { id: field; z: 10; x: 120; y: 460; width: 200; height: 56; hoverEnabled: true; FIELD_BACKGROUND } }
    ColumnLayout {
        id: settingsColumn
        anchors.fill: parent
        GridLayout {
            columns: dialog.width > 720 ? 4 : dialog.width > 450 ? 2 : 1
            Layout.fillWidth: true
            FIELDS_FIRST
        }
        GridLayout {
            columns: dialog.width > 850 ? 6 : dialog.width > 450 ? 2 : 1
            Layout.fillWidth: true
            FIELDS_COUNTERS
        }
        GridLayout {
            columns: dialog.width > 720 ? 4 : dialog.width > 450 ? 2 : 1
            Layout.fillWidth: true
            FIELDS_LAST
        }
        Item { Layout.fillHeight: true }
    }
    TestCase {
        name: "BatchRenameAccessibility"
        when: windowShown
        function test_accessibility() {
            const controls = [mode, scope, start, step, numberPadding, letterCase, conflicts]
            const labels = ["Mode", "Apply to", "Start", "Step", "Padding", "Letter case", "Conflicts"]
            // All stored concepts correspond to the existing visible form labels.
            for (let i = 0; i < controls.length; ++i) {
                const expected = qsTranslate("BatchRenameDialog", labels[i])
                console.log(controls[i].objectName, "name", controls[i].Accessible.name, "role", controls[i].Accessible.role)
                compare(controls[i].Accessible.name, expected, "accessible name must identify visible field label")
                verify(!!controls[i].Accessible.labelledBy, "control must be associated with visible label")
                compare(controls[i].Accessible.labelledBy.text, expected)
                const role = i >= 2 && i <= 4 ? Accessible.SpinBox : Accessible.ComboBox
                compare(controls[i].Accessible.role, role)
                if (role === Accessible.ComboBox)
                    compare(controls[i].Accessible.description, controls[i].currentText)
            }
            mode.forceActiveFocus()
            for (let i = 1; i < controls.length; ++i) {
                // Qt's native SpinBox may focus its display text within the
                // same control before moving to the next control. Require
                // bounded exit, no skip, and preserve the control's semantics.
                for (let attempt = 0; attempt < 2 && !controls[i].activeFocus; ++attempt) {
                    keyClick(Qt.Key_Tab)
                    verify(controls[i-1].activeFocus || controls[i].activeFocus, "Tab must not skip the next visible control")
                }
                tryVerify(() => controls[i].activeFocus, 1000, "Tab must reach in visual order: " + controls[i].objectName)
            }
            for (let i = controls.length - 2; i >= 0; --i) {
                for (let attempt = 0; attempt < 2 && !controls[i].activeFocus; ++attempt) {
                    keyClick(Qt.Key_Tab, Qt.ShiftModifier)
                    verify(controls[i+1].activeFocus || controls[i].activeFocus, "Backtab must not skip the preceding visual control")
                }
                tryVerify(() => controls[i].activeFocus, 1000, "Backtab must reach in visual order: " + controls[i].objectName)
            }
            const otherLocale = dialog.transformLocale === "tr_TR" ? "en_US" : "tr_TR"
            dialog.transformLocale = otherLocale
            compare(letterCase.Accessible.name, qsTranslate("BatchRenameDialog", "Letter case (%1)").arg(otherLocale))
            compare(letterCase.Accessible.labelledBy.text, letterCase.Accessible.name)
            mode.forceActiveFocus()
            keyClick(Qt.Key_Space)
            tryVerify(() => mode.popup.opened)
            for (let i = 0; i < mode.count; ++i) {
                tryVerify(() => mode.popup.contentItem.itemAtIndex(i) !== null)
                const item = mode.popup.contentItem.itemAtIndex(i)
                compare(item.Accessible.name, mode.textAt(i), "dropdown option needs its visible name")
                compare(item.Accessible.role, Accessible.ListItem)
                console.log("option role", item.Accessible.role, "name", item.Accessible.name)
            }
            keyClick(Qt.Key_Down)
            keyClick(Qt.Key_Return)
            tryVerify(() => !mode.popup.visible)
            compare(mode.currentIndex, 1)
            compare(mode.Accessible.description, mode.currentText)
            verify(dialog.updates > 0)
            mouseClick(mode)
            tryVerify(() => mode.popup.opened)
            tryVerify(() => mode.popup.contentItem.itemAtIndex(2) !== null)
            mouseClick(mode.popup.contentItem.itemAtIndex(2))
            tryVerify(() => !mode.popup.visible)
            compare(mode.currentIndex, 2)
            compare(mode.Accessible.description, mode.currentText)
            const old = start.value
            start.forceActiveFocus(); keyClick(Qt.Key_Up)
            compare(start.value, old + 1)
            compare(start.Accessible.name, qsTranslate("BatchRenameDialog", "Start"))
        }
        function test_surface_states() {
            const field = fieldFixture.createObject(dialog)
            verify(field !== null)
            const controls = [mode, start, field]
            function assertSurface(control) {
                compare(control.background.color, control.hovered ? Theme.surfaceContainerHighest : Theme.surfaceContainerLow)
                compare(control.background.border.width, control.activeFocus ? Theme.focusStrokeWidth : 1)
                compare(control.background.border.color, control.activeFocus ? Theme.focusRingColor : Theme.outline)
            }
            try { for (const control of controls) {
                console.log("surface states", control.objectName, control.hoverEnabled)
                // Enable hover delivery in this offscreen fixture, independent of style defaults.
                control.hoverEnabled = true
                dialog.forceActiveFocus()
                mouseMove(dialog, dialog.width - 4, dialog.height - 4)
                tryCompare(control, "hovered", false)
                assertSurface(control)
                control.forceActiveFocus(Qt.TabFocusReason)
                tryCompare(control, "activeFocus", true)
                assertSurface(control)
                mouseMove(control, control.width / 2, control.height / 2)
                tryCompare(control, "hovered", true)
                assertSurface(control)
                control.enabled = false
                wait(0)
                assertSurface(control)
                control.enabled = true
                dialog.forceActiveFocus()
                mouseMove(dialog, dialog.width - 4, dialog.height - 4)
                tryCompare(control, "hovered", false)
                assertSurface(control)
            } } finally { field.destroy() }
        }
        function test_touch_targets() {
            Theme.fixturePreferences.compactRows = true
            tryCompare(Theme, "compactRows", true)
            compare(Theme.rowHeights[2], 40)
            for (const scale of [100, 200]) {
                Theme.fixturePreferences.uiScale = scale
                tryCompare(Theme, "uiScalePercent", scale)
                for (const width of [850, 340]) {
                    dialog.width = width
                    dialog.height = width === 340 ? 950 : 620
                    wait(30)
                    for (const field of [start, step, numberPadding]) {
                        const down = field.down.indicator
                        const up = field.up.indicator
                        console.log("touch geometry", scale, width, field.objectName, down.width, down.height, up.width, up.height)
                        for (const indicator of [down, up]) {
                            verify(indicator.width >= 44 && indicator.height >= 44, "each step target needs 44×44")
                            verify(indicator.width >= Theme.iconStandard, "icon fits the target")
                            verify(indicator.y >= -1 && indicator.y + indicator.height <= field.height + 1, "target inside counter")
                        }
                        verify(down.x + down.width <= field.contentItem.x + 1, "decrement target must not overlap value")
                        verify(up.x >= field.contentItem.x + field.contentItem.width - 1, "increment target must not overlap value")
                        verify(field.contentItem.width > 0 && field.contentItem.contentWidth <= field.contentItem.width + 1, "numeric value must fit")
                        const old = field.value
                        // Touch near opposite horizontal/vertical edges, not
                        // just the center, of each real indicator hit region.
                        touchEvent(field).press(0, up, up.width - 2, 2).commit()
                        touchEvent(field).release(0, up, up.width - 2, 2).commit()
                        tryCompare(field, "value", old + 1)
                        touchEvent(field).press(0, down, 2, down.height - 2).commit()
                        touchEvent(field).release(0, down, 2, down.height - 2).commit()
                        tryCompare(field, "value", old)
                        mouseClick(up)
                        tryCompare(field, "value", old + 1)
                        field.forceActiveFocus(); keyClick(Qt.Key_Down)
                        compare(field.value, old)
                    }
                    const old = start.value
                    start.value = -1000000000
                    wait(30)
                    verify(start.contentItem.contentWidth <= start.contentItem.width + 1, "largest signed value must fit")
                    start.value = old
                }
            }
        }
    }
}
'''.replace("    fontDummy\n", "").replace("COMPONENTS", adapt("\n".join(components))).replace("FIELD_BACKGROUND", field_background).replace("FIELDS_FIRST", adapt("\n".join(fields[:2]))).replace("FIELDS_COUNTERS", adapt("\n".join(fields[2:5]))).replace("FIELDS_LAST", adapt("\n".join(fields[5:])))

with tempfile.TemporaryDirectory(prefix="batch-rename-a11y-", dir=scratch) as directory:
    work = Path(directory)
    module = work / "Hics/Files"
    module.mkdir(parents=True)
    for name in ("MaterialIcon.qml", "Motion.qml", "TokenValues.js"):
        shutil.copyfile(a.source / name, module / name)
    (module / "qmldir").write_text("module Hics.Files\nsingleton Theme 1.0 Theme.qml\nsingleton Motion 1.0 Motion.qml\nMaterialIcon 1.0 MaterialIcon.qml\n")
    theme = (a.source / "Theme.qml").read_text()
    theme = theme.replace("id: themeRoot", '''id: themeRoot
    property QtObject fixturePreferences: QtObject {
        property int uiScale: 100
        property bool compactRows: false
        property bool reduceMotion: true
        property bool highContrast: false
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
    path = work / "tst_batch_rename_a11y.qml"
    path.write_text(fixture)
    form = work / "BatchRenameForm.qml"
    form.write_text(re.sub(r"^    TestCase \{\n.*?^    \}", "    function openOptions() { mode.popup.open() }", fixture, flags=re.M | re.S).replace("import QtTest\n", ""))
    env = dict(os.environ, QT_FORCE_STDERR_LOGGING="1", XDG_RUNTIME_DIR=directory, QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software")
    for language in ("en", "ru"):
        translation = ROOT / "i18n" / f"hics-files_{language}.qm"
        if a.accessible_probe:
            result = sp.run([a.accessible_probe.resolve(strict=True), form, work, translation], env=env, capture_output=True, text=True, timeout=30)
            print(language, result.stdout + result.stderr, end="\n")
            if result.returncode or "PASS Qt accessible component tree (not AT-SPI)" not in result.stderr:
                raise SystemExit(result.returncode or 1)
        result = sp.run([runner, "-input", path, "-import", work, "-translation", translation], env=env, capture_output=True, text=True, timeout=30)
        print(language, result.stdout + result.stderr, end="\n")
        if result.returncode or "BatchRenameAccessibility::test_accessibility()" not in result.stdout:
            raise SystemExit(result.returncode or 1)
