pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// Trash panel: lists the freedesktop trash, restores single entries and empties it.
//
// Safety rules from the spec:
//  * restoring to an occupied original path offers an alternative name instead of
//    renaming silently (REQ-OPS-065);
//  * "empty the trash" is a separate, visually distinct destructive action that always
//    asks for confirmation (REQ-OPS-064) and never shares a row with safe actions.
Dialog {
    id: panel
    objectName: "trashPanel"
    readonly property string accessibleName: qsTr("Trash")
    property Item returnFocusItem
    /// Signal payload: the entry name to restore.
    signal openOriginal(string original)

    readonly property var entries: {
        try { return JSON.parse(trashModel.entries) } catch (error) { return [] }
    }
    readonly property var problems: {
        try { return JSON.parse(trashModel.problems) } catch (error) { return [] }
    }
    // Opaque record key. Display names may collide across mounts and raw byte sequences.
    property string pendingKey: ""
    property string pendingOriginal: ""

    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(640, parent ? parent.width - 32 : 640)
    height: Math.min(560, parent ? parent.height - 32 : 560)
    padding: 0
    modal: true
    closePolicy: Popup.CloseOnEscape
    onOpened: { trashModel.refresh(); closeButton.forceActiveFocus() }
    onClosed: if (returnFocusItem) returnFocusItem.forceActiveFocus()

    font.family: Theme.fontFamily
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.blobLargeRadius
        border.width: 1
        border.color: Theme.outlineVariant
    }

    header: Item {
        implicitHeight: headerRow.implicitHeight + Theme.space2XL
        RowLayout {
            id: headerRow
            anchors.fill: parent
            anchors.leftMargin: Theme.space2XL
            anchors.rightMargin: Theme.spaceXL
            anchors.topMargin: Theme.space2XL
            spacing: Theme.spaceM
            MaterialIcon { symbol: "delete"; color: Theme.primary; font.pixelSize: 24 }
            Label {
                text: qsTr("Trash")
                font.pixelSize: Theme.fontLarge
                color: Theme.mOnSurface
                Layout.fillWidth: true
            }
            Label {
                objectName: "trashPanelCount"
                //: %n is the number of objects in the trash; use the plural form the language needs.
                // The size comes from the `directorysizes` cache (Trash spec §7), so it is
                // cheap to show and does not walk every trashed tree on each refresh.
                // `totalSize` is bound asynchronously; an undefined read must not throw.
                text: (trashModel.totalSize || "").length > 0 && trashModel.totalSize !== "0"
                    ? qsTr("Items: %n · %1", "", trashModel.count).arg(Format.dataSizeText(trashModel.totalSize))
                    //: The numerus argument counts entries in this operation or view. Use the plural forms of the target language.
                    : qsTr("Items: %n", "", trashModel.count)
                color: Theme.mOnSurfaceVariant
            }
        }
    }

    contentItem: ColumnLayout {
        spacing: Theme.spaceM
        anchors.leftMargin: Theme.space2XL
        anchors.rightMargin: Theme.space2XL

        Label {
            Layout.fillWidth: true
            visible: trashModel.error.length > 0
            text: trashModel.error
            color: Theme.error
            wrapMode: Text.WrapAnywhere
            maximumLineCount: 3
            elide: Text.ElideRight
        }
        Label {
            Layout.fillWidth: true
            visible: panel.problems.length > 0
            //: %n is the number of unreadable records; the list below is shown without restore.
            text: qsTr("%n records could not be read: they are listed below without restore.", "", panel.problems.length)
            color: Theme.mOnSurfaceVariant
            wrapMode: Text.Wrap
        }

        BusyIndicator {
            Layout.alignment: Qt.AlignHCenter
            running: trashModel.busy
            visible: trashModel.busy
        }

        ScrollView {
            id: listScroll
            objectName: "trashPanelScroll"
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            ScrollBar.vertical.policy: ScrollBar.AsNeeded

            ListView {
                id: entryList
                objectName: "trashPanelList"
                model: panel.entries
                spacing: Theme.spaceXS
                boundsBehavior: Flickable.StopAtBounds

                delegate: Rectangle {
                    id: row
                    required property int index
                    required property var modelData
                    width: entryList.width
                    height: 64
                    radius: Theme.radiusMedium
                    color: rowHover.hovered ? Theme.surfaceContainer : "transparent"

                    HoverHandler { id: rowHover }

                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: Theme.spaceL
                        anchors.rightMargin: Theme.spaceS
                        spacing: Theme.spaceM
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 2
                            Label {
                                text: row.modelData.name
                                // The name comes from the filesystem and may contain markup
                                // characters; it is data, not formatted text (VIS-032).
                                textFormat: Text.PlainText
                                color: Theme.mOnSurface
                                elide: Text.ElideMiddle
                                Layout.fillWidth: true
                                font.family: Theme.fontFamily
                            }
                            //: %1 is the original path, %2 the trash directory it lives in.
                            Label {
                                text: row.modelData.scope
                                    ? qsTr("%1 (in %2)").arg(Format.displayPath(row.modelData.original)).arg(row.modelData.scope)
                                    : row.modelData.original
                                color: Theme.mOnSurfaceVariant
                                elide: Text.ElideMiddle
                                Layout.fillWidth: true
                                font.pixelSize: Theme.fontSmall
                                textFormat: Text.PlainText
                            }
                            Label {
                                visible: row.modelData.conflict === true
                                text: qsTr("The original path is taken — restoring will offer a new name")
                                color: Theme.tertiary
                                wrapMode: Text.Wrap
                                Layout.fillWidth: true
                                font.pixelSize: Theme.fontSmall
                            }
                        }
                        ToolbarButton {
                            objectName: "trashRestore-" + row.index
                            text: qsTr("Restore")
                            symbol: "undo"
                            compact: row.width < 480
                            enabled: !trashModel.busy
                            onClicked: {
                                // Preserve the exact trash record across confirmation.
                                panel.pendingKey = row.modelData.key
                                panel.pendingOriginal = row.modelData.original
                                if (row.modelData.conflict === true) {
                                    conflictDialog.open()
                                } else {
                                    trashModel.restore(panel.pendingKey, "")
                                }
                            }
                        }
                        ToolbarButton {
                            objectName: "trashPurge-" + row.index
                            // Permanent removal is never a single click (REQ-OPS-062):
                            // it opens the confirmation with this object named.
                            text: qsTr("Delete forever…")
                            symbol: "delete_forever"
                            contentColor: Theme.error
                            compact: true
                            enabled: !trashModel.busy
                            onClicked: {
                                panel.pendingKey = row.modelData.key
                                panel.pendingOriginal = row.modelData.original
                                purgeDialog.open()
                            }
                        }
                    }
                }
            }
        }

        Label {
            Layout.fillWidth: true
            visible: panel.entries.length === 0 && !trashModel.busy && !trashModel.error.length && !panel.problems.length
            text: qsTr("The trash is empty.")
            color: Theme.mOnSurfaceVariant
            horizontalAlignment: Text.AlignHCenter
        }
        ToolbarButton {
            objectName: "trashReload"
            Layout.alignment: Qt.AlignHCenter
            visible: panel.entries.length === 0 && !trashModel.busy
            text: qsTr("Refresh")
            symbol: "refresh"
            contentColor: Theme.primary
            onClicked: trashModel.refresh()
        }
    }

    // Destructive action separated from the safe ones and confirmed explicitly.
    footer: Item {
        implicitHeight: 88
        RowLayout {
            anchors.fill: parent
            anchors.margins: Theme.space2XL
            anchors.topMargin: Theme.spaceM
            spacing: Theme.spaceM
            Label {
                Layout.fillWidth: true
                text: trashModel.location()
                color: Theme.mOnSurfaceVariant
                elide: Text.ElideMiddle
                font.pixelSize: Theme.fontSmall
            }
            ToolbarButton {
                objectName: "trashEmptyButton"
                text: qsTr("Empty the trash…")
                symbol: "delete_forever"
                contentColor: Theme.error
                enabled: trashModel.count > 0 && !trashModel.busy
                // Emptying the trash is destructive and needs the confirmation dialog;
                // toggling a label alone left the action with no effect at all.
                onClicked: confirmEmpty.open()
            }
            ToolbarButton {
                id: closeButton
                objectName: "trashPanelClose"
                Layout.leftMargin: Theme.spaceM
                text: qsTr("Close")
                onClicked: panel.close()
            }
        }
    }

    // Second step of emptying: the button above only arms the action.
    Dialog {
        id: confirmEmpty
        onOpened: emptyCancel.forceActiveFocus()
        objectName: "trashEmptyConfirm"
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        width: Math.min(420, parent ? parent.width - 32 : 420)
        padding: Theme.space2XL
        standardButtons: Dialog.NoButton
        background: Rectangle { color: Theme.surfaceContainerHighest; radius: Theme.blobLargeRadius }
        contentItem: ColumnLayout {
            spacing: Theme.spaceM
            Label {
                Layout.fillWidth: true
                text: qsTr("Delete every object in the trash permanently? They cannot be restored.")
                color: Theme.mOnSurface
                wrapMode: Text.Wrap
                font.family: Theme.fontFamily
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                spacing: Theme.spaceS
                ToolbarButton { id: emptyCancel; objectName: "trashEmptyCancel"; text: qsTr("Cancel"); onClicked: confirmEmpty.close() }
                ToolbarButton {
                    objectName: "trashEmptyConfirmButton"
                    destructive: true
                    contentColor: Theme.error
                    symbol: "delete_forever"
                    text: qsTr("Clear")
                    onClicked: { confirmEmpty.close(); trashModel.emptyAll() }
                }
            }
        }
        enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
        exit: Transition { NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
    }

    // Permanent removal of a single trashed object.
    Dialog {
        id: purgeDialog
        onOpened: purgeCancel.forceActiveFocus()
        objectName: "trashPurgeConfirm"
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        width: Math.min(460, parent ? parent.width - 32 : 460)
        padding: Theme.space2XL
        standardButtons: Dialog.NoButton
        background: Rectangle { color: Theme.surfaceContainerHighest; radius: Theme.blobLargeRadius }
        contentItem: ColumnLayout {
            spacing: Theme.spaceM
            Label {
                Layout.fillWidth: true
                //: %1 is a displayed file or folder name.
                text: qsTr("Delete \"%1\" permanently? It cannot be restored.").arg(Format.displayPath(panel.pendingOriginal))
                color: Theme.mOnSurface
                wrapMode: Text.WrapAnywhere
                maximumLineCount: 6
                elide: Text.ElideRight
                font.family: Theme.fontFamily
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                spacing: Theme.spaceS
                ToolbarButton { id: purgeCancel; objectName: "trashPurgeCancel"; text: qsTr("Cancel"); onClicked: purgeDialog.close() }
                ToolbarButton {
                    objectName: "trashPurgeConfirmButton"
                    destructive: true
                    text: qsTr("Delete forever")
                    onClicked: {
                        purgeDialog.close()
                        trashModel.purge(panel.pendingKey)
                    }
                }
            }
        }
        enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
        exit: Transition { NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
    }

    // Occupied original path: offer an alternative name, never rename silently.
    Dialog {
        id: conflictDialog
        objectName: "trashRestoreConflict"
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        width: Math.min(480, parent ? parent.width - 32 : 480)
        padding: Theme.space2XL
        standardButtons: Dialog.NoButton
        background: Rectangle { color: Theme.surfaceContainerHighest; radius: Theme.blobLargeRadius }
        contentItem: ColumnLayout {
            spacing: Theme.spaceM
            Label {
                Layout.fillWidth: true
                //: %1 is a displayed file or folder name.
                text: qsTr("\"%1\" already exists. Restore under a different name?").arg(Format.displayPath(panel.pendingOriginal))
                color: Theme.mOnSurface
                wrapMode: Text.WrapAnywhere
                font.family: Theme.fontFamily
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                spacing: Theme.spaceS
                ToolbarButton { text: qsTr("Cancel"); onClicked: conflictDialog.close() }
                ToolbarButton {
                    objectName: "trashRestoreAlternative"
                    text: qsTr("Under a new name")
                    onClicked: {
                        conflictDialog.close()
                        trashModel.restoreWithAlternative(panel.pendingKey)
                    }
                }
            }
        }
        enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
        exit: Transition { NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
    }

    enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
    exit: Transition { NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
}