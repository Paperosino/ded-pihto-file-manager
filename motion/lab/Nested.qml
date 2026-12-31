pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Hics.Motion

ApplicationWindow {
    id: win
    visible: true
    width: 540
    height: 380
    minimumWidth: 360
    minimumHeight: 320
    title: qsTr("Nested preview · HICS MotionLab")
    property int depth: 0
    property bool systemReduced: false
    property int mode: MotionPolicy.Full
    readonly property var t: sceneTheme.style
    readonly property bool moving: lower.running || upper.running
    readonly property bool stacked: upper.running && lower.running
    readonly property alias layers: stage.visualLayer
    readonly property bool previewVisible: lower.targetVisible
    readonly property bool dialogVisible: upper.targetVisible
    readonly property alias note: editor.text
    color: t.canvas
    font.family: t.family
    font.pixelSize: t.body
    MotionPresets { id: presets }
    MotionTheme { id: sceneTheme; appearance: presets.expressive; restriction: win.systemReduced && win.mode === MotionPolicy.Full ? MotionPolicy.Reduced : win.mode }

    MotionFocusRoute { id: returnRoute; scope: stage }
    property var previewOrigin
    property var dialogOrigin
    function sourceRows(): var {
        return [{key: "preview", control: tile}, {key: "details", control: details}]
    }
    function back(): void {
        const bookmark = depth === 2 ? dialogOrigin : previewOrigin
        depth--
        const target = returnRoute.resolve(bookmark, sourceRows())
        if (target)
            target.control.forceActiveFocus(Qt.ShortcutFocusReason)
    }
    function enter(level: int, control: Item): void {
        if (level === 1)
            previewOrigin = returnRoute.remember(sourceRows(), "preview")
        else
            dialogOrigin = returnRoute.remember(sourceRows(), "details")
        depth = level
        control.forceActiveFocus(Qt.ShortcutFocusReason)
    }
    Shortcut {
        sequence: "Escape"
        enabled: win.depth > 0
        autoRepeat: false
        onActivated: win.back()
    }

    component Action: Button {
        id: action
        Accessible.ignored: !enabled
        property bool painted: true
        height: win.t.control
        width: Math.min(implicitWidth, parent.width - 16)
        leftPadding: win.t.inset
        rightPadding: win.t.inset
        contentItem: Text {
            opacity: action.painted ? 1 : 0
            Accessible.ignored: true
            text: action.text
            color: win.t.onAccent
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            elide: Text.ElideRight
        }
        background: Rectangle {
            opacity: action.painted ? 1 : 0
            radius: win.t.controlRadius
            color: win.t.accent
            border.width: action.activeFocus ? win.t.focusWidth : 0
            border.color: win.t.focus
        }
    }
    MotionHost {
        id: stage
        anchors.fill: parent
        theme: sceneTheme
        Action {
            id: tile
            objectName: "tile"
            anchors.centerIn: parent
            text: qsTr("Open preview")
            focus: true
            enabled: win.depth === 0
            painted: lower.sourceVisible
            onClicked: win.enter(1, editor)
        }
        Rectangle {
            id: preview
            anchors.fill: parent
            anchors.margins: win.t.margin
            color: win.t.surface
            radius: win.t.controlRadius
            enabled: win.depth === 1
            opacity: lower.targetVisible ? 1 : 0
            Action {
                anchors.horizontalCenter: parent.horizontalCenter
                anchors.bottom: editor.top
                anchors.bottomMargin: win.t.gap
                text: qsTr("Close preview")
                onClicked: win.back()
            }
            TextField {
                id: editor
                objectName: "note"
                anchors.centerIn: parent
                width: parent.width - 2 * win.t.margin
                height: win.t.control
                placeholderText: qsTr("Your preview note")
                Accessible.name: placeholderText
                Accessible.ignored: !enabled
                placeholderTextColor: win.t.ink
                color: win.t.ink
                background: Rectangle {
                    color: win.t.field
                    radius: win.t.controlRadius
                    border.width: editor.activeFocus ? win.t.focusWidth : 0
                    border.color: win.t.focus
                }
                KeyNavigation.tab: details
            }
            Action {
                id: details
                objectName: "details"
                text: qsTr("Show details")
                anchors.top: editor.bottom
                anchors.topMargin: win.t.gap
                anchors.horizontalCenter: parent.horizontalCenter
                painted: upper.sourceVisible
                onClicked: win.enter(2, closeButton)
            }
        }
        Rectangle {
            id: dialog
            anchors.centerIn: parent
            width: Math.min(320, preview.width - 16)
            height: 160
            radius: win.t.controlRadius
            color: win.t.canvas
            border.color: win.t.accent
            enabled: win.depth === 2
            opacity: upper.targetVisible ? 1 : 0
            Text {
                anchors.horizontalCenter: parent.horizontalCenter
                anchors.bottom: closeButton.top
                anchors.bottomMargin: win.t.gap
                text: qsTr("Preview details")
                color: win.t.ink
            }
            Action {
                id: closeButton
                objectName: "dismiss"
                anchors.horizontalCenter: parent.horizontalCenter
                y: parent.height / 2
                text: qsTr("Back to preview")
                onClicked: win.back()
            }
        }
        MotionMorph {
            id: upper
            host: stage
            layerOrder: 1
            motionKey: "details"
            sourceItem: details
            targetItem: dialog
            expanded: win.depth === 2
            surfaceColor: win.t.canvas
        }
        MotionMorph {
            id: lower
            host: stage
            motionKey: "preview"
            sourceItem: tile
            targetItem: preview
            expanded: win.depth > 0
            surfaceColor: win.t.surface
        }
    }
}
