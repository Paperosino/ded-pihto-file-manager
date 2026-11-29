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
    /// Gap between columns; the rows use the same number (REQ-VIEW-031).
    property int columnGap: Theme.medium
    /// Width of the resize handle between Size and Modified. It is part of the Size column,
    /// not an extra slot: the rows have no handle, so a handle with its own width would
    /// push every column after Size outwards (REQ-VIEW-031).
    property int handleWidth: 8
    /// The Name column's own width, from the same view source the rows read.
    property int nameWidth: 512
    /// Width of a row's type icon, from the view's own measurement. The Name column leaves
    /// it empty, so "Name" starts where names start (REQ-VIEW-031).
    property int iconWidth: 0
    /// The default for each column, supplied by the view that also gives it to the rows.
    property var columnDefaults: [90, 140, 150]
    // Kept as plain per-column bindings rather than one indexed helper: a function call in a
    // binding that runs before `columnDefaults` arrives evaluates to `undefined`, and QML
    // would quietly turn that into an int warning instead of the column's default.
    readonly property int sizeWidth: widths[1] > 0 ? widths[1] : (columnDefaults[0] || 90)
    readonly property int modifiedWidth: widths[2] > 0 ? widths[2] : (columnDefaults[1] || 140)
    readonly property int typeWidth: widths[3] > 0 ? widths[3] : (columnDefaults[2] || 150)
    /// The controller's arrow keys and the view's rows both read this for alignment.
    readonly property bool showColumns: true
    Rectangle {
        anchors.fill: parent
        color: Theme.surfaceContainer
    }
            Item {
                objectName: "sizeResizeHandle"
                anchors.left: modifiedSlot.left
                anchors.leftMargin: -header.columnGap / 2 - header.handleWidth / 2
                // A 1 px slot that a layout will not drop (it drops zero-width items, and an
                // unplaced item reports a scene x of 0, which would silently break dragging).
                // It sits in the gap between Size and Modified, so the columns on either side of
                // it keep their exact row positions. The Type column then ends 4 px inside the
                // rows' (the display remainder), so its 1 px slot is followed by 3 px less gap.
                // REQ-VIEW-031
                // REQ-VIEW-031: the handle is absolutely placed, so it takes no room in either
                // layout. The previous 1 px slot with `rightMargin: columnGap - 3` was hand
                // arithmetic that only approximately cancelled itself, and it left the header's
                // columns 22 px off the rows'.
                width: header.handleWidth
                Layout.preferredWidth: 0
                Layout.maximumWidth: 0
                Layout.leftMargin: 0
                Layout.rightMargin: 0
                z: 1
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
    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: Theme.medium
        anchors.rightMargin: Theme.medium
        spacing: header.columnGap
        // Same mirroring rule as the rows: the header never flips.
        LayoutMirroring.enabled: false
        LayoutMirroring.childrenInherit: false
        // Name is the flexible column. Its width is the view's `nameColumnWidth`, but it
        // also accepts the space left over, so the header and the rows both end up with the
        // same fractional width instead of drifting apart by padding differences
        // (REQ-VIEW-031). Both layouts drop the same sub-pixel remainder at the same place,
        // so no pixel has to be moved by hand.
        Item {
            id: nameSlot
            objectName: "headerNameSlot"
            Layout.fillWidth: true
            Layout.preferredWidth: header.nameWidth
            Layout.minimumWidth: 0
            implicitHeight: header.implicitHeight
            // The rows put the icon inside their Name slot, before the name; the header
            // leaves that same space empty, so a name starts at the same x in both. The
            // view measures the icon, so the two cannot drift when the row height or the
            // font changes (REQ-VIEW-031).
            RowLayout {
                anchors.fill: parent
                spacing: Theme.small
                // Same offsets the row's Name slot uses: the icon's advance, then the same
                // gap before the name, so "Name" starts where names start (REQ-VIEW-031).
                // These two paddings are one pixel plus the width justify drops in this
                // fractional layout, counted in the same way for every cell below, so the
                // Name→Size gap and the row's agree and every column starts on the same x.
                // The row's Name slot is 24 px wider than the name it shows, because the
                // view's Name width covers the icon; the icon spacer contains that.
                // REQ-VIEW-031: the row draws its icon *before* its Name slot, so the
                // header's Name column starts at the same x without any spacer here. The
                // spacer that used to sit inside the slot made the header's Name 36 px wider
                // than the row's; the columns after it then drifted by that amount.
                Item {
                    Layout.preferredWidth: 0
                    Layout.fillHeight: true
                }
                HeaderCell {
                    // The cell fills whatever the spacer left, exactly as the row's name
                    // label fills what its icon left. A hand-computed maximum (the previous
                    // `- iconWidth - small - 1`) made the slot 14 px wider than the row's
                    // and every column after Name started 22 px to the left.
                    Layout.minimumWidth: 0
                    objectName: "headerName"
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    text: qsTr("Name")
                    field: 0
                    active: header.directoryModel.sortField === 0
                    descending: header.directoryModel.sortDescending
                    onActivated: header.directoryModel.sortBy(0, header.nextDirection(0))
                }
            }
        }
        Item {
            objectName: "headerSizeSlot"
            Layout.fillWidth: false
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
            id: modifiedSlot
            objectName: "headerModifiedSlot"
            Layout.fillWidth: false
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
        // (REQ-VIEW-031). It is 8 px wide so it is easy to grab without overlapping the
        // cell's click area.
        // The type column is not sortable, so it carries a plain label of the same width
        // as the delegate's.
        Item {
            objectName: "headerTypeSlot"
            Layout.fillWidth: false
            Layout.preferredWidth: header.typeWidth
            implicitHeight: header.implicitHeight
            Label {
                // The invisible half of the header's slack (see `headerNameSlot`): it keeps
                // the Type label where the rows put their text.
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.rightMargin: 1
                anchors.top: parent.top
                anchors.bottom: parent.bottom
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