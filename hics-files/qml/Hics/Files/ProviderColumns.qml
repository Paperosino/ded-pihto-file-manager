pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import Hics.Files 1.0

// Public table schema 1.0.0. Only data crosses the provider boundary.
Item {
    id: table
    required property var columns
    required property real nameWidth
    required property real iconWidth
    required property real gap
    required property real fieldWidth
    property bool heading: false
    property var values: ({})
    readonly property bool rtl: Qt.application.layoutDirection === Qt.RightToLeft
    LayoutMirroring.enabled: false
    LayoutMirroring.childrenInherit: true
    Repeater {
        model: table.columns
        delegate: Label {
            required property int index
            required property var modelData
            readonly property real offset: table.iconWidth + table.gap + (index === 0 ? 0 :
                                                                                        table.nameWidth
                                                                                        + table.gap
                                                                                        + (index
                                                                                           - 1) * (table.fieldWidth
                                                                                                   + table.gap))
            objectName: (table.heading ? "providerHeader-" : "providerCell-") + modelData.role
            visible: table.heading || index !== 0
            x: table.rtl ? table.width - offset - width : offset
            y: (table.height - height) / 2
            width: index === 0 ? table.nameWidth : table.fieldWidth
            text: table.heading ? modelData.title : (table.values[modelData.role] || "—")
            textFormat: Text.PlainText
            horizontalAlignment: table.rtl ? Text.AlignRight : Text.AlignLeft
            elide: Text.ElideRight
            color: Theme.onSurfaceVariant
            font.family: Theme.fontFamily
            Accessible.role: table.heading ? Accessible.ColumnHeader : Accessible.Cell
            Accessible.name: table.heading ? text : modelData.title + " " + text
        }
    }
}
