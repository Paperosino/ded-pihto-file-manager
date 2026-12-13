pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

Dialog {
    id: dialog
    objectName: "storageDialog"
    parent: Overlay.overlay
    anchors.centerIn: parent
    modal: true
    width: Math.min(660, parent.width - Theme.space3XL)
    height: Math.min(550, parent.height - Theme.space3XL)
    padding: Theme.padXL
    property Item owner
    signal navigate(string uri)
    function showFor(view) { owner = view; open() }
    function openUri(uri) { close(); navigate(uri) }
    function connectServer() {
        if (!service.busy && !address.inputMethodComposing && address.text.trim())
            service.request("connect", address.text.trim())
    }
    onOpened: { service.request("list", ""); address.forceActiveFocus() }
    onAboutToHide: { service.cancel(); address.clear() }
    onClosed: if (owner && owner.visible) owner.forceActiveFocus()
    StorageModel {
        id: service
        objectName: "storageModel"
        onMounted: uri => dialog.openUri(uri)
    }
    background: Rectangle { color: Theme.surfaceContainerHigh; radius: Theme.radiusLarge; border.color: Theme.outlineVariant }
    contentItem: ColumnLayout {
        spacing: Theme.spaceM
        RowLayout {
            Layout.fillWidth: true
            Label { text: qsTr("Network and drives"); Layout.fillWidth: true; font.family: Theme.fontFamily; font.pixelSize: Theme.fontExtraLarge; color: Theme.onSurface; wrapMode: Text.Wrap }
            ToolbarButton { text: qsTr("Close"); symbol: "close"; compact: true; onClicked: dialog.close() }
        }
        Label { text: qsTr("Server address without a password"); color: Theme.onSurfaceVariant; Layout.fillWidth: true; wrapMode: Text.Wrap }
        RowLayout {
            Layout.fillWidth: true
            TextField {
                id: address
                objectName: "serverAddress"
                Layout.fillWidth: true
                Layout.minimumWidth: 48
                implicitHeight: Theme.rowHeights[4]
                leftPadding: Theme.padM
                rightPadding: Theme.padM
                placeholderText: "sftp:// · smb:// · davs://"
                Accessible.name: qsTr("Server address without a password")
                color: Theme.onSurface
                placeholderTextColor: Theme.onSurfaceVariant
                selectionColor: Theme.primaryContainer
                selectedTextColor: Theme.onPrimaryContainer
                font.family: Theme.fontFamily
                selectByMouse: true
                maximumLength: 4096
                background: Rectangle { radius: height / 2; color: Theme.surfaceContainerLow; border.color: address.activeFocus ? Theme.primary : Theme.outlineVariant; border.width: address.activeFocus ? Theme.focusStrokeWidth : 1 }
                onAccepted: dialog.connectServer()
            }
            ToolbarButton {
                objectName: "serverConnect"
                text: service.busy ? qsTr("Cancel") : qsTr("Connect")
                compact: dialog.width < 460
                symbol: service.busy ? "close" : "arrow_forward"
                enabled: service.busy || (address.text.trim().length > 0 && !address.inputMethodComposing)
                contentColor: Theme.onPrimary
                background: Rectangle {
                    color: Theme.primary
                    radius: parent.down ? Theme.radiusMedium : height / 2
                    border.color: parent.activeFocus ? Theme.onPrimary : "transparent"
                    border.width: Theme.focusStrokeWidth
                    Behavior on radius { enabled: Motion.effectsEnabled; NumberAnimation { duration: Motion.pressDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.pressCurve } }
                }
                onClicked: if (service.busy) service.cancel(); else dialog.connectServer()
            }
        }
        Label {
            Layout.fillWidth: true
            objectName: "storageError"
            visible: service.failure.length > 0
            text: {
                switch (service.failure) {
                case "invalid": return qsTr("Enter a server address without credentials or query parameters.")
                case "unsupported": return qsTr("The GVfs provider for this protocol is unavailable.")
                case "noBridge": return qsTr("Connected, but the GVfs file bridge is unavailable.")
                case "connection": return qsTr("Could not connect. Check the address and sign in through the system.")
                case "unavailable": return qsTr("The system drive service is unavailable.")
                case "busy": return qsTr("The drive is busy. Close files on it and try again.")
                case "denied": return qsTr("Permission to manage the drive was denied.")
                case "changed": return qsTr("The drive changed. Refresh the list before trying again.")
                case "timeout": return qsTr("The request timed out. Refresh to check the result.")
                default: return qsTr("The operation failed. Refresh and try again.")
                }
            }
            color: Theme.error
            wrapMode: Text.Wrap
            Accessible.role: Accessible.AlertMessage
        }
        RowLayout {
            Layout.fillWidth: true
            Label { Layout.fillWidth: true; text: service.busy ? qsTr("Waiting for the system…") : qsTr("Drives"); color: Theme.onSurface; font.pixelSize: Theme.fontLarge }
            ToolbarButton { objectName: "refreshDrives"; text: qsTr("Refresh"); symbol: "refresh"; compact: true; enabled: !service.busy; onClicked: service.request("list","") }
        }
        ListView {
            id: volumes
            objectName: "storageVolumes"
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            spacing: Theme.spaceXS
            model: service.devices.length ? JSON.parse(service.devices) : []
            ScrollBar.vertical: ScrollBar {}
            Label { anchors.centerIn: parent; visible: !volumes.count && !service.busy && !service.failure; text: qsTr("No removable drives found."); color: Theme.onSurfaceVariant; width: parent.width; horizontalAlignment: Text.AlignHCenter; wrapMode: Text.Wrap }
            delegate: Rectangle {
                id: volume
                required property int index
                required property var modelData
                width: ListView.view.width
                height: actions.implicitHeight + Theme.spaceM * 2
                color: Theme.surfaceContainer
                radius: Theme.radiusMedium
                RowLayout {
                    id: actions
                    anchors.fill: parent
                    anchors.margins: Theme.spaceM
                    Label { Layout.fillWidth: true; text: volume.modelData.label; textFormat: Text.PlainText; elide: Text.ElideMiddle; color: Theme.onSurface }
                    ToolbarButton {
                        objectName: "openVolume-" + volume.index
                        text: volume.modelData.uri ? qsTr("Open") : qsTr("Mount")
                        symbol: "folder"
                        compact: dialog.width < 460
                        enabled: !service.busy
                        onClicked: if (volume.modelData.uri) dialog.openUri(volume.modelData.uri); else service.request("mount",JSON.stringify(volume.modelData))
                    }
                    ToolbarButton {
                        objectName: "unmountVolume-" + volume.index
                        text: qsTr("Unmount")
                        symbol: "eject"
                        compact: dialog.width < 460
                        visible: !!volume.modelData.uri
                        enabled: !service.busy
                        onClicked: service.request("unmount",JSON.stringify(volume.modelData))
                    }
                }
            }
        }
    }
    enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
    exit: Transition { NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
}
