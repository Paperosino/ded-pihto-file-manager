// Test-only counterexample. The observer must reject this frame.
import QtQuick
import QtQuick.Controls
ApplicationWindow {
    visible: true
    width: 440
    height: 300
    color: "#171717"
    Popup {
        id: popup
        width: 270
        height: 200
        x: 30
        y: 30
        padding: 0
        background: Rectangle { color: "#202020" }
        TextField {
            x: 25
            y: 25
            width: 180
            height: 36
            background: Rectangle { color: "#ffffff" }
        }
        Text {
            x: 25
            y: 90
            text: "Unreadable"
            font.pixelSize: 18
            color: "#444444"
        }
        Button {
            x: 240
            y: 140
            width: 125
            text: "Overflow"
        }
        onOpened: Qt.callLater(function() { window.requestUpdate() })
    }
    id: window
    Component.onCompleted: popup.open()
    Timer { running: true; interval: 600; onTriggered: Qt.quit() }
}
