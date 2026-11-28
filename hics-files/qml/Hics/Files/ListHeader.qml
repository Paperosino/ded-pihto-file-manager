pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

/// Column header for the list view (REQ-VIEW-032/033).
///
/// Clicking a column sorts by it; clicking the current column flips the direction. The
/// indicator shows which column is active and which way it sorts, so a list sorted by size
/// never looks identical to one sorted by name.
Item {
    id: header
    objectName: "listHeader"
    required property var directoryModel
    implicitHeight: 28
    /// Which columns exist; widths match the delegate so the header lines up with the rows.
    readonly property int sizeWidth: 90
    readonly property int modifiedWidth: 140
    /// The controller's arrow keys and the view's rows both read this for alignment.
    readonly property bool showColumns: true
    Rectangle {
        anchors.fill: parent
        color: Theme.surfaceContainer
    }
    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: Theme.medium
        anchors.rightMargin: Theme.medium
        spacing: Theme.medium
        // Same mirroring rule as the rows: the header never flips.
        LayoutMirroring.enabled: false
        LayoutMirroring.childrenInherit: false
        // `name` is the flexible column, matching the delegate's name label.
        Item {
            Layout.fillWidth: true
            implicitHeight: header.implicitHeight
            HeaderCell {
                anchors.fill: parent
                objectName: "headerName"
                text: qsTr("Name")
                field: 0
                active: header.directoryModel.sortField === 0
                descending: header.directoryModel.sortDescending
                onActivated: header.directoryModel.sortBy(0, header.nextDirection(0))
            }
        }
        Item {
            Layout.preferredWidth: header.sizeWidth
            implicitHeight: header.implicitHeight
            HeaderCell {
                anchors.fill: parent
                objectName: "headerSize"
                text: qsTr("Size")
                field: 1
                active: header.directoryModel.sortField === 1
                descending: header.directoryModel.sortDescending
                onActivated: header.directoryModel.sortBy(1, header.nextDirection(1))
            }
        }
        Item {
            Layout.preferredWidth: header.modifiedWidth
            implicitHeight: header.implicitHeight
            HeaderCell {
                anchors.fill: parent
                objectName: "headerModified"
                text: qsTr("Modified")
                field: 2
                active: header.directoryModel.sortField === 2
                descending: header.directoryModel.sortDescending
                onActivated: header.directoryModel.sortBy(2, header.nextDirection(2))
            }
        }
        // The type column is not sortable, so it carries a plain label of the same width
        // as the delegate's.
        Item {
            Layout.preferredWidth: 60
            implicitHeight: header.implicitHeight
            Label {
                anchors.fill: parent
                verticalAlignment: Text.AlignVCenter
                horizontalAlignment: Text.AlignRight
                text: qsTr("Type")
                color: Theme.mOnSurfaceVariant
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontSmall
            }
        }
    }
    /// The direction a click on `field` should produce: flip the current one, or start
    /// ascending for a column that is not active.
    function nextDirection(field) {
        return directoryModel.sortField === field ? !directoryModel.sortDescending : false
    }
}