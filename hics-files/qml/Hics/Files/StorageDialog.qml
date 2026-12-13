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
    readonly property bool nativeScheme: /^(sftp|davs):\/\//.test(address.text.trim())
    readonly property bool useNative: nativeScheme && !systemMode.checked
    readonly property var listing: service.remote.length ? JSON.parse(service.remote) : null
    readonly property var document: service.preview.length ? JSON.parse(service.preview) : null
    component LoginField: TextField {
        Layout.fillWidth: true
        Layout.minimumWidth: Theme.spaceXL
        implicitHeight: Theme.rowHeights[4]
        leftPadding: Theme.padM
        rightPadding: Theme.padM
        color: Theme.onSurface
        placeholderTextColor: Theme.onSurfaceVariant
        Accessible.name: placeholderText
        font.family: Theme.fontFamily
        inputMethodHints: Qt.ImhNoPredictiveText | Qt.ImhSensitiveData
        background: Rectangle {
            radius: height / 2
            color: Theme.surfaceContainerLow
            border.width: parent.activeFocus ? Theme.focusStrokeWidth : 1
            border.color: parent.activeFocus ? Theme.primary : Theme.outlineVariant
        }
    }
    signal navigate(string uri)
    function showFor(view) { owner = view; open() }
    function showAddress(view, uri) {
        showFor(view)
        address.text = uri
    }
    function openUri(uri) { close(); navigate(uri) }
    function connectServer() {
        if (service.busy || address.inputMethodComposing || !address.text.trim()) return
        if (useNative) {
            service.login(address.text.trim(), loginName.text, password.text)
            password.clear()
        } else service.request("connect", address.text.trim())
    }
    onOpened: { service.request("list", ""); address.forceActiveFocus() }
    onAboutToHide: { service.leave(); password.clear(); loginName.clear(); address.clear(); systemMode.checked = false }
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
        Label { visible: !dialog.listing; text: qsTr("Server address without a password"); color: Theme.onSurfaceVariant; Layout.fillWidth: true; wrapMode: Text.Wrap }
        RowLayout {
            Layout.fillWidth: true
            visible: !dialog.listing
            TextField {
                id: address
                enabled: !service.busy
                onTextChanged: password.clear()
                objectName: "serverAddress"
                inputMethodHints: Qt.ImhNoPredictiveText | Qt.ImhSensitiveData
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
        RowLayout {
            visible: dialog.nativeScheme && !dialog.listing
            Layout.fillWidth: true
            LoginField {
                id: loginName
                objectName: "remoteUser"
                visible: dialog.useNative
                enabled: !service.busy
                placeholderText: qsTr("Username")
                onAccepted: password.forceActiveFocus()
            }
            LoginField {
                id: password
                objectName: "remoteSecret"
                visible: dialog.useNative
                enabled: !service.busy
                placeholderText: qsTr("Password")
                echoMode: TextInput.Password
                onAccepted: dialog.connectServer()
            }
            ToolbarButton {
                id: systemMode
                text: qsTr("Use GVfs")
                checkable: true
                enabled: !service.busy
                onToggled: password.clear()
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
                case "busy": return service.holders.length
                    ? qsTr("The drive is busy. Close files or wait, then retry. Process IDs: %1").arg(service.holders)
                    : qsTr("The drive is busy. Close files on it and try again.")
                case "offline": return qsTr("Server unreachable. Check the server name and network.")
                case "refused": return qsTr("The server refused the connection. Check the service and port.")
                case "missingFolder": return qsTr("The remote folder was not found.")
                case "signIn": return qsTr("Check your username and password.")
                case "hostKey": return qsTr("SSH host key unknown or changed. Verify the server in known_hosts.")
                case "limit": return qsTr("The server response is too large.")
                case "binary": return qsTr("Only UTF-8 text can be previewed.")
                case "cancelled": return qsTr("Connection cancelled.")
                case "denied": return qsTr("Permission to manage the drive was denied.")
                case "unconfirmed": return qsTr("The drive state could not be verified. Refresh before retrying.")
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
            visible: !dialog.listing
            Label { Layout.fillWidth: true; text: service.busy ? qsTr("Waiting for the system…") : qsTr("Drives and mounted shares"); color: Theme.onSurface; font.pixelSize: Theme.fontLarge }
            ToolbarButton { objectName: "refreshDrives"; text: qsTr("Refresh"); symbol: "refresh"; compact: true; enabled: !service.busy; onClicked: service.request("list","") }
        }
        RowLayout {
            Layout.fillWidth: true
            visible: !!dialog.listing
            ToolbarButton {
                objectName: "remoteBack"
                symbol: "arrow_back"
                text: qsTr("Back")
                compact: true
                enabled: !service.busy && (!!dialog.document || !!dialog.listing?.back)
                onClicked: service.visit(-1)
            }
            Label {
                Layout.fillWidth: true
                text: dialog.document ? dialog.document.title : qsTr("Remote folder · Read only")
                textFormat: Text.PlainText
                color: Theme.onSurface
                elide: Text.ElideMiddle
            }
            ToolbarButton {
                objectName: "remoteLeave"
                text: service.busy ? qsTr("Cancel") : qsTr("Disconnect")
                onClicked: { service.leave(); address.forceActiveFocus() }
            }
        }
        ListView {
            id: remoteList
            visible: !!dialog.listing && !dialog.document
            Layout.fillHeight: true
            Layout.fillWidth: true
            clip: true
            spacing: Theme.spaceXS
            model: dialog.listing?.items || []
            ScrollBar.vertical: ScrollBar {}
            Keys.onReturnPressed: if (currentIndex >= 0 && !service.busy) service.visit(currentIndex)
            Keys.onPressed: event => { if (event.key === Qt.Key_Backspace && dialog.listing?.back && !service.busy) { event.accepted = true; service.visit(-1) } }
            Label {
                visible: !remoteList.count
                anchors.centerIn: parent
                color: Theme.onSurfaceVariant
                text: qsTr("This folder is empty.")
            }
            delegate: ItemDelegate {
                id: remoteRow
                required property var modelData
                required property int index
                width: ListView.view.width
                objectName: "remoteItem-" + index
                enabled: !service.busy
                Accessible.name: modelData.label
                onClicked: { remoteList.currentIndex = index; service.visit(index) }
                contentItem: RowLayout {
                    MaterialIcon { symbol: remoteRow.modelData.folder ? "folder" : "draft"; color: Theme.primary }
                    Label {
                        Layout.fillWidth: true
                        text: remoteRow.modelData.label
                        textFormat: Text.PlainText
                        font.family: Theme.fontFamily
                        elide: Text.ElideMiddle
                        color: Theme.onSurface
                    }
                    MaterialIcon { symbol: "chevron_right"; color: Theme.onSurfaceVariant }
                }
                background: Rectangle {
                    color: remoteRow.down ? Theme.primaryContainer : remoteRow.hovered ? Theme.surfaceContainerHighest : Theme.surfaceContainer
                    radius: remoteRow.down ? Theme.radiusSmall : Theme.radiusMedium
                    border.width: Theme.focusStrokeWidth
                    border.color: remoteRow.visualFocus || (remoteList.activeFocus && remoteRow.ListView.isCurrentItem) ? Theme.primary : "transparent"
                    Behavior on color { enabled: Motion.effectsEnabled; ColorAnimation { duration: Motion.hoverDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.hoverCurve } }
                }
            }
        }
        ScrollView {
            Layout.fillWidth: true
            Layout.fillHeight: true
            visible: !!dialog.document
            clip: true
            TextArea {
                objectName: "remoteText"
                readOnly: true
                selectByMouse: true
                textFormat: TextEdit.PlainText
                wrapMode: TextEdit.Wrap
                color: Theme.onSurface
                text: dialog.document?.preview || ""
                font.family: Theme.fontFamily
                background: Rectangle { color: Theme.surfaceContainer; radius: Theme.radiusMedium }
            }
        }
        ListView {
            id: volumes
            visible: !dialog.listing
            objectName: "storageVolumes"
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            spacing: Theme.spaceXS
            model: service.devices.length ? JSON.parse(service.devices) : []
            ScrollBar.vertical: ScrollBar {}
            Label { anchors.centerIn: parent; visible: !volumes.count && !service.busy && !service.failure; text: qsTr("No drives or mounted shares found."); color: Theme.onSurfaceVariant; width: parent.width; horizontalAlignment: Text.AlignHCenter; wrapMode: Text.Wrap }
            delegate: Rectangle {
                id: volume
                required property int index
                required property var modelData
                width: ListView.view.width
                function perform(action) { service.request(action, JSON.stringify(modelData)) }
                function showActions(x = Theme.spaceM, y = height) {
                    if (!service.busy && !modelData.network) volumeMenu.popup(volume, x, y)
                }
                Keys.onPressed: event => {
                    if (event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && (event.modifiers & Qt.ShiftModifier))) {
                        event.accepted = true
                        showActions()
                    }
                }
                TapHandler { acceptedButtons: Qt.RightButton; onTapped: point => volume.showActions(point.position.x, point.position.y) }
                HicsMenu {
                    id: volumeMenu
                    width: Math.min(dialog.width, Math.max(implicitWidth, Theme.space2XL * 10))
                    HicsMenuItem {
                        text: volume.modelData.uri ? qsTr("Open") : qsTr("Mount")
                        symbol: "folder"
                        onTriggered: volume.perform(volume.modelData.uri ? "open" : "mount")
                    }
                    HicsMenuItem {
                        objectName: "volumeMenuRelease-" + volume.index
                        readonly property bool menuReady: volumeMenu.opened
                        readonly property bool selectedForAction: volumeMenu.currentIndex === 1 && enabled
                        text: volume.modelData.uri ? qsTr("Unmount") : qsTr("Eject")
                        symbol: "eject"
                        enabled: !volume.modelData.network && (!!volume.modelData.uri || !!volume.modelData.drive)
                        onTriggered: volume.perform(volume.modelData.uri ? "unmount" : "eject")
                    }
                }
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
                        onClicked: volume.perform(volume.modelData.uri ? "open" : "mount")
                    }
                    ToolbarButton {
                        objectName: "unmountVolume-" + volume.index
                        text: volume.modelData.uri ? qsTr("Unmount") : qsTr("Eject")
                        symbol: "eject"
                        compact: dialog.width < 460
                        visible: !volume.modelData.network && (!!volume.modelData.uri || !!volume.modelData.drive)
                        enabled: !service.busy
                        onClicked: volume.perform(volume.modelData.uri ? "unmount" : "eject")
                    }
                }
            }
        }
    }
    enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
    exit: Transition { NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
}
