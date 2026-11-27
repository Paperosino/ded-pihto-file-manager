pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

// Destination picker for "move to…" (REQ-OPS-040/041).
//
// The folder list reuses FolderModel with its own object name so it never disturbs the
// main view. The move itself is a single backend call per object: same-filesystem moves
// are one rename, cross-filesystem moves copy, verify and then remove the source.
Dialog {
    id: dialog
    objectName: "moveDialog"
    property Item returnFocusItem
    property string startDirectory: ""
    readonly property alias destination: picker
    /// Emitted with the chosen absolute directory when the user confirms.
    signal moveRequested(string directory)

    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(560, parent ? parent.width - 32 : 560)
    height: Math.min(520, parent ? parent.height - 32 : 520)
    padding: 0
    modal: true
    closePolicy: Popup.CloseOnEscape
    onOpened: {
        if (startDirectory.length) picker.openDirectory(startDirectory)
        cancelButton.forceActiveFocus()
    }
    onClosed: picker.stopWatching()

    font.family: Theme.fontFamily
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.blobLargeRadius
        border.width: 1
        border.color: Theme.outlineVariant
    }
    header: Label {
        text: qsTr("Переместить в…")
        font.pixelSize: Theme.fontLarge
        color: Theme.mOnSurface
        padding: Theme.space2XL
        bottomPadding: Theme.spaceM
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceM
        anchors.leftMargin: Theme.space2XL
        anchors.rightMargin: Theme.space2XL

        RowLayout {
            Layout.fillWidth: true
            spacing: Theme.spaceS
            ToolbarButton { objectName: "moveUpButton"; text: qsTr("Вверх"); symbol: "arrow_upward"; compact: true; enabled: picker.canBack || picker.location !== "/"; onClicked: picker.goUp() }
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
                objectName: "moveFolderList"
                model: picker
                spacing: 2
                delegate: Rectangle {
                    id: folderRow
                    required property int index
                    required property string name
                    required property bool isDirectory
                    visible: folderRow.isDirectory
                    height: folderRow.isDirectory ? 40 : 0
                    width: ListView.view.width
                    radius: Theme.radiusSmall
                    color: folderHover.hovered ? Theme.surfaceContainer : "transparent"
                    HoverHandler { id: folderHover }
                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: Theme.spaceM
                        anchors.rightMargin: Theme.spaceM
                        spacing: Theme.spaceS
                        MaterialIcon { symbol: "folder"; color: Theme.primary; font.pixelSize: 20 }
                        Label {
                            Layout.fillWidth: true
                            text: folderRow.name
                            color: Theme.mOnSurface
                            elide: Text.ElideMiddle
                            font.family: Theme.fontFamily
                        }
                    }
                    TapHandler {
                        onTapped: picker.openRow(folderRow.index)
                        onDoubleTapped: picker.openRow(folderRow.index)
                    }
                }
            }
        }
    }
    footer: Item {
        implicitHeight: 80
        RowLayout {
            anchors.fill: parent
            anchors.margins: Theme.space2XL
            anchors.topMargin: Theme.spaceM
            spacing: Theme.spaceS
            Item { Layout.fillWidth: true }
            ToolbarButton {
                id: cancelButton
                objectName: "moveCancel"
                text: qsTr("Отмена")
                onClicked: dialog.close()
            }
            ToolbarButton {
                objectName: "moveConfirm"
                text: qsTr("Переместить сюда")
                enabled: !picker.busy
                // `location` is a decoded path; the move API takes URIs.
                onClicked: { dialog.close(); dialog.moveRequested("file://" + picker.location.replace(/^\/+/, "/")) }
            }
        }
    }
    FolderModel {
        id: picker
        objectName: "moveDestinationModel"
    }
    enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
    exit: Transition { NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
}