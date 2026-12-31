pragma ComponentBehavior: Bound
import QtQuick
import Hics.Motion
import Hics.LabClock 1.0

Window {
    id: win
    visible: true
    width: 400; height: 300
    required property int mode
    property int generation: 1
    property bool light: false
    property int actions: 0
    property string last: ""
    property bool opened: false
    property string ticket: ""
    property string stale: ""
    property int replies: 0
    property int late: 0
    readonly property Item recipient: receiver.item
    readonly property var paletteData: light ? presets.neutral : presets.expressive
    color: paletteData.canvas
    MotionPresets { id: presets }
    LabClock {
        id: host
        anchors.fill: parent
        policy: win.mode === 0 ? MotionPolicy.Full : win.mode === 1 ? MotionPolicy.Reduced : MotionPolicy.Off
        MotionLoad { id: load }
        Loader {
            id: receiver
            sourceComponent: Item {
                readonly property bool settled: win.opened ? transition.targetVisible : transition.sourceVisible
                MotionMorph {
                    id: transition
                    host: host
                    motionKey: String(win.generation)
                    sourceRect: Qt.rect(12,12,32,32)
                    targetRect: Qt.rect(60,40,180,180)
                    expanded: win.opened
                    surfaceColor: win.paletteData.accent
                }
            }
        }
        MotionBlob {
            id: popup
            anchors.fill: parent
            host: host
            anchor: Qt.rect(12,12,32,32)
            surfaceColor: win.paletteData.surface
            contentItem: Text { text: popup.targetKey; color: win.paletteData.ink }
            onCommandRequested: (key, command) => {
                ++win.actions
                win.last = key + "/" + command
            }
        }
    }

    function step(op: int, dt: int): bool {
        switch (op) {
        case 0:
            opened = !opened
            break
        case 1:
            light = !light
            break
        case 2:
            stale = load.begin(recipient, 60000)
            receiver.active = false
            ++generation
            receiver.active = true
            ticket = load.begin(recipient, 60000)
            if (!ticket || !stale) return false
            break
        case 3:
            stale = load.begin(recipient, 60000)
            ticket = load.begin(recipient, 60000)
            if (!ticket || !stale) return false
            break
        case 4:
            if (stale) {
                if (load.finish(stale,false)) return false
                ++late
            }
            break
        case 5:
            if (ticket) {
                if (!load.finish(ticket,false)) return false
                ++replies
                ticket = ""
            }
            break
        case 6:
            popup.attach(String(generation),popup.anchor)
            popup.expanded = true
            const token = popup.beginCommand()
            if (!popup.invoke(token,"choose") || popup.invoke(token,"choose")) return false
            break
        case 7:
            popup.expanded = false
            break
        }
        host.advance(dt * 1000)
        return host.sampleFrame() && load.pending === Boolean(ticket)
    }
    function finish(): string {
        for (let i=0; i<120; ++i) {
            host.advance(16000)
            if (!host.sampleFrame()) return ""
        }
        if (!receiver.item.settled || host.activeCount || popup.progress !== Number(popup.expanded)) return ""
        return JSON.stringify([generation,light,opened,actions,last,replies,late,load.pending,popup.expanded])
    }
}
