pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import Hics.Blobs
import Hics.Files 1.0

// Popup that shares one blob membrane with the control that opened it.
//
// HICS `BlobPopup.qml`: the anchor button and the opened surface belong to the same
// SDF group, so the plate appears to grow out of the button. The anchor stays
// interactive; the plate only receives input through its own content.
//
// Motion contract (VIS-171/174/175/181):
//  * open  -> FastEffects opacity + FastSpatial growth from the current state;
//  * close -> FastEffects opacity;
//  * retargeting while animating continues from the visible value, last request wins;
//  * reduced motion jumps straight to the final state, no running animation stays.
Popup {
    id: root

    /// The control the plate grows from. Its scene rect is merged into the membrane.
    property Item anchorItem: null
    /// Corner radius of the plate and of the anchor island.
    property real plateRadius: Theme.blobLargeRadius
    /// Gap between the anchor and the plate (the membrane bridges it).
    property real anchorGap: Theme.spaceS
    /// Plate colour; the membrane uses the same colour for the anchor island.
    property color plateColor: Theme.surfaceContainerHigh
    /// Optional fixed width; 0 means content width.
    property real plateWidth: 0
    /// Optional fixed height; 0 means content height.
    property real plateHeight: 0

    readonly property real targetX: anchorItem ? anchorItem.mapToItem(null, 0, 0).x : x
    readonly property real targetY: anchorItem ? anchorItem.mapToItem(null, 0, anchorItem.height
                                                                      + anchorGap).y : y
    readonly property real targetWidth: plateWidth > 0 ? plateWidth : Math.max(implicitContentWidth
                                                                               + leftPadding
                                                                               + rightPadding,
                                                                               anchorItem
                                                                               ? anchorItem.width :
                                                                                 0)
    readonly property real targetHeight: plateHeight > 0 ? plateHeight : implicitContentHeight
                                                           + topPadding + bottomPadding

    parent: Overlay.overlay
    x: targetX
    y: targetY
    width: targetWidth
    height: targetHeight
    padding: Theme.spaceM
    modal: false
    focus: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    transformOrigin: anchorItem ? Item.TopLeft : Item.Center
    scale: 1.0
    enter: Transition {
        ParallelAnimation {
            NumberAnimation {
                property: "scale"
                from: Theme.reducedMotion ? 1.0 : 0.92
                to: 1.0
                duration: Motion.popupSpatialDuration
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Motion.popupSpatialCurve
            }
            NumberAnimation {
                property: "opacity"
                from: Theme.reducedMotion ? 1.0 : 0.0
                to: 1.0
                duration: Motion.popupEffectsDuration
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Motion.popupEffectsCurve
            }
        }
    }
    exit: Transition {
        NumberAnimation {
            property: "opacity"
            from: 1.0
            to: 0.0
            duration: Motion.popupEffectsDuration
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Motion.popupEffectsCurve
        }
    }

    background: Item {
        HicsBlob {
            id: membrane
            anchors.fill: parent
            color: root.plateColor
            smoothing: Theme.reducedMotion ? 8 : Theme.blobSmoothing
            membraneOpacity: root.opacity
            shadowSize: root.opened ? 18 : 0
        }
        // The plate itself.
        BlobShape {
            group: membrane.group
            anchors.fill: parent
            radius: root.plateRadius
        }
        // The anchor island: same colour, merged through the fillet. Positioned in
        // scene space relative to the plate, so it moves with the popup chrome.
        BlobShape {
            id: anchorShape
            group: membrane.group
            visible: root.anchorItem !== null && root.anchorItem.visible
            readonly property point anchorTopLeft: root.anchorItem ? root.anchorItem.mapToItem(
                                                                         root.contentItem, 0, 0) :
                                                                     Qt.point(0, 0)
            x: anchorTopLeft.x - root.leftPadding
            y: anchorTopLeft.y - root.topPadding
            width: root.anchorItem ? root.anchorItem.width : 0
            height: root.anchorItem ? root.anchorItem.height : 0
            radius: root.anchorItem ? Math.min(root.anchorItem.height / 2, Theme.radiusAnchor) : 0
            // The popup background item is clipped to the popup; widen the island so a
            // sibling anchor placed outside the plate still contributes its rectangle.
            clip: false
        }
    }
}
