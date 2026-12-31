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
        id: spring
        objectName: "channel"
        target: lab.expanded ? 1 : 0
    }

    MotionHost {
        policy: motionOff.checked ? MotionPolicy.Off : MotionPolicy.Full
        anchors.fill: parent
        Component.onCompleted: track(spring)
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
            id: trackArea
            width: parent.width
            height: 120
            radius: 24
            color: lab.palette.alternateBase
            Rectangle {
                id: marker
                MotionBounds {
                    id: shape
                    requestedSize: Qt.size(72, 72)
                    requestedRadius: 24
                    requestedOpacity: 0.85 + 0.15 * spring.value
                }
                width: shape.width
                height: shape.height
                radius: shape.radius
                opacity: shape.opacity
                anchors.verticalCenter: parent.verticalCenter
                anchors.left: parent.left
                anchors.leftMargin: 16
                transform: MotionOffset {
                    channel: spring
                    travel: Qt.point(trackArea.width - marker.width - 32, 0)
                }
                color: lab.palette.highlight
            }
        }
        Label {
            text: "x   " + spring.value.toFixed(4) + "      v   " + spring.velocity.toFixed(4)
            font.family: "monospace"
        }
        Row {
            spacing: 16
            Button {
                objectName: "reverse"
                text: lab.expanded ? qsTr("Move left") : qsTr("Move right")
                onClicked: lab.expanded = !lab.expanded
            }
            CheckBox {
                id: motionOff
                text: qsTr("Disable motion")
            }
        }
    }
}
