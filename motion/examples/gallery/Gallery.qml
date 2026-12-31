pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import Hics.Motion 1.0

ApplicationWindow {
    id: win
    required property var photos
    property int current: -1
    property int angle: 0
    property string url: ""
    visible: true
    width: 840
    height: 600
    minimumWidth: 680
    minimumHeight: 540
    title: qsTr("Photo desk · session edits")
    color: palette.window

    ListModel { id: album }
    Component.onCompleted: { for (let i = 0; i < photos.length; ++i) album.append({picture: String(photos[i].picture), caption: String(photos[i].caption), angle: 0}) }

    function closePhoto(): void {
        menu.expanded = false
        flight.expanded = false
        flight.reset()
        flight.sourceItem = null
        current = -1
        url = ""
        list.forceActiveFocus()
    }
    Shortcut {
        sequence: "Escape"
        enabled: win.current >= 0 && !menu.expanded
        onActivated: win.closePhoto()
    }
    ListView {
        id: list
        model: album
        width: 192
        anchors { top: parent.top; bottom: parent.bottom; left: parent.left; margins: 16 }
        clip: true
        spacing: 8
        interactive: win.current < 0
        delegate: ItemDelegate {
            id: card
            required property int index
            required property string picture
            required property string caption
            required property int angle
            objectName: "photo" + index
            width: list.width
            height: 150
            enabled: win.current < 0 && thumb.status === Image.Ready
            Accessible.name: caption
            contentItem: Column {
                Image {
                    id: thumb
                    width: parent.width
                    height: 110
                    source: card.picture
                    asynchronous: true
                    sourceSize: Qt.size(320, 320)
                    fillMode: Image.PreserveAspectFit
                    rotation: card.angle
                    scale: rotation % 180 ? Math.min(1, height / width) : 1
                    opacity: win.current !== card.index || flight.sourceVisible ? 1 : (flight.targetVisible ? 0.6 : 0)
                }
                Label {
                    width: parent.width
                    elide: Text.ElideMiddle
                    color: win.palette.windowText
                    textFormat: Text.PlainText
                    text: thumb.status === Image.Error ? qsTr("Unreadable image") : card.caption
                }
            }
            onClicked: {
                if (win.current >= 0) return
                win.current = index
                win.url = picture
                win.angle = angle
                field.text = caption
                flight.sourceItem = thumb
                flight.expanded = true
                closeButton.forceActiveFocus()
            }
        }
    }
    Label {
        anchors.centerIn: editor
        visible: win.current < 0
        text: qsTr("Select a photo to edit")
    }
    Item {
        id: editor
        anchors { left: list.right; right: parent.right; top: parent.top; bottom: parent.bottom; margins: 24 }
        visible: win.current >= 0
        Button {
            id: closeButton
            text: qsTr("Close")
            onClicked: win.closePhoto()
        }
        Button {
            id: tools
            objectName: "tools"
            anchors.right: parent.right
            text: qsTr("Transform")
            enabled: flight.targetVisible
            onClicked: menu.expanded = !menu.expanded
        }
        Image {
            id: preview
            objectName: "preview"
            anchors { top: tools.bottom; bottom: form.top; left: parent.left; right: parent.right; margins: 16 }
            source: win.url
            sourceSize: Qt.size(1600, 1600)
            asynchronous: true
            fillMode: Image.PreserveAspectFit
            rotation: win.angle
            scale: rotation % 180 ? Math.min(height / width, width / height) : 1
            opacity: flight.targetVisible ? 1 : 0
        }
        MotionFormSection {
            id: form
            anchors.bottom: parent.bottom
            width: parent.width
            host: stage
            title: qsTr("Caption")
            textColor: win.palette.windowText
            errorColor: win.color.hslLightness < 0.5 ? "#ffacb7" : "#922337"
            errorText: field.text.trim() ? "" : qsTr("Enter a caption")
            TextField { id: field; objectName: "caption"; width: form.width }
            Button {
                objectName: "apply"
                text: qsTr("Apply to album")
                enabled: form.valid && flight.targetVisible
                onClicked: {
                    album.set(win.current, {caption: field.text.trim(), angle: win.angle})
                    win.closePhoto()
                }
            }
        }
    }
    MotionHost { id: stage; anchors.fill: parent; z: 2 }
    MotionMorph {
        id: flight
        objectName: "flight"
        host: stage
        motionKey: win.current < 0 ? "" : String(win.current)
        targetItem: preview
        surfaceColor: win.color
        content: Component {
            Image {
                source: win.url
                sourceSize: Qt.size(320, 320)
                fillMode: Image.PreserveAspectFit
                rotation: win.angle
                scale: rotation % 180 ? Math.min(height / Math.max(1,width), width / Math.max(1,height)) : 1
            }
        }
    }
    MotionBlob {
        id: menu
        objectName: "menu"
        anchors.fill: parent
        z: 3
        host: stage
        anchor: Qt.rect(editor.x + tools.x, editor.y + tools.y, tools.width, tools.height)
        preferredEdge: Qt.BottomEdge
        onDismissRequested: expanded = false
        contentItem: Button {
            objectName: "rotate"
            implicitWidth: 200
            implicitHeight: 60
            text: qsTr("Rotate clockwise")
            onClicked: {
                win.angle = (win.angle + 90) % 360
                menu.expanded = false
            }
        }
    }
}
