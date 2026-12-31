import QtQuick
import QtQuick.Controls
import Hics.Motion

ApplicationWindow {
    id: lab
    width: 640
    height: 380
    minimumWidth: 380
    minimumHeight: 320
    visible: true
    title: "HICS MotionLab"
    property bool expanded: false

    MotionScalar {
        id: channel
        objectName: "channel"
        target: lab.expanded ? 1 : 0
    }

    FrameAnimation {
        running: channel.active && lab.visible
        onTriggered: channel.sample()
    }

    Column {
        anchors.fill: parent
        anchors.margins: 28
        spacing: 18
        Label {
            text: qsTr("Spring reversal")
            font.pixelSize: 24
            font.bold: true
        }
        Rectangle {
            width: parent.width
            height: 120
            radius: 24
            color: lab.palette.alternateBase
            Rectangle {
                width: 72
                height: 72
                radius: 24
                anchors.verticalCenter: parent.verticalCenter
                x: 16 + (parent.width - width - 32) * channel.value
                color: lab.palette.highlight
            }
        }
        Label {
            text: "x   " + channel.value.toFixed(4) + "      v   " + channel.velocity.toFixed(4)
            font.family: "monospace"
        }
        Button {
            objectName: "reverse"
            text: lab.expanded ? qsTr("Move left") : qsTr("Move right")
            onClicked: lab.expanded = !lab.expanded
        }
    }
}
