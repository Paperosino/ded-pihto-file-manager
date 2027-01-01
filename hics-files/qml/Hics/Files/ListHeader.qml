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
    readonly property bool byType: directoryModel.groupField === 9
    function priority(primary, secondary) {
        const offset = byType ? 1 : 0;
        return secondary ? 2 + offset : primary && (byType || directoryModel.secondarySort !== 0)
               ? 1 + offset : 0;
    }
    property var providerColumns: []
    property real providerWidth: 0
    required property int propertyWidth
    required property string propertyHeading
    required property bool propertyNumeric
    required property int ownerWidth
    required property int targetWidth
    required property var directoryModel
    property real paneFrameRadius: 0
    property real contentWidth: width
    property real contentX: 0
    // Keep the keyboard resize handle reachable without changing visual height.
    /// Column widths, remembered per folder (REQ-VIEW-031). 0 means "the default".
    property var widths: [0, 0, 0, 0]
    /// Gap between columns; the rows use the same number (REQ-VIEW-031).
    property int columnGap: Theme.rowInset
    /// Width of the resize handle between Size and Modified. It is part of the Size column,
    /// not an extra slot: the rows have no handle, so a handle with its own width would
    /// push every column after Size outwards (REQ-VIEW-031).
    // REQ-A11Y-035: keep the grab target at least the touch minimum, visual divider stays 1 px.
    property int handleWidth: Math.max(Theme.touchTargetSize, Theme.scaled(8))
    /// The Name column's own width, from the same view source the rows read.
    property int nameWidth: 512
    /// Width of the separate empty icon slot, matching every row (REQ-VIEW-031).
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
    signal columnWidthsChanged(var widths)
    signal autoFitRequested(int index)
    /// The direction a click on `field` should produce: flip the current one, or start
    /// ascending for a column that is not active.
    /// Store a width for one column, clamped to a readable minimum.
    function setColumnWidth(index, value) {
        const next = widths.slice();
        if (index >= 2 && !next[0])
            next[0] = Math.round(nameWidth);
        next[index] = Math.min(16384, Math.max(Theme.scaled(index === 0 ? 120 : 64), Math.round(value)));
        // FileView owns widths; assigning here would remove its input binding and
        // leave this header on the old folder's values after navigation.
        columnWidthsChanged(next);
    }
    /// Auto-fit a column: the widest visible cell plus padding.
    function autoFit(index) {
        autoFitRequested(index);
    }
    function nextDirection(field) {
        return directoryModel.sortField === field ? !directoryModel.sortDescending : false;
    }
    objectName: "listHeader"
    clip: true
    implicitHeight: Math.max(Theme.touchTargetSize, Theme.scaled(44))
    Rectangle {
        objectName: "detailsHeaderPlate"
        anchors.fill: parent
        // REQ-A11Y-012: the header's plate is a background, not an element to step onto.
        Accessible.ignored: true
        color: Theme.surfaceContainer
        topLeftRadius: header.paneFrameRadius
        topRightRadius: header.paneFrameRadius
    }
    // The column cells live in their own layout item, and the resize handle is a sibling of
    // that item rather than a child of it. Neither placement may be undone:
    //
    // - A child of the layout may not set anchors at all. Qt reports "Detected anchors on an
    //   item that is managed by a layout" for any anchored layout child — whatever it anchors
    //   to — and the handle's position is a layout decision it must not make.
    // - The handle must not take a column slot either: it is positioned independently, so it
    //   occupies no width in the layout and the cells after Size stay on the geometry the
    //   rows use (REQ-VIEW-031).
    //
    // An earlier revision put the handle inside the Size cell, where its anchor resolved to
    // neither parent nor sibling ("Cannot anchor to an item that isn't a parent or sibling"),
    // leaving a zero-sized item at the origin and no drag or double-click auto-fit.
    ProviderColumns {
        x: Theme.rowInset - header.contentX
        width: header.contentWidth - 2 * Theme.rowInset
        height: parent.height
        heading: true
        columns: header.providerColumns
        fieldWidth: header.providerWidth
        nameWidth: header.nameWidth
        iconWidth: header.iconWidth
        gap: header.columnGap
    }
    Item {
        id: headerColumnRow
        visible: !header.providerColumns.length
        objectName: "headerColumnRow"
        x: -header.contentX
        width: header.contentWidth
        height: parent.height
        Item {
            id: row
            readonly property real gap: header.columnGap
            // Same mirroring rule as the rows: the header never flips.
            readonly property bool rtl: Qt.application.layoutDirection === Qt.RightToLeft
            anchors.fill: parent
            anchors.leftMargin: Theme.rowInset
            anchors.rightMargin: Theme.rowInset
            LayoutMirroring.enabled: false
            LayoutMirroring.childrenInherit: true
            // Match the row's five slots and four gaps, including its icon.
            Item {
                id: iconSlot
                x: parent.rtl ? parent.width - width : 0
                width: header.iconWidth
                height: parent.height
            }
            Item {
                id: nameSlot
                objectName: "headerNameSlot"
                x: parent.rtl ? iconSlot.x - parent.gap - width : iconSlot.x + iconSlot.width
                                + parent.gap
                width: header.nameWidth
                implicitHeight: header.implicitHeight
                HeaderCell {
                    onActivated: additive => {
                        if (additive)
                            header.directoryModel.addSortKey(field);
                        else
                            header.directoryModel.sortBy(field, header.nextDirection(field));
                    }
                    anchors.fill: parent
                    objectName: "headerName"
                    text: qsTr("Name")
                    field: 0
                    active: header.directoryModel.sortField === 0
                    secondary: Math.abs(header.directoryModel.secondarySort) === field + 1
                    rank: header.priority(active, secondary)
                    descending: secondary ? header.directoryModel.secondarySort < 0 :
                                            header.directoryModel.sortDescending
                }
            }
            Label {
                id: propertySlot
                objectName: "headingproperty"
                width: header.propertyWidth
                visible: width > 0
                x: parent.rtl ? nameSlot.x - parent.gap - width : nameSlot.x + nameSlot.width
                                + parent.gap
                anchors.verticalCenter: parent.verticalCenter
                font.family: Theme.fontFamily
                horizontalAlignment: header.propertyNumeric ? Text.AlignRight : (parent.rtl
                                                                                 ? Text.AlignRight :
                                                                                   Text.AlignLeft)
                textFormat: Text.PlainText
                elide: Text.ElideRight
                color: Theme.mOnSurfaceVariant
                text: header.propertyHeading
                font.pixelSize: Theme.fontSmall
            }
            Item {
                id: sizeSlot
                readonly property Item preceding: propertySlot.visible ? propertySlot : nameSlot
                objectName: "headerSizeSlot"
                x: parent.rtl ? preceding.x - parent.gap - width : preceding.x + preceding.width
                                + parent.gap
                width: header.sizeWidth
                implicitHeight: header.implicitHeight
                HeaderCell {
                    onActivated: additive => {
                        if (additive)
                            header.directoryModel.addSortKey(field);
                        else
                            header.directoryModel.sortBy(field, header.nextDirection(field));
                    }
                    anchors.fill: parent
                    objectName: "headerSize"
                    text: field === 3 ? qsTr("On disk") : qsTr("Size")
                    field: header.directoryModel.sortField === 3 ? 3 : 1
                    active: header.directoryModel.sortField === field
                    secondary: Math.abs(header.directoryModel.secondarySort) === field + 1
                    rank: header.priority(active, secondary)
                    descending: secondary ? header.directoryModel.secondarySort < 0 :
                                            header.directoryModel.sortDescending
                }
            }
            Item {
                id: modifiedSlot
                objectName: "headerModifiedSlot"
                x: parent.rtl ? sizeSlot.x - header.handleWidth - width : sizeSlot.x
                                + sizeSlot.width + header.handleWidth
                width: header.modifiedWidth
                implicitHeight: header.implicitHeight
                HeaderCell {
                    onActivated: additive => {
                        if (additive)
                            header.directoryModel.addSortKey(field);
                        else
                            header.directoryModel.sortBy(field, header.nextDirection(field));
                    }
                    anchors.fill: parent
                    objectName: "headerModified"
                    text: qsTr("Modified")
                    field: 2
                    active: header.directoryModel.sortField === 2
                    secondary: Math.abs(header.directoryModel.secondarySort) === field + 1
                    rank: header.priority(active, secondary)
                    descending: secondary ? header.directoryModel.secondarySort < 0 :
                                            header.directoryModel.sortDescending
                }
            }
            Item {
                id: typeSlot
                objectName: "headerTypeSlot"
                x: parent.rtl ? modifiedSlot.x - parent.gap - width : modifiedSlot.x
                                + modifiedSlot.width + parent.gap
                width: header.typeWidth
                implicitHeight: header.implicitHeight
                HeaderCell {
                    anchors.fill: parent
                    objectName: "headerType"
                    field: 4
                    text: qsTr("Type")
                    active: header.byType
                    secondary: false
                    rank: active ? 1 : 0
                    descending: false
                    onActivated: header.directoryModel.sortTypeDateName()
                }
            }
            Label {
                id: ownerSlot
                objectName: "headingowner"
                width: header.ownerWidth
                visible: width > 0
                x: parent.rtl ? typeSlot.x - parent.gap - width : typeSlot.x + typeSlot.width
                                + parent.gap
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontSmall
                anchors.verticalCenter: parent.verticalCenter
                text: qsTr("Owner")
                textFormat: Text.PlainText
                color: Theme.mOnSurfaceVariant
                elide: Text.ElideMiddle
            }
            Label {
                id: targetSlot
                readonly property Item previous: ownerSlot.visible ? ownerSlot : typeSlot
                objectName: "headingtarget"
                width: header.targetWidth
                visible: width > 0
                x: parent.rtl ? previous.x - parent.gap - width : previous.x + previous.width
                                + parent.gap
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontSmall
                anchors.verticalCenter: parent.verticalCenter
                text: qsTr("Link target")
                textFormat: Text.PlainText
                color: Theme.mOnSurfaceVariant
                elide: Text.ElideMiddle
            }
        }
        component ColumnGrip: Item {
            id: grip
            required property int column
            required property Item cell
            required property string title
            readonly property real boundary: row.x + cell.x + (row.rtl ? 0 : cell.width)
            readonly property real divider: boundary + (row.rtl ? -1 : 1)
                                            * (column === 1 ? width : row.gap) / 2
            x: Math.max(0, Math.min(header.contentWidth - width, divider - width / 2))
            width: header.handleWidth
            height: header.implicitHeight
            z: 1
            Rectangle {
                objectName: "columnDivider"
                // The hit area moves inward at the viewport edge. Keep the line in the gap.
                x: Math.round(Math.max(0, Math.min(grip.width - width, grip.divider - grip.x)))
                anchors.verticalCenter: parent.verticalCenter
                // REQ-A11Y-012: the divider between two columns is decoration.
                Accessible.ignored: true
                width: 1
                height: parent.height - 8
                color: handle.containsMouse ? Theme.primary : Theme.outline
            }
            Rectangle {
                anchors.fill: parent
                color: "transparent"
                border.width: handle.activeFocus ? Theme.focusStrokeWidth : 0
                border.color: Theme.focusRingColor
            }
            MouseArea {
                id: handle
                property real startX: 0
                property int startWidth: 0
                Keys.onPressed: event => {
                    if (event.key !== Qt.Key_Home || event.modifiers !== Qt.NoModifier)
                        return;
                    event.accepted = true;
                    const next = header.widths.slice();
                    next[grip.column] = 0;
                    header.columnWidthsChanged(next);
                }
                Keys.onLeftPressed: event => {
                    event.accepted = true;
                    header.setColumnWidth(grip.column, grip.cell.width + (row.rtl ? 8 : -8));
                }
                Keys.onRightPressed: event => {
                    event.accepted = true;
                    header.setColumnWidth(grip.column, grip.cell.width + (row.rtl ? -8 : 8));
                }
                Keys.onReturnPressed: header.autoFit(grip.column)
                Keys.onEnterPressed: header.autoFit(grip.column)
                Keys.onSpacePressed: header.autoFit(grip.column)
                // The handle itself may move during resize: measure both events in the
                // fixed header row, so a second move does not subtract that movement again.
                onPressed: mouse => {
                    startX = handle.mapToItem(header, mouse.x, mouse.y).x;
                    startWidth = grip.cell.width;
                }
                onPositionChanged: mouse => {
                    if (!pressed)
                        return;
                    const currentX = handle.mapToItem(header, mouse.x, mouse.y).x;
                    header.setColumnWidth(grip.column, startWidth + (row.rtl ? startX - currentX : currentX
                                                                     - startX));
                }
                onDoubleClicked: header.autoFit(grip.column)
                anchors.fill: parent
                hoverEnabled: true
                activeFocusOnTab: true
                Accessible.role: Accessible.Button
                Accessible.name: grip.title
                // A press in this narrow handle owns the resize until release; the
                // view's background rubber-band DragHandler must not take that gesture.
                preventStealing: true
                cursorShape: Qt.SplitHCursor
            }
        }
        ColumnGrip {
            objectName: "nameResizeHandle"
            column: 0
            cell: nameSlot
            title: qsTr("Name")
        }
        ColumnGrip {
            objectName: "sizeResizeHandle"
            column: 1
            cell: sizeSlot
            title: qsTr("Size")
        }
        ColumnGrip {
            objectName: "modifiedResizeHandle"
            column: 2
            cell: modifiedSlot
            title: qsTr("Modified")
        }
        ColumnGrip {
            objectName: "typeResizeHandle"
            column: 3
            cell: typeSlot
            title: qsTr("Type")
        }
    }
}
