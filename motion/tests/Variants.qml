pragma ComponentBehavior: Bound
import QtQuick
import Hics.Motion
import Hics.LabClock 1.0

Window {
    id: win
    width: 640; height: 420; visible: true
    readonly property string language: Qt.locale().name.slice(0, 2)
    readonly property bool rtl: Qt.application.layoutDirection === Qt.RightToLeft
    readonly property var theme: light ? presets.neutral : presets.expressive
    readonly property string caption: ({ru:"Открыть файл", en:"Open file", ar:"فتح الملف"})[language]
    property bool light: false
    property int mode: 0
    property int calls: 0
    property int actions: 0
    property int proposals: 0
    readonly property real dragged: drag.position
    property bool opened: false
    color: theme.canvas
    MotionPresets { id: presets }
    LabClock {
        id: host
        anchors.fill: parent
        policy: win.mode === 0 ? MotionPolicy.Full : win.mode === 1 ? MotionPolicy.Reduced : MotionPolicy.Off
        Component.onCompleted: {
            track(value)
            track(channel)
            trackGroup(path)
        }
        MotionValue { id: value; profile: MotionProfile.Spatial; target: win.opened ? 1 : 0 }
        MotionGroup { id: path }
        Item {
            id: tile
            x: win.rtl ? 490 : 20; y: 30
            width: 130; height: 54
            Rectangle {
                anchors.fill: parent
                visible: morph.sourceVisible
                color: win.theme.accent
                Text {
                    id: title
                    anchors.centerIn: parent
                    text: win.caption
                    color: win.theme.onAccent
                }
            }
        }
        MotionAnchor { id: origin; item: tile; motionKey: "card"; generation: "1" }
        Rectangle {
            id: preview
            x: 60; y: 110; width: 520; height: 170
            visible: morph.targetVisible
            color: win.theme.accent
        }
        MotionMorph {
            id: morph
            host: host
            motionKey: "card"
            sourceAnchors: [origin]
            sourceGeneration: "1"
            targetItem: preview
            expanded: win.opened
            surfaceColor: win.theme.accent
        }
        MotionBlob {
            id: menu
            anchors.fill: parent
            host: host
            anchor: Qt.rect(tile.x, tile.y, tile.width, tile.height)
            surfaceColor: win.theme.surface
            contentItem: Text { text: win.caption; color: win.theme.ink }
            onCommandRequested: (key, command) => {
                if (key === "card" && command === "open") ++win.actions
            }
        }
        MotionProgress {
            id: progress
            x: 20; y: 300; width: 600
            description: win.caption
            phase: MotionProgress.Working
            confirmed: 35; total: 100
            trackColor: win.theme.field
            textColor: win.theme.ink
            fillColor: win.theme.accent
        }
        MotionLoad { id: load }
        MotionScalar { id: channel }
        MotionDragArea {
            id: drag
            x: 210; y: 360; width: 220; height: 44
            channel: channel
            travel: 176
            selected: false
            onProposed: ++win.proposals
            Rectangle { x: drag.position * drag.travel; width: 44; height: 44; radius: 22; color: win.theme.accent }
        }
        MotionFocusRoute { id: route; scope: host }
        Rectangle {
            id: button
            objectName: "command"
            x: win.rtl ? 460 : 20; y: 360; width: 160; height: 44
            color: win.theme.accent
            Accessible.role: Accessible.Button
            Accessible.name: win.caption
            Text { anchors.centerIn: parent; text: win.caption; color: win.theme.onAccent }
            Keys.onReturnPressed: win.toggle()
            TapHandler { onTapped: win.toggle() }
        }
    }
    function toggle(): void {
        ++calls
        opened = !opened
        path.morphPath(Qt.rect(0,0,1,1), Qt.rect(0,0,opened ? 200 : 1,1), value.frequency)
        menu.expanded = opened
    }
    function tick(ms: int): bool {
        host.advance(ms * 1000)
        return host.sampleFrame()
    }
    function prepare(): bool {
        const old = load.begin(tile, 3000)
        const fresh = load.begin(tile, 3000)
        if (load.finish(old, false) || !load.finish(fresh, false)) return false
        const action = {key:"open", control:button}
        const mark = route.remember([action], "open")
        route.resolve(mark,[action]).control.forceActiveFocus()
        return title.width > 0 && title.width < tile.width && origin.resolve().available
            && progress.percent === 35 && (progress.layoutDirection === Qt.RightToLeft) === rtl
            && menu.attach("card",menu.anchor)
    }
    property real prior: 0
    function forward(): bool {
        if (calls !== 1 || !opened || !tick(0) || !tick(75)) return false
        prior = morph.windowRect.width
        console.info("forward", prior,value.value,path.running,menu.progress,host.activeCount)
        if (mode === 0) return prior > 130 && prior < 520 && value.value > 0
            && value.value < 1 && path.running && menu.progress > 0
        return morph.targetVisible && value.value === 1 && !path.running
    }
    function reverse(): bool {
        if (calls !== 2 || opened) return false
        if (mode === 0 && (Math.abs(morph.windowRect.width - prior) > .01
            || morph.sizeVelocity.x <= 0 || menu.progress <= 0 || menu.progress >= 1)) return false
        for (let i=0; i<100; ++i) if (!tick(16)) return false
        return morph.sourceVisible && value.value === 0 && !path.running && menu.progress === 0
            && button.activeFocus
    }
    function finish(): bool {
        if (calls !== 3 || !opened) return false
        for (let i=0; i<100; ++i) if (!tick(16)) return false
        const token = menu.beginCommand()
        return morph.targetVisible && menu.progress === 1 && menu.invoke(token,"open")
            && !menu.invoke(token,"open") && actions === 1 && host.activeCount === 0
    }
}
