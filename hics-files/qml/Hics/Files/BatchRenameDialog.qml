pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
Dialog {
    id: dialog
    objectName: "batchRenameDialog"
    required property var renameModel
    property int page: 0
    property bool initializing: false
    readonly property var presets: JSON.parse(hicsPreferences.renamePresetsJson)
    property var sourceOwner: null
    readonly property bool composing: pattern.inputMethodComposing || find.inputMethodComposing || replacement.inputMethodComposing
    readonly property var report: renameModel.previewJson.length ? JSON.parse(renameModel.previewJson) : ({})
    readonly property var rows: report.rows || []
    readonly property bool canSubmit: !initializing && !composing && !renameModel.busy && renameModel.canApply
    title: qsTr("Rename selected items")
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(900, parent ? parent.width - Theme.space3XL : 900)
    height: Math.min(800, parent ? parent.height - Theme.space3XL : 800)
    padding: Theme.padXL
    modal: true
    closePolicy: renameModel.busy ? Popup.NoAutoClose : Popup.CloseOnEscape | Popup.CloseOnPressOutside
    function settings() {
        return { mode: ["Pattern", "FindReplace", "Numbering", "Case"][mode.currentIndex],
            pattern: pattern.text, find: find.text, replacement: replacement.text, regex: regex.checked,
            start: start.value, step: step.value, padding: numberPadding.value, reverse: reverse.checked,
            case: ["None", "Upper", "Lower", "Title", "Sentence"][letterCase.currentIndex],
            scope: ["Name", "Ext", "Both"][scope.currentIndex], translit: translit.checked,
            conflict: ["Block", "Suffix", "Exclude"][conflicts.currentIndex], locale: Qt.locale().name }
    }
    function updatePreview() {
        if (initializing || !visible) return
        page = 0
        // No debounce window: invalidation and worker admission happen in the edit's stack.
        if (composing) { renameModel.preview("{"); return }
        renameModel.preview(JSON.stringify(settings()))
    }
    function loadPreset(index) {
        const saved = presets[index]
        if (!saved) return
        const spec = saved.spec
        initializing = true
        mode.currentIndex = Math.max(0, ["Pattern", "FindReplace", "Numbering", "Case"].indexOf(spec.mode))
        pattern.text = spec.pattern || ""
        find.text = spec.find || ""
        replacement.text = spec.replacement || ""
        regex.checked = !!spec.regex
        start.value = spec.start === undefined ? 1 : spec.start
        step.value = spec.step === undefined ? 1 : spec.step
        numberPadding.value = spec.padding || 0
        reverse.checked = !!spec.reverse
        letterCase.currentIndex = Math.max(0, ["None", "Upper", "Lower", "Title", "Sentence"].indexOf(spec.case))
        scope.currentIndex = Math.max(0, ["Name", "Ext", "Both"].indexOf(spec.scope))
        translit.checked = !!spec.translit
        conflicts.currentIndex = Math.max(0, ["Block", "Suffix", "Exclude"].indexOf(spec.conflict))
        initializing = false
        updatePreview()
    }
    function submit() { if (canSubmit) renameModel.apply() }
    function showFor(sources, owner) {
        if (renameModel.busy) return
        initializing = true
        sourceOwner = owner
        page = 0
        renameModel.begin(sources)
        open()
        initializing = false
        updatePreview()
    }
    onOpened: pattern.forceActiveFocus()
    onClosed: { if (!renameModel.busy) renameModel.reset(); sourceOwner = null }
    onComposingChanged: updatePreview()
    background: Rectangle { color: Theme.surfaceContainerHigh; radius: Theme.radiusLarge; border.color: Theme.outlineVariant }
    header: Label { text: dialog.title; font.family: Theme.fontFamily; font.pixelSize: Theme.fontExtraLarge; color: Theme.mOnSurface; padding: Theme.padXL; wrapMode: Text.Wrap }
    contentItem: ColumnLayout {
        spacing: Theme.spaceM
        ScrollView {
            id: settingsScroll
            Layout.fillWidth: true
            Layout.preferredHeight: Math.min(300, settingsColumn.implicitHeight)
            contentWidth: availableWidth
            clip: true
            ColumnLayout {
                id: settingsColumn
                width: settingsScroll.availableWidth
                spacing: Theme.spaceS
                Flow {
                    Layout.fillWidth: true
                    spacing: Theme.spaceS
                    ComboBox { id: presetPicker; objectName: "batchRenamePresets"; width: Math.min(220, settingsColumn.width); model: dialog.presets.map(preset => preset.name); Accessible.name: qsTr("Rename presets"); onActivated: index => dialog.loadPreset(index) }
                    TextField { id: presetName; objectName: "batchRenamePresetName"; width: Math.min(180, settingsColumn.width); placeholderText: qsTr("Preset name"); Accessible.name: placeholderText; selectByMouse: true }
                    ToolbarButton { text: qsTr("Save preset"); enabled: presetName.text.trim().length > 0 && !hicsPreferences.busy && !dialog.composing; onClicked: hicsPreferences.saveRenamePreset(presetName.text, JSON.stringify(dialog.settings())) }
                    ToolbarButton { text: qsTr("Delete preset"); enabled: presetPicker.currentIndex >= 0 && !hicsPreferences.busy; onClicked: hicsPreferences.removeRenamePreset(dialog.presets[presetPicker.currentIndex].name) }
                }
                Label { Layout.fillWidth: true; visible: hicsPreferences.error.length > 0; text: qsTr("Could not save or load rename presets: %1").arg(hicsPreferences.details); color: Theme.error; wrapMode: Text.Wrap; textFormat: Text.PlainText }
                GridLayout {
                    Layout.fillWidth: true
                    columns: dialog.width > 620 ? 4 : 2
                    Label { text: qsTr("Mode"); color: Theme.mOnSurfaceVariant }
                    ComboBox { id: mode; objectName: "batchRenameMode"; Layout.fillWidth: true; model: [qsTr("Pattern"), qsTr("Find and replace"), qsTr("Numbering"), qsTr("Letter case")]; enabled: !dialog.renameModel.busy || dialog.renameModel.canApply; onActivated: dialog.updatePreview() }
                    Label { text: qsTr("Apply to"); color: Theme.mOnSurfaceVariant }
                    ComboBox { id: scope; objectName: "batchRenameScope"; Layout.fillWidth: true; model: [qsTr("Name"), qsTr("Extension"), qsTr("Name and extension")]; onActivated: dialog.updatePreview() }
                }
                Label { visible: mode.currentIndex === 0; text: qsTr("Pattern"); color: Theme.mOnSurfaceVariant }
                TextField { id: pattern; objectName: "batchRenamePattern"; Layout.fillWidth: true; visible: mode.currentIndex === 0; text: "{name}-#"; selectByMouse: true; Accessible.name: qsTr("Pattern"); onTextChanged: dialog.updatePreview() }
                Label { visible: mode.currentIndex === 0; Layout.fillWidth: true; text: qsTr("Tokens: {name}, {ext}, #, ##, {n}, {nn}, {date}, {parent}. Use {{ and }} for braces."); color: Theme.mOnSurfaceVariant; wrapMode: Text.Wrap }
                GridLayout {
                    visible: mode.currentIndex === 1
                    Layout.fillWidth: true
                    columns: dialog.width > 620 ? 4 : 2
                    Label { text: qsTr("Find"); color: Theme.mOnSurfaceVariant }
                    TextField { id: find; objectName: "batchRenameFind"; Layout.fillWidth: true; selectByMouse: true; Accessible.name: qsTr("Find"); onTextChanged: dialog.updatePreview() }
                    Label { text: qsTr("Replace with"); color: Theme.mOnSurfaceVariant }
                    TextField { id: replacement; objectName: "batchRenameReplacement"; Layout.fillWidth: true; selectByMouse: true; Accessible.name: qsTr("Replace with"); onTextChanged: dialog.updatePreview() }
                    CheckBox { id: regex; text: qsTr("Regular expression"); onToggled: dialog.updatePreview() }
                }
                GridLayout {
                    Layout.fillWidth: true
                    columns: dialog.width > 620 ? 6 : 2
                    Label { text: qsTr("Start"); color: Theme.mOnSurfaceVariant }
                    SpinBox { id: start; objectName: "batchRenameStart"; from: -1000000000; to: 1000000000; value: 1; editable: false; onValueModified: dialog.updatePreview() }
                    Label { text: qsTr("Step"); color: Theme.mOnSurfaceVariant }
                    SpinBox { id: step; objectName: "batchRenameStep"; from: -1000000; to: 1000000; value: 1; editable: false; onValueModified: dialog.updatePreview() }
                    Label { text: qsTr("Padding"); color: Theme.mOnSurfaceVariant }
                    SpinBox { id: numberPadding; objectName: "batchRenamePadding"; from: 0; to: 32; value: 0; editable: false; onValueModified: dialog.updatePreview() }
                }
                Flow {
                    Layout.fillWidth: true
                    spacing: Theme.spaceS
                    CheckBox { id: reverse; text: qsTr("Reverse numbering"); onToggled: dialog.updatePreview() }
                    CheckBox { id: translit; text: qsTr("Transliterate"); onToggled: dialog.updatePreview() }
                }
                GridLayout {
                    Layout.fillWidth: true
                    columns: dialog.width > 620 ? 4 : 2
                    Label { text: qsTr("Letter case"); color: Theme.mOnSurfaceVariant }
                    ComboBox { id: letterCase; objectName: "batchRenameCase"; Layout.fillWidth: true; model: [qsTr("Unchanged"), qsTr("UPPERCASE"), qsTr("lowercase"), qsTr("Title Case"), qsTr("Sentence case")]; onActivated: dialog.updatePreview() }
                    Label { text: qsTr("Conflicts"); color: Theme.mOnSurfaceVariant }
                    ComboBox { id: conflicts; objectName: "batchRenameConflicts"; Layout.fillWidth: true; model: [qsTr("Block application"), qsTr("Add a suffix"), qsTr("Exclude conflicting items")]; onActivated: dialog.updatePreview() }
                }
            }
        }
        Label { Layout.fillWidth: true; text: qsTr("%1 items · %2 unchanged · %3 conflicts").arg(Format.number(dialog.report.total || 0)).arg(Format.number(dialog.report.unchanged || 0)).arg(Format.number(dialog.report.conflicts || 0)); color: Theme.mOnSurfaceVariant; wrapMode: Text.Wrap }
        Label { Layout.fillWidth: true; visible: dialog.renameModel.error.length > 0; text: dialog.renameModel.error; color: Theme.error; wrapMode: Text.Wrap; textFormat: Text.PlainText }
        Label { Layout.fillWidth: true; visible: !!dialog.report.outcome; text: dialog.report.outcome === "undone" ? qsTr("All renames were undone.") : qsTr("All items were renamed. You can undo the entire operation."); color: Theme.mOnSurface; wrapMode: Text.Wrap }
        ListView {
            id: preview
            objectName: "batchRenamePreview"
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumHeight: 80
            clip: true
            reuseItems: true
            model: dialog.rows.slice(dialog.page * 200, (dialog.page + 1) * 200)
            ScrollBar.vertical: ScrollBar {}
            delegate: Rectangle {
                required property var modelData
                width: preview.width
                height: row.implicitHeight + Theme.spaceM * 2
                color: modelData.verdict === "Conflict" || modelData.verdict === "Error" ? Theme.errorContainer : Theme.surfaceContainer
                radius: Theme.radiusSmall
                ColumnLayout {
                    id: row
                    anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter; margins: Theme.spaceM }
                    spacing: Theme.spaceXS
                    Label { Layout.fillWidth: true; text: modelData.old + " → " + (modelData.new === null ? "—" : modelData.new); color: modelData.verdict === "Unchanged" || modelData.verdict === "Excluded" ? Theme.mOnSurfaceVariant : Theme.mOnSurface; wrapMode: Text.Wrap; textFormat: Text.PlainText }
                    Label { Layout.fillWidth: true; visible: !!modelData.error; text: qsTr("Cannot rename this item: %1").arg(modelData.error || ""); color: Theme.error; wrapMode: Text.Wrap; textFormat: Text.PlainText }
                    Label { visible: modelData.verdict === "Excluded"; text: qsTr("Excluded"); color: Theme.mOnSurfaceVariant }
                }
            }
        }
        RowLayout {
            visible: dialog.rows.length > 200
            Layout.fillWidth: true
            ToolbarButton { text: qsTr("Previous"); enabled: dialog.page > 0; onClicked: { --dialog.page; preview.positionViewAtBeginning() } }
            Label { text: qsTr("Page %1 of %2").arg(Format.number(dialog.page + 1)).arg(Format.number(Math.ceil(dialog.rows.length / 200))); color: Theme.mOnSurfaceVariant; Layout.fillWidth: true; horizontalAlignment: Text.AlignHCenter }
            ToolbarButton { text: qsTr("Next"); enabled: (dialog.page + 1) * 200 < dialog.rows.length; onClicked: { ++dialog.page; preview.positionViewAtBeginning() } }
        }
        RowLayout {
            visible: dialog.renameModel.busy
            Layout.alignment: Qt.AlignHCenter
            BusyIndicator { running: dialog.renameModel.busy && !Motion.reduced; visible: !Motion.reduced; implicitHeight: Theme.space3XL; implicitWidth: Theme.space3XL }
            Label { text: qsTr("Processing…"); color: Theme.mOnSurfaceVariant }
        }
    }
    footer: Flow {
        spacing: Theme.spaceS
        padding: Theme.padXL
        layoutDirection: Qt.RightToLeft
        ToolbarButton { objectName: "batchRenameClose"; text: qsTr("Close"); enabled: !dialog.renameModel.busy; onClicked: dialog.close() }
        ToolbarButton { objectName: "batchRenameApply"; text: qsTr("Apply"); symbol: "check"; enabled: dialog.canSubmit; onClicked: dialog.submit() }
        ToolbarButton { objectName: "batchRenameUndo"; text: qsTr("Undo all renames"); symbol: "undo"; enabled: dialog.renameModel.canUndo && !dialog.renameModel.busy; onClicked: dialog.renameModel.undo() }
        ToolbarButton { text: qsTr("Cancel operation"); visible: dialog.renameModel.busy; onClicked: dialog.renameModel.cancel() }
    }
}
