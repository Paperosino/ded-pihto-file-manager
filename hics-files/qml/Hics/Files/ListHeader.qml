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
    /// Column widths, remembered per folder (REQ-VIEW-031). 0 means "the default".
    property var widths: [0, 0, 0, 0]
    /// Which columns exist; the widths default to values that match the delegate.
    readonly property int sizeWidth: widths[1] > 0 ? widths[1] : 90
    readonly property int modifiedWidth: widths[2] > 0 ? widths[2] : 140
    readonly property int typeWidth: widths[3] > 0 ? widths[3] : 150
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
        // Drag handle between Size and Modified: drag resizes, double click auto-fits
        // (REQ-VIEW-031). The handle is 8 px wide so it is easy to grab without
        // overlapping the cell's click area.
        Item {
            objectName: "sizeResizeHandle"
            Layout.preferredWidth: 8
            implicitHeight: header.implicitHeight
            Rectangle {
                anchors.centerIn: parent
                width: 1
                height: parent.height - 8
                color: handle.containsMouse ? Theme.primary : Theme.outlineVariant
            }
            MouseArea {
                id: handle
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.SplitHCursor
                property real startX: 0
                property int startWidth: 0
                onPressed: mouse => { startX = mouse.x; startWidth = header.sizeWidth }
                onPositionChanged: mouse => {
                    if (!pressed) return
                    header.setColumnWidth(1, startWidth + (mouse.x - startX))
                }
                onDoubleClicked: header.autoFit(1)
            }
        }
        // The type column is not sortable, so it carries a plain label of the same width
        // as the delegate's.
        Item {
            Layout.preferredWidth: header.typeWidth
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
    /// Store a width for one column, clamped to a readable minimum.
    function setColumnWidth(index, value) {
        const next = widths.slice()
        next[index] = Math.max(48, Math.round(value))
        widths = next
        columnWidthsChanged(next)
    }
    /// Auto-fit a column: the widest visible cell plus padding.
    function autoFit(index) {
        autoFitRequested(index)
    }
    signal columnWidthsChanged(var widths)
    signal autoFitRequested(int index)
    function nextDirection(field) {
        return directoryModel.sortField === field ? !directoryModel.sortDescending : false
    }
}