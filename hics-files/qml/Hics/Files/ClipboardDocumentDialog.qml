pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

Dialog {
    id: dialog
    required property var owner
    required property var reader
    property var destination: null
    property string location: ""
    property bool saving: false
    readonly property bool ready: reader.state === "png" || reader.state === "text"
    readonly property bool sameFolder: !!destination && destination === owner && location === owner.location
    objectName: "clipboardDocumentDialog"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(540), parent.width - Theme.spaceL)
    padding: Theme.spaceL
    modal: true
    closePolicy: saving ? Popup.NoAutoClose : Popup.CloseOnEscape
    property string capturedKind: ""
    onOpened: {
        capturedKind = "";
        destination = owner;
        location = owner.location;
        destination.clearCreationError();
        field.clear();
        reader.capture();
    }
    onClosed: {
        paste.invalidateScope();
        reader.clear();
        destination = null;
        parent.Window.window.activeFileView.focusContent();
    }
    Connections {
        target: dialog.reader
        function onStateChanged() {
            if (!dialog.ready || !dialog.opened)
                return;
            const kind = dialog.reader.state;
            if (dialog.capturedKind !== kind || !field.text.length) {
                field.text = kind === "png" ? qsTr("Screenshot.png") : qsTr("Text.txt");
                dialog.capturedKind = kind;
            }
            field.forceActiveFocus();
            const dot = field.text.lastIndexOf(".");
            field.select(0, dot > 0 ? dot : field.text.length);
        }
    }
    Connections {
        target: dialog.destination
        function onCreatingDirectoryChanged() {
            if (!dialog.saving || dialog.destination.creatingDirectory)
                return;
            dialog.saving = false;
            if (!dialog.destination.creationError.length)
                dialog.close();
        }
    }
    FilenamePastePolicy {
        id: paste
        target: field
        plainText: true
    }
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusDialog
        border.color: Theme.outline
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceM
        component Note: Label {
            Layout.fillWidth: true
            color: Theme.mOnSurface
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontBodyLarge
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
        }
        Note {
            text: qsTr("Save clipboard as file")
            font.pixelSize: Theme.fontHeadline
        }
        Note {
            objectName: "documentFormat"
            text: {
                if (!dialog.sameFolder)
                    return qsTr("The destination changed. Reopen this dialog.");
                switch (dialog.reader.state) {
                case "text": return qsTr("Text · UTF-8");
                case "png": return qsTr("Image · PNG");
                case "reading": return qsTr("Reading clipboard…");
                case "changed": return qsTr("Clipboard changed. Read it again.");
                case "large": return qsTr("Clipboard data exceeds 32 MiB.");
                case "invalid": return qsTr("Copy a PNG image or UTF-8 text first.");
                case "runtime": return qsTr("This action requires the HICS Qt Wayland runtime.");
                default: return qsTr("Could not read the clipboard.");
                }
            }
        }
        TextField {
            id: field
            objectName: "clipboardDocumentName"
            Layout.fillWidth: true
            Layout.preferredHeight: Math.max(Theme.touchTargetSize, Theme.scaled(44))
            visible: dialog.ready
            readOnly: dialog.saving
            maximumLength: 255
            Accessible.name: qsTr("File name")
            color: Theme.onSurface
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontBodyLarge
            leftPadding: Theme.spaceL
            rightPadding: Theme.spaceL
            ContextMenu.menu: TextPasteMenu {
                editor: field
                policy: paste
            }
            background: Rectangle {
                radius: Theme.spaceM
                color: Theme.surfaceContainerHighest
                border.color: field.activeFocus ? Theme.focusRingColor : Theme.outline
                border.width: field.activeFocus ? Theme.focusStrokeWidth : 1
            }
            onAccepted: if (save.enabled) save.click()
        }
        TextPasteStatus {
            policy: paste
        }
        Note {
            visible: dialog.ready
            text: qsTr("The captured copy will be saved even if the clipboard changes.")
            color: Theme.onSurfaceVariant
        }
        CopyableMessage {
            Layout.fillWidth: true
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontBodyLarge
            visible: text.length > 0
            text: dialog.destination?.creationError ?? ""
            color: Theme.error
        }
        Flow {
            Layout.fillWidth: true
            spacing: Theme.spaceS
            ToolbarButton {
                text: qsTr("Cancel")
                onClicked: {
                    if (dialog.saving)
                        dialog.destination.cancelNamespaceEdit();
                    else
                        dialog.close();
                }
            }
            ToolbarButton {
                objectName: "clipboardReadAgain"
                text: qsTr("Read again")
                enabled: !field.inputMethodComposing && !paste.confirmationBlocked &&
                         !dialog.saving && dialog.reader.state !== "reading" && dialog.sameFolder
                onClicked: {
                    dialog.destination.clearCreationError();
                    paste.invalidateScope();
                    dialog.reader.capture();
                }
            }
            ToolbarButton {
                id: save
                objectName: "clipboardDocumentSave"
                text: qsTr("Save")
                checked: true
                enabled: dialog.ready && dialog.sameFolder && !dialog.saving &&
                         !dialog.destination.busy && !dialog.destination.creatingDirectory &&
                         !dialog.destination.volumeReadOnly && !paste.confirmationBlocked &&
                         !field.inputMethodComposing && field.text.length > 0 &&
                         !field.text.includes("/") && ![".", ".."].includes(field.text)
                onClicked: {
                    dialog.saving = true;
                    dialog.destination.createClipboardDocument(field.text, dialog.reader.data);
                    if (!dialog.destination.creatingDirectory)
                        dialog.saving = false;
                }
            }
        }
    }
}
