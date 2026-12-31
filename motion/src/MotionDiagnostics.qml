pragma ComponentBehavior: Bound
import QtQuick
import Hics.Motion 1.0

Loader {
    id: overlay
    required property MotionHost host
    required property string owner
    required property string generation
    property MotionGroup group: null
    property MotionScalar channel: null
    property rect bounds: Qt.rect(0, 0, 0, 0)
    property point travel: Qt.point(0, 0)
    active: false
    focus: false
    clip: true

    sourceComponent: Item {
        id: display
        readonly property var frame: overlay.group?.snapshot
        readonly property rect box: frame?.windowRect ?? overlay.bounds
        readonly property point velocity: frame?.originVelocity
            ?? Qt.point(overlay.travel.x * (overlay.channel?.velocity ?? 0),
                        overlay.travel.y * (overlay.channel?.velocity ?? 0))
        readonly property string ticket: overlay.group?.requestId ?? overlay.channel?.requestId ?? ""
        readonly property bool moving: overlay.group?.running ?? overlay.channel?.active ?? false
        readonly property string outcome: moving ? "Running"
            : (overlay.host?.outcome(ticket) || "—")

        Rectangle {
            x: display.box.x; y: display.box.y
            width: display.box.width; height: display.box.height
            color: "transparent"
            border.width: 2
            border.color: "#50e4ff"
        }
        Item {
            id: vector
            x: display.box.x + display.box.width / 2
            y: display.box.y + display.box.height / 2
            width: Math.min(140, Math.hypot(display.velocity.x, display.velocity.y) * 0.1)
            visible: width > 0
            rotation: Math.atan2(display.velocity.y, display.velocity.x) * 180 / Math.PI
            transformOrigin: Item.TopLeft
            Rectangle { y: -1.5; width: vector.width; height: 3; color: "#ffbf45" }
            Repeater {
                model: [35, -35]
                Rectangle {
                    required property int modelData
                    width: Math.min(10, vector.width / 2); height: 3
                    x: vector.width - width; y: -1.5
                    rotation: modelData
                    transformOrigin: Item.Right
                    color: "#ffbf45"
                }
            }
        }
        Rectangle {
            color: "#101823"
            radius: 5
            width: Math.min(display.width, label.implicitWidth + 16)
            height: label.implicitHeight + 10
            y: display.box.y >= height ? display.box.y - height
                : Math.max(0, Math.min(display.height - height, display.box.y + display.box.height))
            x: Math.max(0, Math.min(display.width - width, display.box.x))
            Text {
                id: label
                x: 8; y: 5
                width: Math.max(0, parent.width - 16)
                color: "#ffffff"
                font.pixelSize: 13
                textFormat: Text.PlainText
                wrapMode: Text.WrapAnywhere
                text: overlay.owner + " · g" + overlay.generation + " · #" + display.ticket
                    + " · " + display.outcome + " · (" + Math.round(display.velocity.x)
                    + ", " + Math.round(display.velocity.y) + ") px/s"
            }
        }
    }
}
