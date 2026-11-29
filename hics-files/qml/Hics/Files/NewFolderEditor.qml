pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
Rectangle {
    id: editor
    required property var directoryModel
    property alias text: nameField.text
    readonly property bool inputMethodComposing: nameField.inputMethodComposing
    readonly property point fieldCenter: {
        // Observe the local layout explicitly; supporting text changes the outer
        // height, but must not move the alignment reference below the name field.
        nameField.x; nameField.y; nameField.width; nameField.height
        nameRow.x; nameRow.y; contents.x; contents.y
        return nameField.mapToItem(editor, nameField.width / 2, nameField.height / 2)
    }
    readonly property real fieldTop: fieldCenter.y - nameField.height / 2
    property bool renameMode: false
    readonly property real preferredRenameWidth: Math.min(Theme.spaceL * 24,
        Math.max(Theme.spaceL * 10, nameMeasure.advanceWidth + Theme.spaceL * 2))
        + actionRow.implicitWidth + Theme.small
    readonly property bool actionsInline: !renameMode
        || width >= Theme.spaceL * 10 + actionRow.implicitWidth + Theme.small
    TextMetrics { id: nameMeasure; font: nameField.font; text: nameField.text }
    signal cancelRequested()
    function focusExisting() { nameField.forceActiveFocus() }
    function focusName() {
        nameField.forceActiveFocus()
        const end = renameMode && !directoryModel.renameDirectory ? nameField.text.lastIndexOf(".") : -1
        if (end > 0) nameField.select(0, end)
        else nameField.selectAll()
    }
    function submit() {
        if (renameMode) directoryModel.renameEntry(nameField.text)
        else directoryModel.createDirectory(nameField.text)
    }
    height: contents.implicitHeight + (renameMode ? 0 : Theme.small * 2)
    color: renameMode ? "transparent" : Theme.surfaceContainerHigh
    radius: Theme.radiusMedium
    border.width: renameMode ? 0 : 1
    border.color: Theme.outlineVariant
    ColumnLayout {
        id: contents
        anchors.left: parent.left; anchors.right: parent.right; anchors.top: parent.top
        anchors.margins: editor.renameMode ? 0 : Theme.small
        spacing: Theme.small
        GridLayout {
            id: nameRow
            columns: editor.renameMode ? (editor.actionsInline ? 2 : 1) : 3
            columnSpacing: Theme.small
            rowSpacing: Theme.spaceXS
            Layout.fillWidth: true
            MaterialIcon { visible: !editor.renameMode; symbol: editor.renameMode ? "edit" : "create_new_folder"; color: Theme.primary }
            TextField {
                id: nameField
                objectName: "newFolderName"
                Layout.fillWidth: true
                Layout.minimumWidth: editor.renameMode ? 0 : 100
                enabled: !editor.directoryModel.creatingDirectory
                selectByMouse: true
                color: Theme.mOnSurface
                selectionColor: Theme.primaryContainer
                selectedTextColor: Theme.mOnPrimaryContainer
                placeholderTextColor: Theme.mOnSurfaceVariant
                placeholderText: editor.renameMode ? qsTr("New name") : qsTr("New folder name")
                Accessible.name: editor.renameMode ? qsTr("Object name") : qsTr("New folder name")
                background: Rectangle {
                    color: Theme.surfaceContainer
                    radius: Theme.radiusSmall
                    border.width: nameField.activeFocus ? 2 : 1
                    border.color: editor.directoryModel.creationError.length ? Theme.error : nameField.activeFocus ? Theme.primary : Theme.mOutline
                    Label {
                        visible: editor.renameMode
                        x: Theme.small
                        y: -implicitHeight / 2
                        text: qsTr("Object name")
                        color: editor.directoryModel.creationError.length ? Theme.error : nameField.activeFocus ? Theme.primary : Theme.mOnSurfaceVariant
                        font.pixelSize: Theme.fontSmall
                        leftPadding: Theme.small
                        rightPadding: Theme.small
                        background: Rectangle { color: Theme.surfaceContainer }
                    }
                }
                function submit() { if (!inputMethodComposing) editor.submit() }
                Keys.onReturnPressed: event => { if (event.isAutoRepeat) { event.accepted = true; return }; if (inputMethodComposing) { event.accepted = false; return }; submit(); event.accepted = true }
                Keys.onEnterPressed: event => { if (event.isAutoRepeat) { event.accepted = true; return }; if (inputMethodComposing) { event.accepted = false; return }; submit(); event.accepted = true }
                Keys.onEscapePressed: event => { if (inputMethodComposing) { event.accepted = false; return }; if (!editor.directoryModel.creatingDirectory) editor.cancelRequested(); event.accepted = true }
            }
            RowLayout {
                id: actionRow
                Layout.alignment: editor.actionsInline ? Qt.AlignVCenter : Qt.AlignRight
                spacing: Theme.spaceXS
                ToolbarButton { objectName: "createFolderConfirm"; text: editor.renameMode ? qsTr("Rename") : qsTr("Create folder"); symbol: "check"; compact: true; enabled: !editor.directoryModel.creatingDirectory && nameField.text.length > 0; onClicked: editor.submit() }
                ToolbarButton { objectName: "createFolderCancel"; text: editor.renameMode ? qsTr("Discard rename") : qsTr("Discard folder creation"); symbol: "close"; compact: true; enabled: !editor.directoryModel.creatingDirectory; onClicked: editor.cancelRequested() }
            }
        }
        Label { padding: editor.renameMode ? Theme.small : 0; background: Rectangle { visible: editor.renameMode; color: Theme.surfaceContainerHigh; radius: Theme.radiusSmall } objectName: "byteRenameHint"; Layout.fillWidth: true; visible: editor.renameMode && editor.directoryModel.renameEscaped; text: qsTr("Byte name: \\xHH — one byte, \\n — newline, \\\\ — backslash. Escape sequences keep the original bytes."); textFormat: Text.PlainText; color: Theme.mOnSurfaceVariant; wrapMode: Text.Wrap }
        Label { padding: editor.renameMode ? Theme.small : 0; background: Rectangle { visible: editor.renameMode; color: Theme.surfaceContainerHigh; radius: Theme.radiusSmall } wrapMode: Text.Wrap; Layout.fillWidth: true; visible: editor.directoryModel.creatingDirectory; text: editor.renameMode ? qsTr("Renaming…") : qsTr("Creating folder…"); color: Theme.mOnSurfaceVariant }
        Label { padding: editor.renameMode ? Theme.small : 0; background: Rectangle { visible: editor.renameMode; color: Theme.surfaceContainerHigh; radius: Theme.radiusSmall } Layout.fillWidth: true; visible: editor.directoryModel.creationError.length > 0; text: editor.directoryModel.creationError; textFormat: Text.PlainText; color: Theme.error; wrapMode: Text.Wrap; Accessible.role: Accessible.AlertMessage }
    }
}
