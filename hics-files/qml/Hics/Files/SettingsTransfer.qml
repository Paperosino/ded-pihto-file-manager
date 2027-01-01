pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

Dialog {
    id: panel
    objectName: "settingsTransfer"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(680), parent.width - Theme.space3XL)
    height: Math.min(Theme.scaled(520), parent.height - Theme.space3XL)
    padding: Theme.spaceL
    modal: true
    closePolicy: Popup.CloseOnEscape
    readonly property int mask: (viewButton.checked ? 1 : 0) + (interaction.checked ? 2 : 0)
                               + (access.checked ? 4 : 0)
    readonly property bool available: hicsPreferences.ready && !hicsPreferences.busy
    property string preview: ""
    property string status: ""
    property bool backup: false
    function reset() {
        preview = "";
        status = "";
    }
    function run(op) {
        const previous = preview;
        reset();
        hicsPreferences.transferSettings(op, mask, previous);
    }
    onMaskChanged: reset()
    onAboutToShow: reset()
    onOpened: viewButton.forceActiveFocus()
    onClosed: parent.Window.window.activeFileView.focusContent()
    Connections {
        target: hicsPreferences
        function onTransferFinished(operation, ok, result) {
            if (!ok) {
                panel.status = result === "version" ? qsTr("Unsupported settings version")
                    : result === "missing" ? qsTr("Settings file not found")
                    : result === "empty" ? qsTr("No selected section in this file")
                    : result === "stale" ? qsTr("Settings changed. Preview again.")
                    : result === "io" ? qsTr("Could not read or write settings")
                    : qsTr("Invalid settings file");
            } else if (operation === "export") {
                //: %1 is the absolute path to the exported settings file.
                panel.status = qsTr("Exported to %1").arg(result);
            } else if (operation === "preview" || operation === "previewBackup") {
                panel.backup = operation === "previewBackup";
                if (result === "[]")
                    panel.status = qsTr("No differences");
                else
                    panel.preview = result;
            } else {
                panel.status = qsTr("Settings applied. Previous values saved for rollback.");
            }
        }
    }
    component Note: Label {
        color: Theme.mOnSurface
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontBodyMedium
        wrapMode: Text.Wrap
        textFormat: Text.PlainText
    }
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusDialog
        border.color: Theme.outline
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceS
        Note {
            Layout.fillWidth: true
            font.pixelSize: Theme.fontHeadline
            text: qsTr("Transfer settings")
        }
        ScrollView {
            Layout.fillHeight: true
            Layout.fillWidth: true
            clip: true
            contentWidth: availableWidth
            Column {
                width: parent.width
                spacing: Theme.spaceS
                Note {
                    width: parent.width
                    text: qsTr("Copy settings-export.toml between configuration folders. Export replaces this file. History, servers, secrets and extension permissions are excluded.")
                }
                Flow {
                    width: parent.width
                    spacing: Theme.spaceXS
                    enabled: panel.available
                    ToolbarButton {
                        id: viewButton
                        text: qsTr("View")
                        checkable: true
                        checked: true
                    }
                    ToolbarButton {
                        id: interaction
                        text: qsTr("Interaction")
                        checkable: true
                        checked: true
                    }
                    ToolbarButton {
                        id: access
                        text: qsTr("Accessibility")
                        checkable: true
                        checked: true
                    }
                }
                Flow {
                    width: parent.width
                    spacing: Theme.spaceXS
                    enabled: panel.available && panel.mask > 0
                    ToolbarButton {
                        objectName: "profileExport"
                        text: qsTr("Export")
                        onClicked: panel.run("export")
                    }
                    ToolbarButton {
                        objectName: "profilePreview"
                        text: qsTr("Preview import")
                        onClicked: panel.run("preview")
                    }
                    ToolbarButton {
                        objectName: "profileBackup"
                        text: qsTr("Preview rollback")
                        onClicked: panel.run("previewBackup")
                    }
                }
                Note {
                    width: parent.width
                    text: panel.status
                    visible: text.length > 0
                }
                Repeater {
                    model: panel.preview ? JSON.parse(panel.preview) : []
                    delegate: Note {
                        required property var modelData
                        width: parent.width
                        text: modelData[0] + "   " + (modelData[1] ?? qsTr("Default")) + " → "
                              + (modelData[2] ?? qsTr("Default"))
                    }
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            Item {
                Layout.fillWidth: true
            }
            ToolbarButton {
                text: qsTr("Close")
                onClicked: panel.close()
            }
            ToolbarButton {
                objectName: "profileApply"
                visible: panel.preview.length > 0
                enabled: panel.available
                text: panel.backup ? qsTr("Roll back") : qsTr("Apply")
                onClicked: panel.run(panel.backup ? "rollback" : "apply")
            }
        }
    }
}
