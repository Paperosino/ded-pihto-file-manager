pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

// Destination picker for "move to…" (REQ-OPS-040/041).
//
// The folder list reuses FolderModel with its own object name so it never disturbs the
// main view. The engine journals namespace changes and explicitly reports retained
// cross-filesystem results; closing the picker never means that the move completed.
Dialog {
    id: dialog
    objectName: "moveDialog"
    readonly property string accessibleName: qsTr("Move to…")
    // Captured before open; confirmation must never read the live selection.
    property string sourcesJson: ""
    property Item returnFocusItem
    property string startDirectory: ""
    property bool pathEdited: false
    readonly property alias destination: picker
    /// Emitted with the chosen absolute directory when the user confirms.
    signal moveRequested(string directory, string sourcesJson)
    // REQ-UX-023: product-owned bounded async clipboard publication/paste for
    // the destination text.
    FilenamePastePolicy {
        id: destinationPaste
        target: destinationInput
        plainText: true
    }

    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(560, parent ? parent.width - 32 : 560)
    height: Math.min(520, parent ? parent.height - 32 : 520)
    padding: Theme.space2XL
    modal: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    onOpened: {
        pathEdited = false
        destinationInput.text = picker.location
        if (startDirectory.length) picker.openDirectory(startDirectory)
        cancelButton.forceActiveFocus()
    }
    onAboutToHide: destinationPaste.invalidateScope()
    onClosed: { destinationPaste.invalidateScope(); picker.stopWatching(); if (returnFocusItem) returnFocusItem.forceActiveFocus() }

    font.family: Theme.fontFamily
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.blobLargeRadius
        border.width: 1
        border.color: Theme.outline
    }
    header: Label {
        text: qsTr("Move to…")
        font.pixelSize: Theme.fontLarge
        color: Theme.mOnSurface
        padding: Theme.space2XL
        bottomPadding: Theme.spaceM
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceM
        RowLayout {
            Layout.fillWidth: true
            spacing: Theme.spaceS
            TextField {
                id: destinationInput
                objectName: "moveDestinationInput"
                ContextMenu.menu: TextPasteMenu { editor: destinationInput; policy: destinationPaste }
                Layout.fillWidth: true
                implicitHeight: Math.max(Theme.touchTargetSize, Theme.scaled(40))
                placeholderText: qsTr("Destination folder")
                placeholderTextColor: Theme.mOnSurfaceVariant
                Accessible.name: qsTr("Destination folder")
                selectByMouse: true
                color: Theme.mOnSurface
                selectedTextColor: Theme.mOnPrimaryContainer
                selectionColor: Theme.primaryContainer
                font.family: Theme.fontFamily
                background: Rectangle { color: Theme.surfaceContainer; radius: Theme.radiusSmall; border.color: destinationInput.activeFocus ? Theme.focusRingColor : Theme.outline; border.width: destinationInput.activeFocus ? Theme.focusStrokeWidth : 1 }
                onTextEdited: dialog.pathEdited = true
                onAccepted: if (!inputMethodComposing) { dialog.pathEdited = false; picker.openDirectory(text) }
            }
            ToolbarButton {
                objectName: "moveOpenDestination"
                text: qsTr("Go")
                symbol: "arrow_forward"
                compact: true
                enabled: !picker.busy && destinationInput.text.length > 0
                onClicked: { dialog.pathEdited = false; picker.openDirectory(destinationInput.text) }
            }
        }

        TextPasteStatus {
            objectName: "movePasteStatus"
            policy: destinationPaste
        }

        RowLayout {
            Layout.fillWidth: true
            spacing: Theme.spaceS
            ToolbarButton { objectName: "moveUpButton"; text: qsTr("Up"); symbol: "arrow_upward"; compact: true; enabled: !picker.busy && picker.location !== "/"; onClicked: { dialog.pathEdited = false; picker.goUp() } }
            Label {
                objectName: "moveDestinationPath"
                Layout.fillWidth: true
                text: picker.location
                color: Theme.mOnSurfaceVariant
                elide: Text.ElideMiddle
            }
        }
        Label {
            Layout.fillWidth: true
            visible: picker.error.length > 0
            text: picker.error
            color: Theme.error
            wrapMode: Text.Wrap
        }
        ScrollView {
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            ScrollBar.vertical.policy: ScrollBar.AsNeeded
            ListView {
                id: moveFolderList
                objectName: "moveFolderList"
                model: picker
                spacing: 2
                activeFocusOnTab: true
                enabled: visible
                keyNavigationEnabled: true
                currentIndex: count > 0 ? 0 : -1
                Keys.onReturnPressed: if (currentIndex >= 0 && picker.isDirectoryRow(currentIndex)) { dialog.pathEdited = false; picker.openRow(currentIndex) }
                Keys.onEnterPressed: if (currentIndex >= 0 && picker.isDirectoryRow(currentIndex)) { dialog.pathEdited = false; picker.openRow(currentIndex) }
                Keys.onEscapePressed: event => { event.accepted = true; dialog.close() }
                delegate: Rectangle {
                    id: folderRow
                    required property int index
                    required property string name
                    required property bool isDirectory
                    visible: folderRow.isDirectory
                    height: folderRow.isDirectory ? Math.max(Theme.touchTargetSize, Theme.scaled(40)) : 0
                    width: ListView.view.width
                    radius: Theme.radiusSmall
                    color: folderHover.hovered ? Theme.surfaceContainer : "transparent"
                    border.width: moveFolderList.activeFocus && moveFolderList.currentIndex === folderRow.index ? Theme.focusStrokeWidth : 0
                    border.color: Theme.focusRingColor
                    Accessible.role: Accessible.ListItem
                    Accessible.name: folderRow.name
                    HoverHandler { id: folderHover }
                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: Theme.spaceM
                        anchors.rightMargin: Theme.spaceM
                        spacing: Theme.spaceS
                        MaterialIcon { symbol: "folder"; color: Theme.primary; font.pixelSize: Theme.scaled(20) }
                        Label {
                            Layout.fillWidth: true
                            text: folderRow.name
                            color: Theme.mOnSurface
                            elide: Text.ElideMiddle
                            font.family: Theme.fontFamily
                        }
                    }
                    TapHandler {
                        onTapped: { dialog.pathEdited = false; picker.openRow(folderRow.index) }
                        onDoubleTapped: { dialog.pathEdited = false; picker.openRow(folderRow.index) }
                    }
                }
            }
        }
    }
    footer: Item {
        implicitHeight: Theme.scaled(80)
        RowLayout {
            anchors.fill: parent
            anchors.margins: Theme.space2XL
            anchors.topMargin: Theme.spaceM
            spacing: Theme.spaceS
            Item { Layout.fillWidth: true }
            ToolbarButton {
                id: cancelButton
                objectName: "moveCancel"
                text: qsTr("Cancel")
                onClicked: dialog.close()
            }
            ToolbarButton {
                objectName: "moveConfirm"
                text: qsTr("Move here")
                enabled: dialog.sourcesJson.length > 0 && dialog.sourcesJson !== "[]" && !picker.busy && !picker.error.length && !dialog.pathEdited && picker.canonicalLocation(picker.location).length > 0
                // location may itself be a lossless URI for a non-UTF-8 directory.
                onClicked: { const uri = picker.canonicalLocation(picker.location); if (uri.length) { const sources = dialog.sourcesJson; dialog.close(); dialog.moveRequested(uri, sources) } }
            }
        }
    }
    FolderModel {
        id: picker
        objectName: "moveDestinationModel"
        onLocationChanged: if (!dialog.pathEdited) destinationInput.text = location
    }
    enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
    exit: Transition { NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
}
