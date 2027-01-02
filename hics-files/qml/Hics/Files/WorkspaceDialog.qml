pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

Dialog {
    id: picker
    required property var model
    required property var bridge
    required property var snapshot
    property var names: []
    property var counts: []
    property string issue: ""
    property bool waiting: false
    function request(name, layout) {
        issue = "";
        waiting = true;
        model.manageWorkspaces(name, layout);
    }
    function save() {
        if (saveButton.enabled)
            request(entry.text.trim(), snapshot());
    }
    onOpened: {
        entry.clear();
        entry.forceActiveFocus();
        if (!waiting)
            request("", "");
    }
    onClosed: paste.invalidateScope()
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.space2XL * 21, (parent?.width ?? 640) - Theme.spaceXL)
    height: Math.min(Theme.space2XL * 17, (parent?.height ?? 480) - Theme.spaceXL)
    padding: Theme.spaceL
    modal: true
    focus: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusLarge
        border.color: Theme.outline
        border.width: 1
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceS
        RowLayout {
            Label {
                Layout.fillWidth: true
                color: Theme.mOnSurface
                font.pixelSize: Theme.fontLarge
                text: qsTr("Workspaces")
                wrapMode: Text.Wrap
            }
            ToolbarButton {
                onClicked: picker.close()
                objectName: "workspaceClose"
                compact: true
                symbol: "close"
                text: qsTr("Close")
            }
        }
        Label {
            Layout.fillWidth: true
            color: Theme.mOnSurfaceVariant
            text: qsTr("Save the current tabs, panes and views. Open a saved workspace in a separate window.")
            wrapMode: Text.Wrap
        }
        RowLayout {
            TextField {
                id: entry
                onAccepted: picker.save()
                objectName: "workspaceName"
                Keys.onDownPressed: event => {
                    event.accepted = !entry.inputMethodComposing && !paste.confirmationBlocked && rows.enabled && rows.count > 0;
                    if (event.accepted) {
                        rows.currentIndex = 0;
                        rows.positionViewAtBeginning();
                        rows.forceActiveFocus();
                    }
                }
                Layout.fillWidth: true
                implicitHeight: Math.max(Theme.touchTargetSize, Theme.scaled(40))
                maximumLength: 256
                placeholderText: qsTr("Workspace name")
                Accessible.name: placeholderText
                readOnly: picker.waiting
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
                    border.width: entry.activeFocus ? Theme.focusStrokeWidth : 1
                    border.color: entry.activeFocus ? Theme.focusRingColor : Theme.outline
                }
                ContextMenu.menu: TextPasteMenu {
                    editor: entry
                    policy: paste
                }
            }
            ToolbarButton {
                id: saveButton
                onClicked: picker.save()
                objectName: "workspaceSave"
                text: qsTr("Save")
                enabled: !picker.waiting && !!entry.text.trim() && !entry.inputMethodComposing &&
                         !paste.confirmationBlocked && !picker.names.includes(entry.text.trim())
            }
        }
        TextPasteStatus { policy: paste }
        Label {
            Layout.fillWidth: true
            color: Theme.error
            text: picker.issue || (picker.names.includes(entry.text.trim()) ? qsTr("Choose another name.") : "")
            visible: !!text
            wrapMode: Text.Wrap
            Accessible.role: Accessible.AlertMessage
        }
        ListView {
            id: rows
            objectName: "workspaceList"
            Keys.onPressed: event => {
                if (event.key === Qt.Key_Up && currentIndex === 0) {
                    event.accepted = true;
                    entry.forceActiveFocus();
                } else if ((event.key === Qt.Key_Return || event.key === Qt.Key_Enter) && currentItem) {
                    event.accepted = true;
                    if (!event.isAutoRepeat)
                        currentItem.click();
                }
            }
            Layout.fillWidth: true
            Layout.fillHeight: true
            enabled: !picker.waiting
            clip: true
            model: picker.names
            ScrollBar.vertical: ScrollBar {}
            delegate: ToolbarButton {
                required property string modelData
                required property int index
                onClicked: {
                    if (picker.bridge.openWorkspace(modelData))
                        picker.close();
                    else
                        picker.issue = qsTr("Could not start a new window.");
                }
                objectName: "workspaceOpen" + index
                highlighted: rows.activeFocus && rows.currentIndex === index
                width: rows.width
                wrapText: true
                //: %1 is the workspace name, %2 the number of tabs.
                text: qsTr("%1 · Tabs: %2 · New window").arg(modelData).arg(picker.counts[index] ?? 0)
                symbol: "open_in_new"
            }
        }
    }
    FilenamePastePolicy {
        id: paste
        target: entry
        plainText: true
    }
    Connections {
        function onWorkspacesReady(names) {
            picker.waiting = false;
            if (!names) {
                picker.issue = qsTr("Could not read or save workspaces. Check the name and current locations.");
                return;
            }
            const entries = JSON.parse(names);
            picker.counts = entries.map(row => row[1]);
            picker.names = entries.map(row => row[0]);
            entry.clear();
        }
        target: picker.model
    }
}
