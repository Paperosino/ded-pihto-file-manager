pragma ComponentBehavior: Bound
import QtQuick
import Hics.Files 1.0

// An inset capsule distinguishes selection from the independent focus outline.
// Do not take part in layout or input, including while a delegate is reused.
Rectangle {
    id: mark
    required property bool selected
    property bool horizontal: false
    objectName: "selectionMark"
    visible: selected
    Accessible.ignored: true
    color: Theme.onPrimaryContainer
    radius: Theme.radiusFull
    width: horizontal ? Theme.spaceXL : Theme.spaceXS
    height: horizontal ? Theme.spaceXS : Theme.spaceL
    anchors.left: horizontal ? undefined : parent.left
    anchors.leftMargin: Theme.spaceXS
    anchors.verticalCenter: horizontal ? undefined : parent.verticalCenter
    anchors.top: horizontal ? parent.top : undefined
    anchors.topMargin: Theme.spaceXS
    anchors.horizontalCenter: horizontal ? parent.horizontalCenter : undefined
}
