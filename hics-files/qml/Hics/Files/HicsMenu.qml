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

    // Replacing a style background removes its implicit size. Measure menu items
    // explicitly so the membrane cannot collapse to a two-pixel, invisible menu.
    implicitWidth: {
        let widest = Theme.space2XL * 8
        for (let index = 0; index < count; ++index) {
            const item = itemAt(index)
            if (item) widest = Math.max(widest, item.implicitWidth + leftPadding + rightPadding)
        }
        const overlay = Overlay.overlay
        return Math.min(widest, overlay ? Math.max(0, overlay.width - Theme.spaceL) : widest)
    }
    padding: Theme.spaceM
    font.family: Theme.fontFamily
    palette.window: Theme.surfaceContainerHigh
    palette.windowText: Theme.mOnSurface
    palette.text: Theme.mOnSurface
    palette.highlight: Theme.primaryContainer
    palette.highlightedText: Theme.mOnPrimaryContainer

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
            visible: plate.shaderAvailable
            group: plate.group
            anchors.fill: parent
            radius: Theme.blobLargeRadius
        }
        Rectangle {
            objectName: "menuRoundedFallback"
            anchors.fill: parent
            visible: !plate.shaderAvailable
            radius: Theme.blobLargeRadius
            color: Theme.surfaceContainerHigh
            antialiasing: true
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