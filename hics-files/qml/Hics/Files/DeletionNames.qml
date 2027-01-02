pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import Hics.Files 1.0

Column {
    id: disclosure
    required property var names
    required property string prefix
    required property real availableHeight
    property bool expanded: false
    spacing: Theme.spaceS
    ToolbarButton {
        onClicked: disclosure.expanded = !disclosure.expanded
        objectName: disclosure.prefix + "Disclosure"
        text: disclosure.expanded ? qsTr("Hide names") : qsTr("Show names")
        symbol: disclosure.expanded ? "expand_less" : "expand_more"
        Accessible.expanded: disclosure.expanded
    }
    ReviewList {
        id: allNames
        objectName: disclosure.prefix + "Names"
        width: parent.width
        height: Math.min(Theme.scaled(180), Math.max(Theme.touchTargetSize, disclosure.availableHeight * 0.22),
                         disclosure.names.length * Math.max(Theme.fileHeight, Theme.fontBodyLarge + Theme.spaceM))
        visible: disclosure.expanded
        clip: true
        activeFocusOnTab: visible
        model: visible ? disclosure.names : []
        ScrollBar.vertical: ScrollBar {}
        delegate: Label {
            required property string modelData
            width: allNames.width - Theme.spaceL
            padding: Theme.spaceS
            text: Format.displayName(modelData)
            textFormat: Text.PlainText
            wrapMode: Text.WrapAnywhere
            color: Theme.mOnSurface
            background: Rectangle {
                radius: Theme.medium
                color: parent.ListView.isCurrentItem && allNames.activeFocus
                       ? Theme.primaryContainer : Theme.surfaceContainerHigh
                border.width: parent.ListView.isCurrentItem && allNames.activeFocus ? Theme.focusStrokeWidth : 0
                border.color: Theme.focusRingColor
            }
        }
    }
}
