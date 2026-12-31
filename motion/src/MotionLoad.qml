pragma ComponentBehavior: Bound
import QtQuick
import Hics.Motion 1.0

QtObject {
    enum Phase { Idle, Loading, Slow, Ready, Empty, Failed, Cancelled }
    readonly property int phase: stateData.phase
    readonly property bool pending: phase === MotionLoad.Loading || phase === MotionLoad.Slow

    readonly property QtObject storage: QtObject {
        id: stateData
        property int phase: MotionLoad.Idle
        readonly property MotionReply reply: MotionReply {
            onDue: stateData.phase = MotionLoad.Slow
            onInvalidated: stateData.phase = MotionLoad.Cancelled
        }
    }

    function begin(recipient: Item, slowAfterMs: int): string {
        const ticket = stateData.reply.begin(recipient)
        if (!stateData.reply.defer(ticket, slowAfterMs)) {
            stateData.reply.cancel()
            stateData.phase = MotionLoad.Failed
            return ""
        }
        stateData.phase = MotionLoad.Loading
        return ticket
    }

    function finish(ticket: string, empty: bool): bool {
        if (!stateData.reply.accept(ticket))
            return false
        stateData.phase = empty ? MotionLoad.Empty : MotionLoad.Ready
        return true
    }

    function fail(ticket: string): bool {
        if (!stateData.reply.accept(ticket))
            return false
        stateData.phase = MotionLoad.Failed
        return true
    }

    function cancel(): void {
        if (pending) {
            stateData.reply.cancel()
            stateData.phase = MotionLoad.Cancelled
        }
    }
}
