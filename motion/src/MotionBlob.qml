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
    readonly property int actualEdge: layout.edge
    readonly property rect bodyRect: layout.body
    readonly property rect attachmentRect: layout.join
    readonly property var layout: surface.place(anchor, availableRect, preferredEdge, gap,
        joinRadius, cornerRadius, contentItem?.implicitWidth ?? 0, contentItem?.implicitHeight ?? 0)

    visible: expanded && bodyRect.width > 0 && bodyRect.height > 0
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
        placement: blob.layout
        color: blob.surfaceColor
    }
    Item {
        id: slot
        x: blob.bodyRect.x; y: blob.bodyRect.y
        width: blob.bodyRect.width; height: blob.bodyRect.height
        clip: true
        children: [blob.contentItem]
    }
}
