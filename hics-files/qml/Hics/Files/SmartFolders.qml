pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

Dialog {
    id: editor
    required property SearchModel backend
    property var definitions: []
    property var original: null
    property bool removing: false
    property string issue: ""
    signal published()

    function load() {
        issue = "";
        original = null;
        removing = false;
        definitions = [];
        backend.manageDefinitions("list");
    }
    function select(row) {
        titleField.policy.invalidateScope();
        queryField.policy.invalidateScope();
        original = row;
        titleField.text = row.name;
        queryField.text = row.query;
        scopeField.text = row.scope.slice("subtree:".length);
        pin.checked = row.show_in_places;
        issue = "";
        titleField.forceActiveFocus();
        titleField.selectAll();
    }
    function submit(action) {
        issue = "";
        backend.manageDefinitions(JSON.stringify({
            action, original: editor.original, name: titleField.text.trim(),
            query: queryField.text, path: scopeField.text, visible: pin.checked
        }));
    }
    function clearEdit() {
        for (const field of [titleField, queryField]) {
            field.policy.invalidateScope();
            field.clear();
        }
        scopeField.text = "";
        original = null;
        removing = false;
        issue = "";
    }

    onOpened: load()
    onAboutToHide: scopePicker.dismiss()
    onClosed: clearEdit()
    objectName: "smartFolders"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.space2XL * 22, (parent?.width ?? 640) - Theme.spaceXL)
    padding: Theme.spaceL
    modal: true
    focus: true
    title: qsTr("Smart folders")
    closePolicy: backend.saving ? Popup.NoAutoClose : Popup.CloseOnEscape
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusLarge
        border.color: Theme.outline
        border.width: 1
    }
    header: Caption {
        text: editor.title
        font.bold: true
        padding: Theme.spaceL
    }
    contentItem: ScrollView {
        id: scroll
        clip: true
        contentWidth: availableWidth
        implicitHeight: Math.min(form.implicitHeight, Math.max(Theme.touchTargetSize * 2,
                                 (editor.parent?.height ?? 600) - editor.header.implicitHeight
                                 - 2 * editor.padding - Theme.space3XL))
        ColumnLayout {
            FormFocus { viewport: scroll.contentItem }
            id: form
            width: scroll.availableWidth
            spacing: Theme.spaceS
            CopyableMessage {
                Layout.fillWidth: true
                font.family: Theme.fontFamily
                visible: editor.issue.length > 0
                text: editor.issue
                color: Theme.error
                Accessible.role: Accessible.AlertMessage
            }
            Caption {
                visible: !editor.original && !editor.definitions.length && !editor.issue && !editor.backend.saving
                objectName: "firstSmartFolderHint"
                text: qsTr("No saved searches. Close this window, enter a query and choose “Save search to Places”.")
            }
            ListView {
                id: rows
                objectName: "smartFolderList"
                Layout.fillWidth: true
                Layout.preferredHeight: Math.min(contentHeight, Theme.touchTargetSize * 5)
                visible: !editor.original && count > 0
                enabled: !editor.backend.saving
                clip: true
                model: editor.definitions
                ScrollBar.vertical: ScrollBar {}
                delegate: ToolbarButton {
                    required property var modelData
                    required property int index
                    onClicked: editor.select(modelData)
                    objectName: "smartFolderRow" + index
                    width: rows.width
                    text: modelData.name
                    toolTipText: modelData.query + " · " + modelData.scope.slice(8)
                    symbol: modelData.show_in_places ? "bookmark" : "visibility_off"
                }
            }
            ColumnLayout {
                Layout.fillWidth: true
                visible: !!editor.original && !editor.removing
                enabled: !editor.backend.saving
                Caption { text: titleField.placeholderText }
                Entry {
                    id: titleField
                    onAccepted: if (!inputMethodComposing && !policy.confirmationBlocked) {
                        queryField.forceActiveFocus(Qt.TabFocusReason);
                        queryField.selectAll();
                    }
                    objectName: "smartFolderName"
                    placeholderText: qsTr("Name")
                    maximumLength: 256
                }
                TextPasteStatus { policy: titleField.policy }
                Caption { text: queryField.placeholderText }
                Entry {
                    id: queryField
                    onAccepted: if (save.enabled) save.forceActiveFocus(Qt.TabFocusReason)
                    objectName: "smartFolderQuery"
                    placeholderText: qsTr("Search query")
                }
                TextPasteStatus { policy: queryField.policy }
                Caption { text: qsTr("Search folder") }
                ToolbarButton {
                    id: scopeField
                    onClicked: scopePicker.choose(text, scopeField)
                    objectName: "smartFolderScope"
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    symbol: "folder_open"
                    textAlignment: Text.AlignLeft
                    Accessible.name: qsTr("Search folder")
                    Accessible.description: text
                }
                ToolbarButton {
                    id: pin
                    objectName: "smartFolderPin"
                    checkable: true
                    symbol: checked ? "bookmark" : "visibility_off"
                    text: qsTr("Show in Places")
                }
                Flow {
                    Layout.fillWidth: true
                    spacing: Theme.spaceXS
                    ToolbarButton {
                        id: save
                        onClicked: editor.submit("edit")
                        objectName: "smartFolderEdit"
                        text: qsTr("Save")
                        enabled: !!titleField.text.trim() && !!queryField.text.trim() &&
                                 scopeField.text.startsWith("/") && scopeField.text.length > 1 &&
                                 [titleField, queryField].every(f =>
                                     !f.inputMethodComposing && !f.policy.confirmationBlocked)
                    }
                    ToolbarButton {
                        onClicked: editor.submit("duplicate")
                        objectName: "smartFolderDuplicate"
                        text: qsTr("Save a copy")
                        enabled: save.enabled
                    }
                    ToolbarButton {
                        onClicked: editor.removing = true
                        objectName: "smartFolderRemove"
                        destructive: true
                        text: qsTr("Delete")
                    }
                }
            }
            Caption {
                visible: editor.removing
                //: %1 is the saved search name. Only its definition will be removed.
                text: qsTr("Delete “%1” from saved searches? Files will stay in place.").arg(editor.original?.name ?? "")
            }
            Flow {
                Layout.fillWidth: true
                spacing: Theme.spaceXS
                ToolbarButton {
                    onClicked: editor.submit("remove")
                    visible: editor.removing && !editor.backend.saving
                    objectName: "smartFolderConfirm"
                    destructive: true
                    text: qsTr("Delete")
                }
                ToolbarButton {
                    onClicked: {
                        if (editor.removing)
                            editor.removing = false;
                        else
                            editor.clearEdit();
                    }
                    visible: !!editor.original && !editor.backend.saving
                    text: qsTr("Back")
                }
                ToolbarButton {
                    onClicked: {
                        editor.clearEdit();
                        editor.load();
                    }
                    visible: !!editor.issue && !editor.backend.saving
                    text: qsTr("Reload")
                }
                ToolbarButton {
                    onClicked: editor.backend.saving ? editor.backend.cancelSave() : editor.close()
                    objectName: "smartFolderClose"
                    text: editor.backend.saving ? qsTr("Cancel") : qsTr("Close")
                }
            }
        }
    }
    component Entry: TextField {
        id: field
        readonly property FilenamePastePolicy policy: FilenamePastePolicy {
            target: field
            plainText: true
        }
        Accessible.name: placeholderText
        Layout.fillWidth: true
        implicitHeight: Math.max(Theme.touchTargetSize, Theme.scaled(40))
        maximumLength: 4096
        color: Theme.mOnSurface
        placeholderTextColor: Theme.mOnSurfaceVariant
        font.family: Theme.fontFamily
        font.pointSize: Theme.bodySmallPointSize
        padding: Theme.spaceS
        selectByMouse: true
        selectionColor: Theme.primaryContainer
        selectedTextColor: Theme.mOnPrimaryContainer
        background: Rectangle {
            color: Theme.surfaceContainer
            radius: Theme.radiusSmall
            border.width: field.activeFocus ? Theme.focusStrokeWidth : 1
            border.color: field.activeFocus ? Theme.focusRingColor : Theme.outline
        }
        ContextMenu.menu: TextPasteMenu {
            editor: field
            policy: field.policy
        }
    }

    component Caption: Label {
        color: Theme.mOnSurface
        font.family: Theme.fontFamily
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
        Layout.fillWidth: true
    }

    Connections {
        function onDefinitionsReady(result) {
            if (result === "published")
                editor.published();
            if (!editor.visible)
                return;
            if (!result) {
                editor.issue = qsTr("Check the fields or reload if saved searches changed.");
            } else if (result === "published") {
                editor.clearEdit();
                editor.load();
            } else {
                editor.definitions = JSON.parse(result);
            }
        }
        target: editor.backend
    }
    DestinationPicker {
        id: scopePicker
        prefix: "scopeFolder"
        absoluteOnly: true
        onChosen: (uri, location) => {
            if (editor.opened && !editor.backend.saving)
                scopeField.text = location;
        }
    }
}
