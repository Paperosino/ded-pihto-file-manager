pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Hics.Motion
import Hics.LabClock 1.0

ApplicationWindow {
    id: lab
    width: 740
    height: 700
    minimumWidth: 380
    minimumHeight: 680
    visible: true
    title: scene.name.length ? scene.name + " · HICS MotionLab" : "HICS MotionLab"
    property alias expanded: scene.expanded
    property bool systemReduced: false
    readonly property int effectiveMode: windowTheme.effectiveRestriction
    property bool expressive: true
    readonly property var t: windowTheme.style
    color: t.canvas
    font.family: t.family
    font.pixelSize: t.body
    palette.text: t.ink
    palette.windowText: t.ink
    palette.buttonText: t.ink
    palette.button: t.surface
    palette.base: t.field
    palette.highlight: t.accent
    palette.highlightedText: t.onAccent

    QtObject {
        id: scene
        objectName: "scene"
        property bool expanded: false
        property string name: ""
    }
    MotionPresets { id: presets }
    MotionTheme {
        id: applicationTheme
        appearance: presets.neutral
        restriction: lab.systemReduced ? MotionPolicy.Reduced : MotionPolicy.Full
    }
    MotionTheme {
        id: windowTheme
        base: applicationTheme
        appearance: lab.expressive ? presets.expressive : ({})
        restriction: mode.currentIndex === 2 ? MotionPolicy.Off
                     : mode.currentIndex === 1 ? MotionPolicy.Reduced : MotionPolicy.Full
    }
    MotionValue {
        id: spring
        profile: MotionProfile.Spatial
        objectName: "channel"
        target: lab.expanded ? 1 : 0
    }
    MotionOpacity { id: fade; target: lab.expanded ? 1 : 0 }
    MotionScalar { id: dragSpring }
    MotionGroup { id: path }
    property bool paused: false
    property bool scripted: false
    property int elapsedUs: 0
    property int cursor: 0
    readonly property var cues: [[0, 90, 145], [0, 500], [0, 50, 100, 150, 200]]
    readonly property real rate: speed.value / 10

    function manual(): void {
        scripted = false
        paused = false
    }
    function replay(): void {
        scripted = false
        lab.expanded = false
        clock.finishVisuals()
        plot.samples = []
        plot.points = 0
        plot.requestPaint()
        elapsedUs = 0
        cursor = 0
        scripted = true
        paused = false
        advance(0)
    }
    function advance(us: int): void {
        const end = elapsedUs + us
        const plan = cues[choice.currentIndex]
        while (scripted && cursor < plan.length && plan[cursor] * 1000 <= end) {
            const when = plan[cursor] * 1000
            clock.advance(when - elapsedUs)
            elapsedUs = when
            lab.expanded = cursor % 2 === 0
            ++cursor
        }
        clock.advance(end - elapsedUs)
        elapsedUs = end
        if (scripted && !clock.activeCount)
            plot.record()
        if (scripted && cursor === plan.length && !clock.activeCount)
            scripted = false
    }
    FrameAnimation {
        id: playback
        running: !lab.paused && (lab.scripted || clock.activeCount > 0)
        onTriggered: lab.advance(Math.round(frameTime * lab.rate * 1000000))
    }
    LabClock {
        id: clock
        objectName: "clock"
        onFrameStatsChanged: plot.record()
        theme: windowTheme
        anchors.fill: parent
        Component.onCompleted: {
            track(spring)
            track(fade)
            track(dragSpring)
            trackGroup(path)
        }
    }

    Loader {
        id: studio
        active: false
        sourceComponent: Scenarios {
            systemReduced: lab.systemReduced
            onClosing: Qt.callLater(function() { studio.active = false })
        }
    }
    component ActionButton: Button {
        id: action
        property bool primary: false
        height: lab.t.control
        leftPadding: lab.t.inset
        rightPadding: lab.t.inset
        contentItem: Text {
            text: action.text
            color: action.primary ? lab.t.onAccent : lab.t.ink
            font: action.font
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            elide: Text.ElideRight
        }
        background: Rectangle {
            radius: lab.t.controlRadius
            color: action.primary ? lab.t.accent : lab.t.surface
            border.width: action.visualFocus ? lab.t.focusWidth : lab.t.border
            border.color: action.visualFocus ? lab.t.focus : action.hovered ? lab.t.ink : color
            opacity: action.down ? 0.8 : 1
        }
    }
    Shortcut {
        sequence: "Ctrl+Shift+T"
        onActivated: lab.expressive = !lab.expressive
    }
    Column {
        id: content
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        anchors.margins: lab.t.margin
        spacing: lab.t.gap
        Item {
            width: parent.width
            height: lab.t.control
            Text {
                objectName: "heading"
                anchors.left: parent.left
                anchors.right: switcher.left
                anchors.rightMargin: lab.t.gap
                anchors.verticalCenter: parent.verticalCenter
                text: qsTr("Spring reversal")
                elide: Text.ElideRight
                font.family: lab.t.family
                font.pixelSize: lab.t.headline
                font.weight: lab.t.weight
                color: lab.t.ink
            }
            ActionButton {
                id: switcher
                objectName: "switcher"
                anchors.right: parent.right
                focusPolicy: Qt.TabFocus
                text: lab.expressive ? "HICS Expressive" : qsTr("Qt Neutral")
                Accessible.name: qsTr("Switch theme") + " · " + text
                ToolTip.visible: hovered
                ToolTip.text: qsTr("Switch theme") + "  Ctrl+Shift+T"
                onClicked: lab.expressive = !lab.expressive
            }
        }
        TextField {
            id: editor
            objectName: "editor"
            width: parent.width
            height: lab.t.control
            leftPadding: lab.t.inset
            rightPadding: lab.t.inset
            placeholderText: qsTr("Scene name")
            Accessible.name: placeholderText
            placeholderTextColor: lab.t.secondary
            color: lab.t.ink
            onTextChanged: scene.name = text
            background: Rectangle {
                radius: lab.t.controlRadius
                color: lab.t.field
                border.color: editor.activeFocus ? lab.t.focus : lab.t.outline
                border.width: editor.activeFocus ? lab.t.focusWidth : lab.t.border
            }
        }
        Rectangle {
            id: trackArea
            objectName: "track"
            width: parent.width
            height: lab.t.track
            radius: lab.t.radius
            color: lab.t.surface
            property bool ready: false
            function redirect() {
                if (!ready)
                    return
                const origin = mapToItem(null, 0, 0)
                const t = lab.t
                const initial = Qt.rect(origin.x + t.inset, origin.y + (height - t.marker) / 2,
                                        t.marker, t.marker)
                const right = Qt.rect(origin.x + width - t.endWidth - t.inset,
                                      origin.y + (height - t.endHeight) / 2, t.endWidth, t.endHeight)
                path.retargetPath(initial, lab.expanded ? right : initial)
            }
            onWidthChanged: Qt.callLater(redirect)
            onHeightChanged: Qt.callLater(redirect)
            onYChanged: Qt.callLater(redirect)
            Component.onCompleted: {
                ready = true
                Qt.callLater(redirect)
            }
            Connections {
                target: lab
                function onExpandedChanged() { trackArea.redirect() }
                function onTChanged() { Qt.callLater(trackArea.redirect) }
            }
            Connections {
                target: content
                function onYChanged() { Qt.callLater(trackArea.redirect) }
            }
            Row {
                anchors.centerIn: parent
                spacing: lab.t.gap
                Repeater {
                    model: Math.max(0, Math.floor((trackArea.width - 2 * lab.t.inset) / (lab.t.dot + lab.t.gap)))
                    Rectangle {
                        width: lab.t.dot
                        height: width
                        radius: width / 2
                        color: lab.t.outline
                    }
                }
            }
            Rectangle {
                id: marker
                readonly property rect frame: path.snapshot.windowRect ?? Qt.rect(0, 0, 0, 0)
                readonly property point localOrigin: trackArea.mapFromItem(null, frame.x, frame.y)
                MotionBounds {
                    id: shape
                    requestedSize: Qt.size(marker.frame.width, marker.frame.height)
                    requestedRadius: lab.t.radius
                    requestedOpacity: 0.85 + 0.15 * fade.value
                }
                width: shape.width
                height: shape.height
                radius: shape.radius
                opacity: shape.opacity
                x: localOrigin.x
                y: localOrigin.y
                color: lab.t.accent
                Text {
                    anchors.centerIn: parent
                    visible: marker.width > 0
                    color: lab.t.onAccent
                    font.pixelSize: lab.t.arrow
                    text: lab.expanded ? "←" : "→"
                    Accessible.ignored: true
                }
            }
        }
        Text {
            text: "x   " + spring.value.toFixed(4) + "      v   " + spring.velocity.toFixed(4)
            font.family: lab.t.mono
            font.pixelSize: lab.t.metric
            color: lab.t.secondary
        }
        Canvas {
            id: plot
            objectName: "plot"
            width: parent.width
            height: 94
            property var samples: []
            property int points: 0
            readonly property color positionColor: lab.t.accent
            readonly property color speedColor: lab.t.focus
            onPositionColorChanged: requestPaint()
            onSpeedColorChanged: requestPaint()
            function record(): void {
                const last = samples[samples.length - 1]
                if (last && last[0] === lab.elapsedUs)
                    return
                samples.push([lab.elapsedUs, spring.value, spring.velocity])
                if (samples.length > 360)
                    samples.shift()
                points = samples.length
                requestPaint()
            }
            onPaint: {
                const ctx = getContext("2d")
                ctx.clearRect(0, 0, width, height)
                ctx.lineWidth = 2
                const end = Math.max(1000000, lab.elapsedUs)
                for (let k = 1; k <= 2; ++k) {
                    ctx.strokeStyle = k === 1 ? positionColor : speedColor
                    ctx.fillStyle = ctx.strokeStyle
                    ctx.font = "14px sans-serif"
                    ctx.fillText(k === 1 ? "x" : "v", 2, k === 1 ? 25 : 74)
                    ctx.beginPath()
                    ctx.moveTo(20, k === 1 ? 42 : 71)
                    ctx.lineTo(width, k === 1 ? 42 : 71)
                    ctx.globalAlpha = 0.35
                    ctx.stroke()
                    ctx.globalAlpha = 1
                    ctx.beginPath()
                    for (let i = 0; i < samples.length; ++i) {
                        const point = samples[i]
                        const px = width - (end - point[0]) / 1000000 * (width - 22)
                        if (px < 20)
                            continue
                        const py = k === 1 ? 42 - 38 * point[1] : 71 - 2 * point[2]
                        ctx.lineTo(px, py)
                    }
                    ctx.stroke()
                }
            }
        }
        Row {
            spacing: lab.t.gap
            width: parent.width
            ComboBox {
                id: choice
                objectName: "choice"
                width: parent.width * 0.44
                height: lab.t.control
                Accessible.name: qsTr("Scene")
                model: [qsTr("Double reversal"), qsTr("Round trip"), qsTr("Rapid changes")]
                onActivated: lab.replay()
                contentItem: Text {
                    text: choice.displayText
                    font: choice.font
                    leftPadding: lab.t.inset
                    rightPadding: 24
                    verticalAlignment: Text.AlignVCenter
                    elide: Text.ElideRight
                    color: lab.t.ink
                }
                indicator: Text {
                    anchors.right: parent.right
                    anchors.rightMargin: 10
                    anchors.verticalCenter: parent.verticalCenter
                    color: lab.t.ink
                    text: choice.down ? "▴" : "▾"
                }
                background: Rectangle {
                    color: lab.t.surface
                    radius: lab.t.controlRadius
                    border.color: choice.visualFocus ? lab.t.focus : lab.t.outline
                    border.width: choice.visualFocus ? lab.t.focusWidth : lab.t.border
                }
            }
            Slider {
                id: speed
                objectName: "speed"
                from: 1
                to: 20
                stepSize: 1
                value: 10
                snapMode: Slider.SnapAlways
                width: parent.width * 0.30
                height: lab.t.control
                Accessible.name: qsTr("Playback speed")
                Accessible.description: lab.rate.toFixed(1) + "×"
                background: Rectangle {
                    x: speed.leftPadding
                    y: (speed.height - height) / 2
                    width: speed.availableWidth
                    height: 5
                    radius: height / 2
                    color: lab.t.outline
                }
                handle: Rectangle {
                    width: 22
                    height: width
                    radius: width / 2
                    x: speed.leftPadding + speed.visualPosition * (speed.availableWidth - width)
                    y: (speed.height - height) / 2
                    color: speed.pressed ? lab.t.focus : lab.t.accent
                    border.width: speed.visualFocus ? lab.t.focusWidth : 0
                    border.color: lab.t.ink
                }
            }
            Text {
                anchors.verticalCenter: parent.verticalCenter
                text: lab.rate.toFixed(1) + "×"
                color: lab.t.ink
            }
        }
        Row {
            spacing: lab.t.gap
            ActionButton {
                objectName: "replay"
                text: qsTr("Replay")
                onClicked: lab.replay()
            }
            ActionButton {
                objectName: "pause"
                text: lab.paused ? qsTr("Resume") : qsTr("Pause")
                onClicked: lab.paused = !lab.paused
            }
            ActionButton {
                leftPadding: 8; rightPadding: 8
                objectName: "scenes"
                text: qsTr("Scenes")
                onClicked: { studio.active = true; studio.item.requestActivate() }
            }
            ActionButton {
                objectName: "step"
                text: qsTr("Step")
                onClicked: {
                    lab.paused = true
                    lab.advance(16667)
                }
            }
        }
        MotionDragArea {
            id: slider
            width: parent.width
            height: lab.t.knob
            channel: dragSpring
            travel: width - height
            selected: lab.expanded
            objectName: "drag"
            onMoved: if (driven) lab.manual()
            onProposed: (endpoint, velocity) => lab.expanded = endpoint
            Rectangle {
                anchors.fill: parent
                radius: lab.t.controlRadius
                color: lab.t.surface
            }
            Rectangle {
                x: slider.position * slider.travel
                width: slider.height
                height: width
                radius: lab.t.controlRadius
                color: lab.t.accent
            }
        }
        Row {
            spacing: lab.t.gap
            ActionButton {
                objectName: "reverse"
                primary: true
                text: lab.expanded ? qsTr("Move left") : qsTr("Move right")
                onPressed: lab.manual()
                onClicked: lab.expanded = !lab.expanded
            }
            ComboBox {
                id: mode
                objectName: "mode"
                height: lab.t.control
                width: Math.max(implicitWidth, lab.t.control * 3)
                Accessible.name: qsTr("Motion mode")
                Accessible.description: lab.systemReduced ? qsTr("System limits motion") : ""
                displayText: lab.systemReduced && currentIndex === 0 ? qsTr("Reduced") : currentText
                model: [qsTr("Full"), qsTr("Reduced"), qsTr("Off")]
                indicator: Text {
                    objectName: "modeIndicator"
                    anchors.right: parent.right
                    anchors.rightMargin: lab.t.inset
                    anchors.verticalCenter: parent.verticalCenter
                    text: mode.down ? "▴" : "▾"
                    color: lab.t.ink
                    font.pixelSize: lab.t.headline
                    Accessible.ignored: true
                }
                background: Rectangle {
                    color: lab.t.surface
                    radius: lab.t.controlRadius
                    border.color: mode.visualFocus ? lab.t.focus : lab.t.outline
                    border.width: mode.visualFocus ? lab.t.focusWidth : lab.t.border
                }
            }
        }
    }
}
