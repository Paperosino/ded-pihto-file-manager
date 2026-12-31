import QtQuick
import Hics.Motion 1.0

Item {
    id: blob
    required property rect anchor
    property int preferredEdge: Qt.BottomEdge
    property rect availableRect: Qt.rect(0, 0, width, height)
    property real gap: 0
    property real joinRadius: 12
    property real cornerRadius: 18
    property color surfaceColor: "#29252e"
    property color shadowColor: "#50000000"
    property real shadowRadius: 10
    required property Item contentItem
    property bool expanded: false
    property MotionHost host: null
    property real revealStep: 0
    property real revealProgress: phase.owner && phase.owner === host ? phase.value : expanded ? 1 : 0
    readonly property real progress: isFinite(revealProgress) ? Math.min(1, Math.max(0, revealProgress)) : 0
    readonly property bool running: phase.running
    readonly property var frame: surface.reveal(layout, progress)
    readonly property rect exposedBody: frame.body ?? Qt.rect(0, 0, 0, 0)
    readonly property bool vertical: actualEdge === Qt.TopEdge || actualEdge === Qt.BottomEdge
    readonly property real maskLength: {
        const extent = vertical ? bodyRect.height : bodyRect.width
        if (progress === 1)
            return extent
        const safe = (vertical ? exposedBody.height : exposedBody.width) - (frame.corner ?? 0)
        const length = Math.max(0, Math.min(progress * extent, safe))
        return revealStep > 0 && isFinite(revealStep) ? Math.floor(length / revealStep) * revealStep : length
    }
    readonly property int actualEdge: layout.edge
    readonly property rect bodyRect: layout.body
    readonly property rect attachmentRect: layout.join
    readonly property var layout: surface.place(anchor, availableRect, preferredEdge, gap,
        joinRadius, cornerRadius, contentItem?.implicitWidth ?? 0, contentItem?.implicitHeight ?? 0)

    MotionValue {
        id: phase
        property MotionHost owner: null
        profile: MotionProfile.Compact
        Component.onCompleted: {
            if (blob.host && blob.host.track(phase)) {
                owner = blob.host
                snap(blob.expanded ? 1 : 0)
            }
        }
    }
    onExpandedChanged: if (phase.owner) phase.retarget(expanded ? 1 : 0)
    visible: progress > 0 && bodyRect.width > 0 && bodyRect.height > 0
    enabled: expanded
    MotionBlobSurface {
        id: surface
        readonly property real margin: isFinite(blob.shadowRadius) ? Math.min(64, Math.max(0, blob.shadowRadius)) : 0
        readonly property rect bounds: blob.layout.bounds ?? blob.layout.box
        // Integral texture extents at quarter-step device scales.
        function start(value: real): real { return Math.floor((value - margin) / 4) * 4 }
        function end(value: real): real { return Math.ceil((value + margin) / 4) * 4 }
        readonly property rect box: Qt.rect(start(bounds.x), start(bounds.y),
            end(bounds.x + bounds.width) - start(bounds.x),
            end(bounds.y + bounds.height) - start(bounds.y))
        shadowColor: blob.shadowColor
        shadowRadius: margin
        x: box.x; y: box.y
        width: box.width; height: box.height
        placement: blob.frame
        color: blob.surfaceColor
    }
    Item {
        id: mask
        x: blob.actualEdge === Qt.LeftEdge ? blob.bodyRect.right - width : blob.bodyRect.x
        y: blob.actualEdge === Qt.TopEdge ? blob.bodyRect.bottom - height : blob.bodyRect.y
        width: blob.vertical ? blob.bodyRect.width : blob.maskLength
        height: blob.vertical ? blob.maskLength : blob.bodyRect.height
        clip: true
        Item {
            id: slot
            x: blob.bodyRect.x - mask.x
            y: blob.bodyRect.y - mask.y
            width: blob.bodyRect.width
            height: blob.bodyRect.height
            children: [blob.contentItem]
        }
    }
}
