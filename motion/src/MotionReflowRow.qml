pragma ComponentBehavior: Bound
import QtQuick
import Hics.Motion 1.0

// The view owns the slot. Apply frame to its interactive child, never the slot.
Item {
    id: row
    required property MotionReflow flow
    required property string motionKey
    required property string generation
    readonly property bool pooled: recycling.parked
    readonly property rect logicalRect: Qt.rect(x, y, width, height)
    readonly property rect frame: pooled || !flow ? logicalRect
        : flow.geometry(motionKey, generation, logicalRect)

    QtObject {
        id: recycling
        property bool parked: false
        function park(): void {
            parked = true
            row.flow?.release(row.motionKey, row.generation)
        }
    }
    Component.onDestruction: if (!pooled) flow?.release(motionKey, generation)
    ListView.onPooled: recycling.park()
    ListView.onReused: recycling.parked = false
    GridView.onPooled: recycling.park()
    GridView.onReused: recycling.parked = false
}
