import QtQuick
import QtQuick.Controls
import Hics.Native

Window {
    id: win
    width: 600
    height: 400
    visible: true
    property bool observerEnabled: true
    property bool baseline: false
    property bool consume: false
    property int taps: 0
    property int cancels: 0
    property int presses: 0
    TextInput { objectName: "source"; x: 50; y: 220; width: 200; height: 40; text: "draft" }
    TextInput { objectName: "lower"; x: 100; y: 100; width: 350; height: 40; text: "filter" }
    TextField {
        objectName: "editor"
        x: 100; y: 160; width: 350; height: 40
        text: "rename"
        ContextMenu.menu: Menu {
            objectName: "fieldMenu"
            popupType: Popup.Item
            MenuItem { text: "Copy" }
        }
    }
    Item {
        anchors.fill: parent
        z: 100
        PassiveTapObserver {
            enabled: win.observerEnabled && !win.baseline
            acceptedButtons: Qt.LeftButton
            gesturePolicy: TapHandler.DragThreshold
            onTapped: win.taps++
            onCanceled: win.cancels++
        }
        TapHandler {
            enabled: win.observerEnabled && win.baseline
            acceptedButtons: Qt.LeftButton
            gesturePolicy: TapHandler.DragThreshold
            onTapped: win.taps++
            onCanceled: win.cancels++
        }
    }
    MouseArea {
        anchors.fill: parent
        z: 200
        enabled: win.consume
        onPressed: win.presses++
    }
}
