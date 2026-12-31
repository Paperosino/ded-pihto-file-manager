pragma ComponentBehavior: Bound
import QtQuick
import Hics.Motion 1.0

// A local visual cue only. The application owns the transaction and its data.
Item {
    id: transfer
    required property MotionHost host
    required property color accent
    readonly property bool running: phase.running
    readonly property string activeKey: running ? local.key : ""
    readonly property bool incoming: local.incoming
    readonly property rect localRect: local.box
    QtObject {
        id: local
        property MotionHost owner
        property string key
        property string lastArrival
        property bool incoming
        property rect box
    }
    MotionValue { id: phase; profile: MotionProfile.Spatial }
    Component.onCompleted: {
        if (host && host.track(phase))
            local.owner = host
    }
    onHostChanged: if (local.owner && host !== local.owner) stop()
    function stop(): void {
        if (phase.running)
            phase.snap(1)
    }
    Connections {
        target: transfer.host
        function onSnapshotsAllowedChanged(): void {
            if (!transfer.host?.snapshotsAllowed)
                transfer.stop()
        }
        function onAttachedChanged(): void {
            if (!transfer.host?.attached)
                transfer.stop()
        }
    }
    Connections {
        target: transfer.host?.Window.window ?? null
        function onVisibleChanged(): void {
            if (!transfer.host?.Window.window?.visible)
                transfer.stop()
        }
    }
    function play(item: Item, key: string, entering: bool): void {
        stop()
        if (!host || host !== local.owner || !host.attached || !host.snapshotsAllowed
            || !item || !item.visible || !host.Window.window?.visible
            || item.Window.window !== host.Window.window)
            return
        const rect = item.mapToItem(host.visualLayer, Qt.rect(0, 0, item.width, item.height))
        if (!(rect.width > 0 && rect.height > 0 && isFinite(rect.x) && isFinite(rect.y)
              && isFinite(rect.width) && isFinite(rect.height)))
            return
        local.box = rect
        local.key = key
        local.incoming = entering
        phase.snap(0)
        phase.retarget(1)
    }
    function depart(item: Item, key: string, transaction: string): var {
        if (!key.length || !transaction.length)
            return null
        play(item, key, false)
        return {key: key, transaction: transaction}
    }
    function arrive(item: Item, key: string, transaction: string, receipt: var): bool {
        if (!receipt || !key.length || !transaction.length || receipt.key !== key
            || receipt.transaction !== transaction || local.lastArrival === transaction)
            return false
        local.lastArrival = transaction
        play(item, key, true)
        return true
    }
    Rectangle {
        parent: transfer.host?.visualLayer ?? null
        visible: phase.running && transfer.host === local.owner && !!transfer.host?.snapshotsAllowed
        enabled: false
        Accessible.ignored: true
        color: "transparent"
        border.color: transfer.accent
        border.width: 2
        radius: Math.min(8, height/2)
        x: local.box.x
        y: local.box.y
        width: local.box.width
        height: local.box.height
        scale: local.incoming ? 0.88 + 0.12 * phase.value : 1 - 0.12 * phase.value
        opacity: 1 - phase.value
    }
}
