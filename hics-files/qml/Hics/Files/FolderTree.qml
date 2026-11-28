pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

/// Tree-mode rows (REQ-VIEW-040/041/042).
///
/// The list is a flattened snapshot of the tree: the model renders only the rows whose
/// ancestors are open, and a collapsed folder contributes a single row. Opening a folder
/// marks it loading and returns "a listing is needed"; the caller lists it and hands the
/// children back. Nothing here walks the filesystem.
ListView {
    id: treeView
    objectName: "treeViewport"
    property var directoryModel
    clip: true
    reuseItems: true
    cacheBuffer: Math.max(0, height)
    boundsBehavior: Flickable.StopAtBounds
    ScrollBar.vertical: ScrollBar {}
    /// The flattened rows, refreshed whenever the model reports a change.
    property var rows: []
    /// Requested listing for a folder; the window answers with `provideChildren`.
    signal listingNeeded(string uri)
    model: rows
    function refresh() {
        try { rows = JSON.parse(directoryModel.treeRowsJson()) } catch (error) { rows = [] }
    }
    /// Open or close a row, asking for its listing when it was never loaded.
    function toggle(index) {
        const row = rows[index]
        if (!row || !row.directory) return
        if (row.expanded) {
            directoryModel.treeCollapse(row.uri)
        } else if (directoryModel.treeExpand(row.uri)) {
            listingNeeded(row.uri)
        }
        refresh()
    }
    /// Deliver a folder's children; `names` is the JSON array from the listing.
    function provideChildren(uri, names, failed) {
        directoryModel.treeSetChildren(uri, names, failed === true)
        refresh()
    }
    delegate: Item {
        id: treeRow
        required property var modelData
        required property int index
        width: ListView.view ? ListView.view.width : 0
        height: 32
        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: Theme.medium + (treeRow.modelData.depth || 0) * Theme.large
            spacing: Theme.small
            LayoutMirroring.enabled: false
            LayoutMirroring.childrenInherit: false
            // The twisty only exists for folders; a file keeps its space so names line up.
            Item {
                Layout.preferredWidth: 20
                implicitHeight: treeRow.height
                MaterialIcon {
                    anchors.centerIn: parent
                    visible: treeRow.modelData.directory
                    // A spinner while children are in flight, so a slow folder never looks
                    // like an empty one (REQ-VIEW-040).
                    symbol: treeRow.modelData.loading ? "progress_activity"
                        : (treeRow.modelData.expanded ? "expand_more" : "chevron_right")
                    color: Theme.mOnSurfaceVariant
                    font.pixelSize: 18
                    RotationAnimator on rotation {
                        // A spinner is not a transition, so it has no motion passport: it
                        // runs while a listing is in flight and stops under reduced motion.
                        running: treeRow.modelData.loading && !Motion.reduced
                        from: 0
                        to: 360
                        duration: Theme.extraLargeDuration
                        loops: Animation.Infinite
                    }
                }
            }
            MaterialIcon {
                symbol: treeRow.modelData.directory ? "folder" : "draft"
                color: Theme.primary
                font.pixelSize: 18
            }
            Label {
                Layout.fillWidth: true
                text: treeRow.modelData.name
                textFormat: Text.PlainText
                elide: Text.ElideMiddle
                color: Theme.mOnSurface
                font.family: Theme.fontFamily
                // An empty folder says so instead of pretending it is still loading.
                font.italic: treeRow.modelData.empty
            }
            Label {
                visible: treeRow.modelData.empty
                text: qsTr("Empty")
                color: Theme.mOnSurfaceVariant
                font.pixelSize: Theme.fontSmall
            }
        }
        HoverHandler { id: rowHover }
        Rectangle {
            anchors.fill: parent
            color: Theme.primary
            opacity: rowHover.hovered ? 0.06 : 0
            z: -1
        }
        TapHandler {
            acceptedButtons: Qt.LeftButton
            onTapped: treeView.toggle(treeRow.index)
        }
    }
    Component.onCompleted: {
        refresh()
        directoryModel.treeReset()
    }
}