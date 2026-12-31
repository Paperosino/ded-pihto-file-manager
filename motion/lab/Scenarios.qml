pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Hics.Motion
import Hics.LabClock 1.0

ApplicationWindow {
    id: win
    visible: true
    width: 820
    height: 640
    minimumWidth: 600
    minimumHeight: 610
    title: "MotionLab · Scenarios"
    property bool systemReduced: false
    property int number: picker.currentIndex + 1
    property bool deterministic: false
    property bool playing: false
    property bool truncated: false
    property int ms: 0
    property int cursor: 0
    property string saved: ""
    property var trace: []
    readonly property var names: ["01  Reverse", "02  Late previews", "03  Menu routing",
        "04  Layout and sort", "05  Source removed", "06  Source scrolled",
        "07  Resize panel", "08  Access request", "09  Cancel load",
        "10  Lost grab", "11  Background copy", "12  Command burst"]
    readonly property var scripts: [
        [[0,"Open"],[90,"Close"],[145,"Open"]],
        [[0,"A"],[90,"B"],[180,"C"],[280,"Reply C"],[370,"Reply A"],[460,"Reply B"]],
        [[0,"A"],[120,"B"],[240,"C"],[480,"Enter"]],
        [[0,"Select B"],[90,"List + sort"],[260,"Grid + sort"]],
        [[0,"Open"],[32,"Remove A"]],
        [[0,"Open"],[550,"Scroll"],[700,"Close"]],
        [[0,"Narrow"],[100,"Panel"],[220,"Wide"]],
        [[0,"Open"],[350,"Request"],[600,"Esc"],[850,"Esc"]],
        [[0,"Load"],[250,"Cancel"],[500,"Reply A"]],
        [[0,"Grab"],[150,"Move"],[400,"Lose grab"]],
        [[0,"Copy"],[220,"Pause"],[420,"Hide"],[650,"Error"]],
        Array.from({length:30}, (_,i) => [Math.floor(i*1000/30),i%2 ? "Close" : "Open"]).concat([[1000,"Off"]])
    ]
    readonly property var plan: scripts[number-1]
    readonly property var view: stage.item
    readonly property var theme: presets.expressive
    MotionPresets { id: presets }
    color: theme.canvas
    palette.button: theme.surface
    palette.buttonText: theme.ink
    palette.windowText: theme.ink
    palette.text: theme.ink
    palette.base: theme.field
    palette.highlight: theme.accent
    palette.highlightedText: theme.onAccent
    font.pixelSize: 15

    function record(action: string): void {
        if (!view) return
        if (trace.length >= 10000) { truncated = true; return }
        trace.push({ms, action, state:view.stateData()})
        if (number === 1) comparison.requestPaint()
    }
    function reset(autoRun: bool): void {
        playing = false
        if (view) view.clock.parent = null
        stage.active = false
        ms = cursor = 0
        saved = ""
        trace = []
        truncated = false
        stage.active = true
        playing = autoRun
        record("start")
    }
    function manual(action: string): void {
        playing = false
        record("before " + action)
        view.dispatch(action)
        record(action)
    }
    // Synchronous runner for the diagnostic process only. No wall-clock waits.
    function runManual(input: string): string {
        const spec = JSON.parse(input)
        const scenes = ["reverse","preview","menu","layout","remove","scroll",
                        "resize","access","load","grab","copy","burst"]
        const sceneIndex = scenes.indexOf(spec.scene)
        if (sceneIndex < 0) return ""
        deterministic = true
        picker.currentIndex = sceneIndex
        reset(false)
        view.panelPair = spec.film === true && spec.scene === "resize"
        let random = spec.seed
        const frames = []
        let commands = 0
        if (spec.frames) replay.forceActiveFocus()
        function snapshot(point, direction) {
            if (!spec.frames || (spec.film && point !== "film")) return true
            const file = frames.length + ".png"
            const board = win.view
            const crop = board.mapToItem(null, Qt.rect(0,0,board.width,board.height))
            if (frames.length >= 128 || !board.clock.capture(spec.frames + "/" + file, crop))
                return false
            frames.push(Object.assign({point, file, direction, commands, ms:win.ms,
                focus:win.activeFocusItem?.objectName ?? ""}, board.projection(crop)))
            return true
        }
        if (spec.film && !snapshot("film", 0)) return ""
        function advanceTo(time) {
            while (win.ms < time) {
                random = (Math.imul(1664525, random) + 1013904223) >>> 0
                const previous = win.view.position
                const dt = Math.min(spec.frames ? 1 : 12 + random % 9, time - win.ms)
                win.ms += dt
                win.view.clock.advance(dt * 1000)
                if (!win.view.clock.sampleFrame()) return false
                if (spec.film) {
                    if (win.ms === Math.round(frames.length * 1000 / 60)
                            && win.ms < spec.expect.atMs && !snapshot("film", 0)) return false
                } else if (spec.frames) {
                    const current = win.view.position
                    for (const q of [.25,.5,.75]) {
                        if (((previous < q && current >= q) || (previous > q && current <= q))
                            && !snapshot(q, Math.sign(current - previous))) return false
                    }
                }
                win.record("frame")
            }
            return true
        }
        for (const event of spec.events) {
            if (!advanceTo(event.ms)) return ""
            const key = event.key.slice(-1)
            let action = plan.find(e => e[1].toLowerCase() === event.action)?.[1]
            if (event.action === "choose" && [2,3].includes(number)) action = key
            if (event.action === "reply" && [2,9].includes(number)) action = "Reply " + key
            if (!action || !plan.some(e => e[1] === action)) return ""
            const expected = ["A","B","C"].includes(action) ? action :
                action.startsWith("Reply ") ? action.slice(-1) :
                action === "Select B" ? "B" : view.key
            if (key !== expected) return ""
            if (!snapshot("before", Math.sign(view.stateData().v))) return ""
            manual(action)
            ++commands
            if (!snapshot("after", Math.sign(view.stateData().v))) return ""
            trace[trace.length - 1].input = event
        }
        if (!advanceTo(spec.expect.atMs) || truncated) return ""
        if (!snapshot("end", Math.sign(view.stateData().v))) return ""
        record("expect")
        if (truncated) return ""
        const state = view.stateData()
        const actual = Object.assign({}, state, {key:"file-" + state.key,
            expanded:state.target, activeChannels:state.active})
        return JSON.stringify({schema:1, scene:spec.scene, seed:spec.seed,
                               clock:"manual", actual, events:trace, frames})
    }
    function save(): void {
        record("export")
        if (truncated) { saved = qsTr("Timeline full. Reset and replay before export."); return }
        saved = view.clock.saveTrace(JSON.stringify({schema:1, scene:number, events:trace}, null, 2))
            || qsTr("Could not save timeline")
    }
    FrameAnimation {
        running: !win.deterministic && !!win.view && (win.playing || win.view.clock.activeCount > 0)
        onTriggered: {
            if (!win.view) return
            if (win.playing && win.cursor < win.plan.length) {
                const event = win.plan[win.cursor]
                if (win.ms >= event[0]) {
                    if (event[1] === "Remove A" && win.view.fraction < .5 && win.ms < 500) {
                        ++win.ms
                        win.view.clock.advance(1000)
                        return
                    }
                    win.record("before " + event[1])
                    ++win.cursor
                    win.view.dispatch(event[1])
                    win.record(event[1])
                }
            }
            if (win.playing && win.cursor === win.plan.length && !win.view.clock.activeCount) {
                win.record("end")
                win.playing = false
                return
            }
            const delta = win.playing && win.cursor < win.plan.length
                ? Math.min(16, win.plan[win.cursor][0] - win.ms) : 16
            win.ms += delta
            win.view.clock.advance(delta * 1000)
        }
    }
    Shortcut {
        sequence: "Escape"
        enabled: win.number === 8 && !!win.view
        autoRepeat: false
        onActivated: win.manual("Esc")
    }
    Shortcut {
        sequence: "Return"
        enabled: win.number === 3 && !!win.view
        autoRepeat: false
        onActivated: win.manual("Enter")
    }
    Row {
        id: toolbar
        x: 18; y: 18; spacing: 10
        ComboBox {
            id: picker
            objectName: "picker"
            width: 230
            model: win.names
            indicator: Text {
                anchors.right: parent.right
                anchors.rightMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                color: win.theme.ink
                text: picker.down ? "▴" : "▾"
            }
            onActivated: win.reset(false)
        }
        Button { id: replay; text: qsTr("Replay"); objectName: "play"; onClicked: win.reset(true) }
        Button { objectName: "reset"; text: qsTr("Reset"); onClicked: win.reset(false) }
        Button { text: qsTr("Export JSON"); objectName: "export"; onClicked: win.save() }
    }
    Flow {
        x: 18; y: 74; spacing: 6
        width: parent.width - 36
        Repeater {
            model: win.plan.map(e=>e[1]).filter((a,i,list)=>list.indexOf(a)===i)
            Button {
                required property string modelData
                text: modelData
                objectName: "act-" + text
                onPressed: win.playing = false
                onClicked: win.manual(text)
            }
        }
    }
    Rectangle {
        anchors.fill: stage
        color: win.theme.surface
        radius: 16
    }
    Loader {
        id: stage
        x: 18; y: 170
        width: parent.width - 36
        height: parent.height - 284 - comparison.height
        sourceComponent: board
    }
    Canvas {
        id: comparison
        objectName: "velocityComparison"
        anchors.top: stage.bottom
        x: stage.x
        width: stage.width
        height: win.number === 1 ? 128 : 0
        visible: height > 0
        Accessible.role: Accessible.Graphic
        Accessible.name: qsTr("Width velocity, preserved versus reset")
        onPaint: {
            if (!visible) return
            const ctx = getContext("2d")
            ctx.clearRect(0, 0, width, height)
            const history = win.trace
            const start = Math.max(0, history.length - 360)
            const end = Math.max(600, win.ms)
            let peak = 1
            for (let i = start; i < history.length; ++i) {
                const state = history[i].state
                peak = Math.max(peak, Math.abs(state.v), Math.abs(state.resetV))
            }
            ctx.strokeStyle = win.theme.outline
            ctx.lineWidth = 1
            ctx.beginPath()
            ctx.moveTo(0, 78)
            ctx.lineTo(width, 78)
            ctx.stroke()
            ctx.font = "14px sans-serif"
            for (const reset of [false, true]) {
                const color = reset ? win.theme.focus : win.theme.accent
                ctx.fillStyle = color
                ctx.fillText(reset ? qsTr("Reset") : qsTr("Preserve"), reset ? 136 : 0, 22)
                ctx.strokeStyle = color
                ctx.lineWidth = reset ? 2 : 3
                ctx.beginPath()
                let first = true
                for (let i = start; i < history.length; ++i) {
                    const point = history[i]
                    if (point.ms < end - 600) continue
                    const x = 2 + (width - 4) * (1 - (end - point.ms) / 600)
                    const y = 78 - (reset ? point.state.resetV : point.state.v) * 44 / peak
                    if (first) ctx.moveTo(x, y)
                    else ctx.lineTo(x, y)
                    first = false
                }
                ctx.stroke()
            }
            ctx.fillStyle = win.theme.secondary
            ctx.fillText("±" + Math.ceil(peak) + " px/s", width - 122, 22)
        }
    }
    Label {
        anchors.top: comparison.bottom
        anchors.topMargin: 14
        x: 18; width: parent.width - 36
        wrapMode: Text.Wrap
        textFormat: Text.PlainText
        text: (win.playing ? "▶ " : "") + win.ms + " ms  ·  " + (win.view?.summary ?? "")
              + (win.saved.length ? "\n" + win.saved : "")
    }
    Component {
        id: board
        Item {
            id: b
            property alias clock: host
            property string key: "A"
            property string result: ""
            property int calls: 0
            property int depth: 0
            property bool list: false
            property bool removed: false
            property bool off: false
            property bool hidden: false
            property bool injecting: false
            property var tickets: ({})
            property string operation: ""
            property var order: ["A","B","C"]
            readonly property real position: flight.sourceVisible ? 0 : fraction
            function projection(crop: rect): var {
                const item = flight.sourceVisible ? cells.itemAt(0) : flight.targetVisible ? target : null
                const r = item ? item.mapToItem(null, Qt.rect(0,0,item.width,item.height)) : flight.windowRect
                const m = flight.maskRect
                return {position, key:b.key, morphKey:flight.motionKey,
                    rect:[r.x-crop.x,r.y-crop.y,r.width,r.height],
                    mask:[m.x,m.y,m.width,m.height],
                    radius:flight.sourceVisible ? 16 : flight.targetVisible ? target.radius : flight.radii.x}
            }
            readonly property real fraction: flight.targetVisible ? 1 :
                (flight.windowRect.width - sourceWidth) / Math.max(1, target.width - sourceWidth)
            readonly property real sourceWidth: (width - 60) / 3
            property bool panelPair: false
            clip: panelPair
            property bool panelOpen: false
            function redirectPanel(): void {
                if (panelOpen) panelTarget.morphPath(Qt.rect(width,0,0,height),
                    Qt.rect(panelPair ? 0 : width * .55,0,panelPair ? width : width * .45,height),25)
            }
            onWidthChanged: redirectPanel()
            onHeightChanged: redirectPanel()
            property bool viewing: false
            readonly property string summary: "ID " + key + "  ·  " + (result || operation || "—")
                + "  ·  actions " + calls + "  ·  active " + host.activeCount
            function stateData(): var {
                return {key, result, calls, depth, list, removed, off, hidden, operation, order,
                        active:host.activeCount, position:drag.position, driven:drag.driven,
                        scroll:strip.contentX, target:flight.targetVisible, local:flight.fading,
                        rect: [flight.windowRect.x,flight.windowRect.y,flight.windowRect.width,flight.windowRect.height],
                        fraction, velocity:[flight.originVelocity.x,flight.originVelocity.y,
                            flight.sizeVelocity.x,flight.sizeVelocity.y],
                        panelX:panel.x, panelSpeed:panelTarget.snapshot.sizeVelocity?.x ?? 0,
                        selected:cells.itemAt(order.indexOf(key))?.motionKey ?? "",
                        cancelled:load.phase === MotionLoad.Cancelled,
                        resetX:control.snapshot.windowRect?.width ?? sourceWidth,
                        resetV:control.snapshot.sizeVelocity?.x ?? 0,
                        x:flight.windowRect.width, v:flight.sizeVelocity.x, menu:menu.targetKey, pending:load.pending,
                        width:win.width, panel:panel.width, visibleError:status.visible && operation === "Error"}
            }
            function dispatch(a: string): void {
                if (a === "Open" || a === "Close") {
                    const next = a === "Open"
                    if (win.number === 1 && next !== viewing) {
                        // Only the control discards momentum. Retain its own
                        // position, clock, endpoints and spatial frequency.
                        const from = Qt.rect(0, 0, control.snapshot.windowRect?.width ?? sourceWidth, 1)
                        control.cancel()
                        control.morphPath(from, Qt.rect(0,0,next ? target.width : sourceWidth,1),
                                          spatial.frequency)
                    }
                    viewing = next
                    depth = viewing ? 1 : 0
                    if (win.number === 12) ++calls
                } else if (["A","B","C"].includes(a)) {
                    key = a
                    if (win.number === 3) {
                        const card = cells.itemAt(order.indexOf(a))
                        menu.attach(a,card.mapToItem(b,Qt.rect(0,0,card.width,card.height)))
                        menu.expanded = true
                    } else {
                        result = ""
                        tickets[a] = load.begin(b,3000)
                    }
                } else if (a.startsWith("Reply ")) {
                    const id = a.slice(-1)
                    if (load.finish(tickets[id] ?? "",false)) result = id
                } else if (a === "Enter") {
                    menu.invoke(menu.beginCommand(),"choose")
                } else if (a === "Select B") key = "B"
                else if (a.endsWith("+ sort")) {
                    const before = flow.capture(strip.contentItem)
                    list = a.startsWith("List")
                    order = list ? ["B","C","A"] : ["C","A","B"]
                    flow.apply(before,flow.capture(strip.contentItem),Qt.rect(0,0,width,height))
                } else if (a === "Remove A") {
                    removed = true
                    order = ["B","C"]
                } else if (a === "Scroll") strip.contentX = width
                else if (a === "Narrow") win.width = 620
                else if (a === "Wide") win.width = 900
                else if (a === "Panel") { panelOpen = true; redirectPanel() }
                else if (a === "Request" && depth === 1) depth = 2
                else if (a === "Esc" && depth > 0) {
                    --depth
                    viewing = depth > 0
                } else if (a === "Load") {
                    result = ""
                    tickets.A = load.begin(b,3000)
                } else if (a === "Cancel") load.cancel()
                else if (a === "Grab" || a === "Move") {
                    injecting = true
                    host.pointer(drag,a === "Grab")
                    injecting = false
                } else if (a === "Lose grab") host.loseGrab(drag)
                else if (a === "Copy") operation = "Copy"
                else if (a === "Pause" && operation === "Copy") operation = "Pause"
                else if (a === "Hide") hidden = true
                else if (a === "Error") operation = "Error"
                else if (a === "Off") off = true
            }
            LabClock {
                id: host
                parent: win.contentItem
                anchors.fill: parent
                z: 2
                policy: b.off ? MotionPolicy.Off : win.systemReduced ? MotionPolicy.Reduced : MotionPolicy.Full
                Component.onCompleted: {
                    trackGroup(control)
                    track(spatial)
                    trackGroup(panelTarget)
                    track(dragChannel)
                }
                onFrameStatsChanged: if (!win.deterministic) win.record("frame")
            }
            MotionGroup { id: control }
            MotionValue { id: spatial; profile: MotionProfile.Spatial }
            MotionGroup { id: panelTarget }
            MotionScalar { id: dragChannel }
            MotionLoad { id: load }
            MotionReflow { id: flow; host: host }
            Flickable {
                id: strip
                anchors.fill: parent
                clip: true
                interactive: win.number === 6
                contentWidth: interactive ? width * 2 : width
                contentHeight: height
                Repeater {
                    id: cells
                    model: b.order
                    MotionReflowRow {
                        id: slot
                        required property string modelData
                        required property int index
                        flow: flow
                        generation: "1"
                        motionKey: modelData
                        x: b.list ? 18 : 18 + index * (b.width - 36) / 3
                        y: b.list ? 18 + index * 64 : 18
                        width: b.list ? b.width - 36 : (b.width - 60) / 3
                        height: b.list ? 54 : 86
                        Rectangle {
                            x: slot.frame.x - slot.x
                            y: slot.frame.y - slot.y
                            width: slot.frame.width
                            height: slot.frame.height
                            color: b.key === slot.modelData ? win.theme.accent : win.theme.field
                            radius: 16
                            visible: slot.modelData !== "A" || flight.sourceVisible
                            Text {
                                anchors.centerIn: parent
                                text: slot.modelData
                                font.pixelSize: 24
                                color: b.key === slot.modelData ? win.theme.onAccent : win.theme.ink
                            }
                            TapHandler {
                                onTapped: {
                                    if ([2,3].includes(win.number)) win.manual(slot.modelData)
                                    else if (win.number === 4) {
                                        win.playing = false
                                        b.key = slot.modelData
                                        win.record("Select " + b.key)
                                    } else if ([1,5,6,8,12].includes(win.number) && slot.modelData === "A") win.manual("Open")
                                }
                            }
                        }
                    }
                }
            }
            Rectangle {
                id: target
                width: parent.width - 60; height: parent.height - 60
                anchors.centerIn: parent
                radius: 22
                color: win.theme.accent
                visible: flight.targetVisible
                Text { anchors.centerIn: parent; text: "Preview A"; color: win.theme.onAccent }
            }
            MotionMorph {
                id: flight
                cornerProfile: Qt.point(16, target.radius)
                host: host
                sourceItem: b.removed || !cells.count ? null : cells.itemAt(0)
                targetItem: target
                motionKey: "A"
                surfaceColor: win.theme.accent
                expanded: b.viewing
            }
            Rectangle {
                visible: b.depth === 2
                anchors.centerIn: parent
                radius: 16
                width: 280; height: 110
                color: win.theme.field
                Label { anchors.centerIn: parent; text: qsTr("Allow access? · Esc") }
            }
            Label {
                visible: [2,9].includes(win.number)
                anchors.centerIn: parent
                font.pixelSize: 26
                text: load.pending ? "Loading…" : b.result ? "Preview " + b.result
                    : load.phase === MotionLoad.Cancelled ? "Cancelled" : ""
            }
            MotionBlob {
                id: menu
                anchors.fill: parent
                host: host
                anchor: Qt.rect(0,0,1,1)
                preferredEdge: Qt.BottomEdge
                onDismissRequested: expanded = false
                onCommandRequested: (key, command) => {
                    b.result = key
                    ++b.calls
                    expanded = false
                }
                contentItem: Button {
                    implicitWidth: 182; implicitHeight: 52
                    text: "Choose " + menu.targetKey
                    onClicked: win.manual("Enter")
                }
            }
            // The outgoing and incoming surfaces share the same moving edge.
            Rectangle {
                visible: b.panelPair
                width: b.width
                height: b.height
                x: panel.x - width
                color: win.theme.field
                Label { anchors.centerIn: parent; text: "A"; color: win.theme.ink }
            }
            Rectangle {
                id: panel
                x: panelTarget.snapshot.windowRect?.x ?? (b.panelPair ? b.width : 0)
                width: b.panelPair ? b.width : panelTarget.snapshot.windowRect?.width ?? 0
                height: parent.height
                color: b.panelPair ? win.theme.accent : win.theme.field
                clip: true
                radius: b.panelPair ? 0 : 16
                Label {
                    anchors.centerIn: parent
                    text: b.panelPair ? "B" : "Panel · " + Math.round(panel.width)
                    color: b.panelPair ? win.theme.onAccent : win.theme.ink
                }
            }
            MotionDragArea {
                id: drag
                objectName: "handle"
                visible: win.number === 10
                width: parent.width - 60; height: 48
                anchors.centerIn: parent
                channel: dragChannel
                travel: width - height
                selected: false
                onMoved: if (driven && !b.injecting) win.playing = false
                onProposed: ++b.calls
                Shortcut {
                    sequence: "Escape"
                    enabled: drag.driven
                    onActivated: win.manual("Lose grab")
                }
                Rectangle { anchors.fill: parent; color: win.theme.field; radius: 24 }
                Rectangle { x: drag.position * drag.travel; width: 48; height: 48; radius: 24; color: win.theme.accent }
            }
            MotionProgress {
                id: status
                anchors.centerIn: parent
                width: parent.width - 60
                visible: b.operation.length && (!b.hidden || b.operation === "Error")
                phase: b.operation === "Error" ? MotionProgress.Failed : MotionProgress.Working
                description: b.operation === "Error" ? "Copy · Disk full" : b.operation
                confirmed: 35; total: 100
                trackColor: win.theme.field
                fillColor: win.theme.accent
                textColor: win.theme.ink
            }
            Button {
                objectName: "showCopy"
                visible: b.hidden && b.operation.length
                anchors.bottom: parent.bottom
                anchors.horizontalCenter: parent.horizontalCenter
                text: qsTr("Show copy")
                onClicked: { win.playing = false; b.hidden = false; win.record("Show") }
            }
        }
    }
}
