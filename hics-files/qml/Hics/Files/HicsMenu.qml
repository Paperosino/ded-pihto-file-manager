pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import Hics.Blobs

// HICS-styled menu for the file manager.
//
// The menu plate is a blob membrane (HicsBlob) so it follows the same SDF surface
// language as the rest of the shell; the item list stays a real `Menu` so keyboard
// navigation, `MenuSeparator` and Accessible roles keep working unchanged.
//
// Motion: opening uses passport M03 (FastEffects opacity + a short spatial grow from
// the anchor), closing uses M03 effects only. Under reduced motion the duration is 0
// and the menu appears at its final geometry (VIS-171/174/181): the semantic state and
// focus never wait for the animation.
Menu {
    id: control

    // Popup chrome: the plate grows from the pointer/target corner.
    transformOrigin: Item.TopLeft

    enter: Transition {
        ParallelAnimation {
            NumberAnimation {
                property: "opacity"
                from: 0.0
                to: 1.0
                duration: Motion.popupEffectsDuration
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Motion.popupEffectsCurve
            }
            NumberAnimation {
                property: "scale"
                from: Motion.reduced ? 1.0 : 0.96
                to: 1.0
                duration: Motion.popupSpatialDuration
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Motion.popupSpatialCurve
            }
        }
    }
    exit: Transition {
        // Closing never waits for the spatial part: only the fade (VIS-172).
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
            id: plate
            anchors.fill: parent
            color: Theme.surfaceContainerHigh
            // A menu plate is a single shape: no fillet is needed between children.
            smoothing: Theme.reducedMotion ? 6 : 16
            shadowSize: 16
            shadowOffset: 4
            membraneOpacity: control.opacity
        }
        BlobShape {
            group: plate.group
            anchors.fill: parent
            radius: Theme.blobLargeRadius
        }
        Rectangle {
            anchors.fill: parent
            radius: Theme.blobLargeRadius
            color: "transparent"
            border.width: 1
            border.color: Theme.outlineVariant
        }
    }
}