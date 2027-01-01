pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import Hics.Files 1.0

ToolTip {
    id: tip
    // Anchor to the whole row, even for a cell-specific value.
    property Item avoid: parent
    property bool limitLines: true
    readonly property real anchorTop: avoid && avoid.Window.window ? avoid.mapToItem(null, 0, 0).y :
                                                                     0
    readonly property real localTop: parent && avoid ? avoid.mapToItem(parent, 0, 0).y : 0
    popupType: Popup.Item
    y: localTop + (anchorTop >= height + 2 * margins ? -height - margins : (avoid ? avoid.height :
                                                                                    0) + margins)
    delay: 600
    padding: Theme.padM
    margins: Theme.small
    width: Math.min(implicitWidth, 480, parent && parent.Window.window ? Math.max(0,
                                                                                  parent.Window.window.width
                                                                                  - 2 * margins) :
                                                                         480)
    font.family: Theme.fontFamily
    font.pointSize: Theme.bodySmallPointSize
    contentItem: Text {
        text: tip.text
        font: tip.font
        color: Theme.onSurface
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
        maximumLineCount: tip.limitLines ? 8 : undefined
        elide: Text.ElideRight
    }
    background: Rectangle {
        color: Theme.surfaceContainerHighest
        border.color: Theme.outlineVariant
        border.width: 1
        radius: Theme.radiusMedium
    }
    enter: Transition {
        NumberAnimation {
            property: "opacity"
            from: 0
            to: 1
            duration: Motion.popupEffectsDuration
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Motion.popupEffectsCurve
        }
    }
    exit: Transition {
        NumberAnimation {
            property: "opacity"
            from: 1
            to: 0
            duration: Motion.popupEffectsDuration
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Motion.popupEffectsCurve
        }
    }
}
