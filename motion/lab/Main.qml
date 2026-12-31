import QtQuick
import QtQuick.Controls
import Hics.Motion

ApplicationWindow {
    id: lab
    width: 640
    height: 380
    minimumWidth: 380
    minimumHeight: 360
    visible: true
    title: "HICS MotionLab"
    property bool expanded: false

    MotionTheme { id: applicationTheme }
    MotionTheme {
        id: windowTheme
        base: applicationTheme
        restriction: mode.currentIndex === 2 ? MotionPolicy.Off
                     : mode.currentIndex === 1 ? MotionPolicy.Reduced : MotionPolicy.Full
    }
    MotionScalar {
        id: spring
        frequency: windowTheme.omega.spatial
        objectName: "channel"
        target: lab.expanded ? 1 : 0
    }

    MotionOpacity { id: fade; target: lab.expanded ? 1 : 0 }
    MotionScalar { id: dragSpring }
    MotionGroup { id: path }
    MotionHost {
        theme: windowTheme
        anchors.fill: parent
        Component.onCompleted: {
            track(spring)
            track(fade)
            track(dragSpring)
            trackGroup(path)
        }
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
            property bool ready: false
            function redirect() {
                if (!ready)
                    return
                const origin = mapToItem(null, 0, 0)
                const initial = Qt.rect(origin.x + 16, origin.y + 24, 72, 72)
                const right = Qt.rect(origin.x + width - 112, origin.y + 16, 96, 88)
                path.retargetPath(initial, lab.expanded ? right : initial)
            }
            onWidthChanged: redirect()
            Component.onCompleted: Qt.callLater(function() {
                trackArea.ready = true
                trackArea.redirect()
            })
            Connections {
                target: lab
                function onExpandedChanged() { trackArea.redirect() }
            }
            Rectangle {
                id: marker
                readonly property rect frame: path.snapshot.windowRect ?? Qt.rect(0, 0, 72, 72)
                readonly property point localOrigin: trackArea.mapFromItem(null, frame.x, frame.y)
                MotionBounds {
                    id: shape
                    requestedSize: Qt.size(marker.frame.width, marker.frame.height)
                    requestedRadius: 24
                    requestedOpacity: 0.85 + 0.15 * fade.value
                }
                width: shape.width
                height: shape.height
                radius: shape.radius
                opacity: shape.opacity
                x: localOrigin.x
                y: localOrigin.y
                color: lab.palette.highlight
            }
        }
        Label {
            text: "x   " + spring.value.toFixed(4) + "      v   " + spring.velocity.toFixed(4)
            font.family: "monospace"
        }
        MotionDragArea {
            id: slider
            width: parent.width
            height: 32
            channel: dragSpring
            travel: width - 32
            selected: lab.expanded
            onProposed: (endpoint, velocity) => lab.expanded = endpoint
            Rectangle {
                anchors.fill: parent
                radius: 16
                color: lab.palette.alternateBase
            }
            Rectangle {
                x: slider.position * slider.travel
                width: 32
                height: 32
                radius: 16
                color: lab.palette.highlight
            }
        }
        Row {
            spacing: 16
            Button {
                objectName: "reverse"
                text: lab.expanded ? qsTr("Move left") : qsTr("Move right")
                onClicked: lab.expanded = !lab.expanded
            }
            ComboBox {
                id: mode
                Accessible.name: qsTr("Motion mode")
                model: [qsTr("Full"), qsTr("Reduced"), qsTr("Off")]
            }
        }
    }
}
