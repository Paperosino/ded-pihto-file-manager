pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

/// One sortable column header (REQ-VIEW-032/033).
///
/// A click activates the column; the arrow shows the active column and its direction.
/// The indicator is an icon rather than a glyph so it inherits the HICS icon set, and it
/// is only drawn for the active column — showing an arrow on every column would make the
/// sorted one indistinguishable.
Item {
    id: cell
    required property string text
    required property int field
    required property bool active
    required property bool descending
    signal activated()
    implicitHeight: 28
    HoverHandler { id: hover }
    TapHandler { acceptedButtons: Qt.LeftButton; onTapped: cell.activated() }
    RowLayout {
        anchors.fill: parent
        spacing: Theme.small
        Label {
            Layout.fillWidth: true
            text: cell.text
            verticalAlignment: Text.AlignVCenter
            // The active column is emphasised so the sort source is visible at a glance.
            color: cell.active ? Theme.mOnSurface : Theme.mOnSurfaceVariant
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontSmall
            elide: Text.ElideRight
            textFormat: Text.PlainText
        }
        MaterialIcon {
            // Named per column so a probe can find the active one rather than any arrow.
            objectName: "sortIndicator-" + cell.field
            visible: cell.active
            // An arrow always points at the direction values move: down for descending.
            symbol: cell.descending ? "arrow_downward" : "arrow_upward"
            color: Theme.primary
            font.pixelSize: 14
        }
    }
    Rectangle {
        anchors.bottom: parent.bottom
        // REQ-A11Y-012: the hover underline is decoration under an interactive header.
        Accessible.ignored: true
        width: parent.width
        height: 1
        visible: hover.hovered && !cell.active
        color: Theme.outlineVariant
    }
}