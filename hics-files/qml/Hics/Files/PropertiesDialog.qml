pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
Dialog {
    id: dialog
    objectName: "propertiesDialog"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(560, parent ? parent.width - 32 : 560)
    padding: 24
    font.family: Theme.fontFamily
    property bool showNameBytes: false
    property Item returnFocusItem
    // REQ-A11Y-016: the name a screen reader hears when the dialog takes focus.
    readonly property string accessibleName: qsTr("Properties")
    modal: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    function showFor(uri, name) { showNameBytes = false; metadata.inspect(uri, name); open() }
    onClosed: {
        metadata.cancel()
        if (returnFocusItem) returnFocusItem.forceActiveFocus()
    }
    onOpened: closeButton.forceActiveFocus()
    PropertiesModel { id: metadata; objectName: "propertiesModel" }
    background: Rectangle { color: Theme.surfaceContainerHigh; radius: 28; border.color: Theme.outlineVariant; border.width: 1 }
    header: Label {
        text: qsTr("Properties")
        font.family: Theme.fontFamily
        font.pixelSize: 24
        color: Theme.mOnSurface
        padding: 24
        bottomPadding: 12
    }
    contentItem: ScrollView {
        id: scroll
        objectName: "propertiesScroll"
        implicitHeight: Math.min(fields.implicitHeight, Math.max(120, dialog.parent ? dialog.parent.height - 220 : 420))
        contentWidth: availableWidth
        clip: true
        ColumnLayout {
            id: fields
            width: scroll.availableWidth
            spacing: Theme.medium
            PropertyField { Layout.fillWidth: true; label: qsTr("Name"); value: metadata.displayName }
            PropertyField { Layout.fillWidth: true; label: qsTr("Location"); value: metadata.requestedUri }
            ToolbarButton { objectName: "showNameBytes"; text: dialog.showNameBytes ? qsTr("Hide name bytes") : qsTr("Show name bytes"); checkable: true; checked: dialog.showNameBytes; enabled: metadata.nameBytes.length > 0; onClicked: dialog.showNameBytes = !dialog.showNameBytes }
            PropertyField { objectName: "nameBytesField"; Layout.fillWidth: true; visible: dialog.showNameBytes; label: qsTr("Name bytes (hex)"); value: metadata.nameBytes }

            Label {
                visible: metadata.busy
                text: qsTr("Reading properties…")
                color: Theme.mOnSurfaceVariant
                Accessible.role: Accessible.StaticText
            }
            Label {
                Layout.fillWidth: true
                visible: metadata.error.length > 0
                text: metadata.error
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
                color: Theme.error
                Accessible.role: Accessible.AlertMessage
            }
            PropertyField {
                Layout.fillWidth: true
                visible: !metadata.busy && !metadata.error.length
                label: qsTr("Type")
                value: [qsTr("Unknown"), qsTr("Folder"), qsTr("File"), qsTr("Symbolic link"), qsTr("Special file")][metadata.kind]
            }
            // REQ-I18N-012/013: the human-readable size follows the locale, while the exact byte
            // count is always shown so there is no argument about the real number.
            PropertyField {
                Layout.fillWidth: true
                visible: !metadata.busy && !metadata.error.length
                objectName: "propertiesSizeField"
                label: qsTr("Size")
                value: {
                    const exact = Format.exactBytesText(metadata.size)
                    if (!exact.length) return qsTr("Unavailable")
                    const human = Format.dataSizeText(metadata.size)
                    return human.length ? qsTr("%1 (%2 bytes)").arg(human).arg(exact) : qsTr("Unavailable")
                }
            }
            PropertyField { Layout.fillWidth: true; visible: !metadata.busy && !metadata.error.length; label: qsTr("Permissions"); value: metadata.permissions || qsTr("Unavailable") }
            // REQ-META-118: the entries behind the trailing "+" of the permissions line,
            // in the same form `getfacl` prints. The row is hidden when the file has no
            // ACL that grants anything beyond its mode.
            PropertyField {
                Layout.fillWidth: true
                visible: !metadata.busy && !metadata.error.length && metadata.acl.length > 0
                label: qsTr("Access control list")
                value: metadata.acl
            }
            PropertyField { Layout.fillWidth: true; visible: !metadata.busy && !metadata.error.length; label: qsTr("Owner"); value: metadata.owner || qsTr("Unavailable") }
            // REQ-META-013: how many names the inode has; more than one means the file
            // survives under another name and an edit through either is seen by both.
            PropertyField { Layout.fillWidth: true; visible: !metadata.busy && !metadata.error.length && metadata.links.length > 0; label: qsTr("Links"); value: metadata.links }
            PropertyField {
                Layout.fillWidth: true
                visible: !metadata.busy && !metadata.error.length
                label: qsTr("Modified")
                value: {
                    if (!metadata.modified.length) return qsTr("Unavailable")
                    return Format.exactTimeText(metadata.modified, metadata.modifiedNsec) || qsTr("Unavailable")
                }
            }
            // REQ-META-028: the exact number of entries, read when the panel opens. The
            // text may still end in "+" if the directory could not be read at all, in
            // which case the link count is the only bound available.
            PropertyField {
                Layout.fillWidth: true
                visible: !metadata.busy && !metadata.error.length
                    && metadata.itemCount.length > 0 && metadata.kind === 1
                label: qsTr("Items")
                value: metadata.itemCount
            }
            // REQ-META-015: only a device node has a device number, so the row is hidden
            // for ordinary files rather than shown empty.
            PropertyField {
                Layout.fillWidth: true
                visible: !metadata.busy && !metadata.error.length && metadata.device.length > 0
                label: qsTr("Device")
                value: metadata.device
            }
            // REQ-META-016: the filesystem's preferred I/O size.
            PropertyField {
                Layout.fillWidth: true
                visible: !metadata.busy && !metadata.error.length && metadata.ioBlockSize.length > 0
                label: qsTr("Block size")
                value: Format.dataSizeText(metadata.ioBlockSize) || qsTr("Unavailable")
            }
            // REQ-META-011: an absent creation time hides the row instead of showing a
            // dash, because the filesystem cannot answer at all.
            PropertyField {
                Layout.fillWidth: true
                visible: !metadata.busy && !metadata.error.length && metadata.created.length > 0
                label: qsTr("Created")
                value: Format.exactTimeText(metadata.created, metadata.createdNsec) || qsTr("Unavailable")
            }
            // REQ-META-010: "changed" is the inode change time, which moves when
            // permissions or ownership change even though the contents do not.
            PropertyField {
                Layout.fillWidth: true
                visible: !metadata.busy && !metadata.error.length && metadata.changed.length > 0
                label: qsTr("Changed")
                value: Format.exactTimeText(metadata.changed, metadata.changedNsec) || qsTr("Unavailable")
            }
            Label {
                Layout.fillWidth: true
                visible: metadata.kind === 3
                text: qsTr("These are the link's own properties, not its target's.")
                wrapMode: Text.Wrap
                color: Theme.mOnSurfaceVariant
            }
        }
    }
    footer: Item {
        implicitHeight: 64
        ToolbarButton {
            id: closeButton
            text: qsTr("Close")
            anchors.right: parent.right
            anchors.rightMargin: 24
            anchors.verticalCenter: parent.verticalCenter
            onClicked: dialog.close()
        }
    }
    enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
    exit: Transition { NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
}
