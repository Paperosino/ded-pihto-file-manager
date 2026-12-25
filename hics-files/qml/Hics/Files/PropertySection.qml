pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

/// Tonal group used by the properties dialog. Collapsible sections carry an explicit
/// disclosure indicator and keep their content out of the layout when collapsed.
Rectangle {
    id: section
    property string title
    property bool expanded: true
    property bool collapsible: true
    default property alias content: body.data
    readonly property bool bodyVisible: !collapsible || expanded

    Accessible.role: Accessible.Grouping
    Accessible.name: title
    color: Theme.surfaceContainerLow
    border.color: Theme.outline
    border.width: 1
    implicitHeight: layout.implicitHeight
    radius: Theme.radiusLarge

    ColumnLayout {
        id: layout
        anchors.fill: parent
        spacing: 0

        ToolbarButton {
            id: disclosure
            onClicked: section.expanded = !section.expanded
            visible: section.collapsible
            Layout.fillWidth: true
            Layout.leftMargin: Theme.spaceXS
            Layout.rightMargin: Theme.spaceXS
            Layout.topMargin: Theme.spaceXS
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontLarger
            text: section.title
            textAlignment: Text.AlignLeft
            trailingSymbol: section.expanded ? "expand_less" : "expand_more"
            Accessible.name: section.title
            Accessible.description: section.expanded ? qsTr("Expanded") : qsTr("Collapsed")
            objectName: section.objectName.length ? section.objectName + "Header" :
                                                    "propertySectionHeader"
        }
        Label {
            visible: !section.collapsible
            Layout.fillWidth: true
            Layout.leftMargin: Theme.spaceL
            Layout.rightMargin: Theme.spaceL
            Layout.topMargin: Theme.spaceL
            text: section.title
            color: Theme.mOnSurface
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontLarger
            textFormat: Text.PlainText
        }
        ColumnLayout {
            id: body
            visible: section.bodyVisible
            Layout.fillWidth: true
            Layout.leftMargin: Theme.spaceL
            Layout.rightMargin: Theme.spaceL
            Layout.topMargin: Theme.spaceS
            Layout.bottomMargin: Theme.spaceL
            spacing: Theme.spaceM
        }
    }
}
