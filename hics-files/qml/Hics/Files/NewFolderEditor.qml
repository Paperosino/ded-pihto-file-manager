pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
Rectangle {
    id: editor
    required property var directoryModel
    property alias text: nameField.text
    property bool renameMode: false
    signal cancelRequested()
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
    height: contents.implicitHeight + Theme.small * 2
    color: Theme.surfaceContainerHigh
    radius: Theme.radiusMedium
    border.width: 1
    border.color: Theme.outlineVariant
    ColumnLayout {
        id: contents
        anchors.left: parent.left; anchors.right: parent.right; anchors.top: parent.top
        anchors.margins: Theme.small
        spacing: Theme.small
        RowLayout {
            Layout.fillWidth: true
            MaterialIcon { symbol: editor.renameMode ? "edit" : "create_new_folder"; color: Theme.primary }
            TextField {
                id: nameField
                objectName: "newFolderName"
                Layout.fillWidth: true
                Layout.minimumWidth: 100
                enabled: !editor.directoryModel.creatingDirectory
                selectByMouse: true
                color: Theme.mOnSurface
                selectionColor: Theme.primaryContainer
                selectedTextColor: Theme.mOnPrimaryContainer
                placeholderTextColor: Theme.mOnSurfaceVariant
                placeholderText: editor.renameMode ? qsTr("Новое имя") : qsTr("Имя новой папки")
                Accessible.name: editor.renameMode ? qsTr("Новое имя объекта") : qsTr("Имя новой папки")
                background: Rectangle { color: Theme.surfaceContainer; radius: Theme.radiusSmall; border.width: nameField.activeFocus ? 2 : 1; border.color: nameField.activeFocus ? Theme.primary : Theme.outlineVariant }
                function submit() { if (!inputMethodComposing) editor.submit() }
                Keys.onReturnPressed: event => { if (event.isAutoRepeat) { event.accepted = true; return }; if (inputMethodComposing) { event.accepted = false; return }; submit(); event.accepted = true }
                Keys.onEnterPressed: event => { if (event.isAutoRepeat) { event.accepted = true; return }; if (inputMethodComposing) { event.accepted = false; return }; submit(); event.accepted = true }
                Keys.onEscapePressed: event => { if (inputMethodComposing) { event.accepted = false; return }; if (!editor.directoryModel.creatingDirectory) editor.cancelRequested(); event.accepted = true }
            }
            ToolbarButton { objectName: "createFolderConfirm"; text: editor.renameMode ? qsTr("Переименовать") : qsTr("Создать папку"); symbol: "check"; compact: true; enabled: !editor.directoryModel.creatingDirectory && nameField.text.length > 0; onClicked: editor.submit() }
            ToolbarButton { objectName: "createFolderCancel"; text: editor.renameMode ? qsTr("Отменить переименование") : qsTr("Отменить создание папки"); symbol: "close"; compact: true; enabled: !editor.directoryModel.creatingDirectory; onClicked: editor.cancelRequested() }
        }
        Label { objectName: "byteRenameHint"; Layout.fillWidth: true; visible: editor.renameMode && editor.directoryModel.renameEscaped; text: qsTr("Байтовое имя: \\xHH — байт, \\n — перевод строки, \\\\ — обратная косая черта. Escape-последовательности сохраняют исходные байты."); textFormat: Text.PlainText; color: Theme.mOnSurfaceVariant; wrapMode: Text.Wrap }
        Label { Layout.fillWidth: true; visible: editor.directoryModel.creatingDirectory; text: editor.renameMode ? qsTr("Переименование…") : qsTr("Создание папки…"); color: Theme.mOnSurfaceVariant }
        Label { Layout.fillWidth: true; visible: editor.directoryModel.creationError.length > 0; text: editor.directoryModel.creationError; textFormat: Text.PlainText; color: Theme.error; wrapMode: Text.Wrap; Accessible.role: Accessible.AlertMessage }
    }
}
