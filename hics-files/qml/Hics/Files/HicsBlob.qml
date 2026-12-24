pragma ComponentBehavior: Bound
import QtQuick
import Hics.Blobs
import Hics.Files 1.0

// HICS "blob": one continuous SDF membrane merging several rounded surfaces.
//
// Usage: declare the real items (buttons, plates) as children, give each a
// `BlobShape { anchors.fill; group: group; radius: ... }` sibling, and put this
// component behind them. Hit testing stays with the real items — the membrane only
// paints (VIS-187). Keep one group per authored cluster and no more than
// `Theme.blobMaxShapes` shapes (VIS-186).
Item {
    id: root

    property color color: Theme.surfaceContainerHigh
    property color shadowColor: Theme.blobShadow
    property real shadowSize: 12
    property real shadowOffset: 3
    property real smoothing: Theme.reducedMotion ? 8 : Theme.blobSmoothing
    property bool cornerFill: true
    /// Fade of the whole membrane; bounded 0..1 (VIS-173).
    property real membraneOpacity: 1.0
    readonly property real fade: Math.max(0, Math.min(1, membraneOpacity))

    readonly property BlobGroup group: blobGroup
    readonly property alias shapeCount: blobGroup.activeShapeCount
    /// True when the running renderer can execute the SDF shader. Without it (software
    /// rasterizer) BlobShape paints a plain rounded rectangle instead (VIS-188).
    readonly property bool shaderAvailable: typeof hicsBlobShaders !== "undefined"
                                            && hicsBlobShaders

    BlobGroup {
        id: blobGroup
        smoothing: root.smoothing
        color: Qt.alpha(root.color, root.color.a * root.fade)
        cornerFill: root.cornerFill
        shadowColor: Qt.alpha(root.shadowColor, root.shadowColor.a * root.fade)
        shadowSize: root.shadowSize
        shadowOffset: root.shadowOffset
    }
}
