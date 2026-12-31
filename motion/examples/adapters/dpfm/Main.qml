import QtQuick
import Hics.Motion 1.0

Window {
    id: view
    width: 360
    height: 100
    visible: true
    title: "DPFM selection"
    readonly property bool applied: directory.selectedCount > 0
    function toggle(): void { directory.selectedCount = applied ? 0 : 1 }

    QtObject {
        id: directory
        property int selectedCount: 0
    }
    Presentation {
        id: channel
        objectName: "channel"
        selectedCount: directory.selectedCount
    }
    MotionHost {
        id: host
        anchors.fill: parent
        Component.onCompleted: track(channel)
        HoverHandler { id: hover }
        MotionPriority {
            id: highlight
            recipient: host
            authorized: true
            policy: MotionPolicy.Full
            modelValue: view.applied ? 1 : 0
            commandActive: channel.active || view.applied
            commandValue: channel.value
            decorationValue: hover.hovered ? 0.12 : 0
        }
        Rectangle {
            anchors.fill: parent
            color: "#63519c"
            opacity: highlight.value
        }
        Text {
            anchors.centerIn: parent
            text: view.applied ? qsTr("Clear selection") : qsTr("Select file")
            color: channel.value > 0.6 ? "white" : "black"
        }
        TapHandler { onTapped: view.toggle() }
    }
}
