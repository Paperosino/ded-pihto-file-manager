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
    required property bool secondary
    property int rank: secondary ? 2 : 0
    signal activated(bool additive)
    Accessible.onPressAction: activated(false)
    Keys.onPressed: event => {
        if (![Qt.Key_Space, Qt.Key_Return, Qt.Key_Enter].includes(event.key))
            return;
        event.accepted = true;
        if (!event.isAutoRepeat)
            activated(!!(event.modifiers & Qt.ShiftModifier));
    }
    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: text
    //: %1 is the one-based priority of this column in a multi-key ordering.
    Accessible.description: rank ? qsTr("Sort priority %1").arg(rank) : ""
    implicitHeight: Math.max(Theme.headerHeight, Theme.fontNormal + Theme.spaceS)
    Rectangle {
        anchors.fill: parent
        visible: cell.activeFocus
        color: "transparent"
        radius: Theme.radiusSmall
        border.width: Theme.focusStrokeWidth
        border.color: Theme.focusRingColor
    }
    HoverHandler {
        id: hover
    }
    TapHandler {
        onTapped: cell.activated(false)
        acceptedButtons: Qt.LeftButton
        acceptedModifiers: Qt.NoModifier
    }
    TapHandler {
        onTapped: cell.activated(true)
        acceptedButtons: Qt.LeftButton
        acceptedModifiers: Qt.ShiftModifier
    }
    RowLayout {
        anchors.fill: parent
        spacing: Theme.small
        Label {
            Layout.fillWidth: true
            text: cell.text
            horizontalAlignment: cell.field === 0 && Qt.application.layoutDirection
                                 === Qt.RightToLeft ? Text.AlignRight : Text.AlignLeft
            verticalAlignment: Text.AlignVCenter
            // The active column is emphasised so the sort source is visible at a glance.
            color: cell.active ? Theme.mOnSurface : Theme.mOnSurfaceVariant
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontSmall
            elide: Text.ElideRight
            textFormat: Text.PlainText
        }
        Rectangle {
            objectName: "sortRank-" + cell.field
            visible: cell.rank > 0
            implicitWidth: Theme.scaled(18)
            implicitHeight: Theme.scaled(18)
            radius: height / 2
            color: Theme.secondaryContainer
            Label {
                anchors.centerIn: parent
                text: String(cell.rank)
                color: Theme.onSecondaryContainer
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontSmall
            }
        }
        MaterialIcon {
            // Named per column so a probe can find the active one rather than any arrow.
            objectName: "sortIndicator-" + cell.field
            visible: cell.active || cell.secondary
            // An arrow always points at the direction values move: down for descending.
            symbol: cell.descending ? "arrow_downward" : "arrow_upward"
            color: Theme.primary
            font.pixelSize: Theme.fontBodyMedium
        }
    }
    Rectangle {
        y: Math.round(parent.height - height)
        // REQ-A11Y-012: the hover underline is decoration under an interactive header.
        Accessible.ignored: true
        width: parent.width
        height: 1
        visible: hover.hovered && !cell.active
        color: Theme.outline
    }
}
