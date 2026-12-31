import Motion.Bench 1.0
pragma ComponentBehavior: Bound
import QtQuick
import Hics.Motion 1.0

MeasuredWindow {
    id: scene
    required property string mode
    property int tick: 0
    readonly property bool targetApplied: flight.expanded && !flight.sourceVisible
        && (flight.targetVisible || (flight.running && !flight.fading))
    readonly property real extent: flight.sourceVisible ? thumb.width
        : flight.targetVisible ? editor.width : flight.windowRect.width
    readonly property bool settled: flight.targetVisible
    width: 960
    height: 540
    visible: true
    color: "#171821"
    MotionHost {
        id: stage
        objectName: "stage"
        anchors.fill: parent
        policy: scene.mode === "Off" ? MotionPolicy.Off : scene.mode === "Reduced" ? MotionPolicy.Reduced : MotionPolicy.Full
        z: 2
    }
    Grid {
        id: tiles
        objectName: "tiles"
        columns: 8
        spacing: 8
        x: 16
        y: 16
        Repeater {
            model: 32
            Rectangle {
                objectName: "tile"
                width: 108
                height: 110
                radius: 12
                color: "#383953"
            }
        }
    }
    Rectangle {
        width: 3
        height: 3
        y: 502
        x: scene.tick
    }
    Rectangle {
        id: thumb
        x: 24
        y: 24
        width: 92
        height: 94
        color: "#d4ceff"
        opacity: flight.sourceVisible ? 1 : 0
    }
    Rectangle {
        id: editor
        x: 232
        y: 64
        width: 512
        height: 410
        color: thumb.color
        opacity: flight.targetVisible ? 1 : 0
    }
    MotionMorph {
        id: flight
        host: stage
        motionKey: "card"
        sourceItem: thumb
        targetItem: editor
        surfaceColor: thumb.color
        expanded: scene.tick > 0
    }
}
