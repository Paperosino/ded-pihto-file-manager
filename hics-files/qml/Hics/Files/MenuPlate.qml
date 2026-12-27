pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import Hics.Files 1.0

Rectangle {
    id: rowBackground
    required property MenuItem control
    property bool firstChoice: false
    property bool lastChoice: false
    color: control.checked ? Theme.tertiaryContainer : "transparent"
    radius: control.down ? Theme.radiusSmall : control.checked ? Theme.radiusMedium : Theme.radiusXS
    topLeftRadius: control.down ? Theme.radiusSmall : rowBackground.firstChoice || control.checked
                                  ? Theme.radiusMedium : Theme.radiusXS
    topRightRadius: topLeftRadius
    bottomLeftRadius: control.down ? Theme.radiusSmall : rowBackground.lastChoice
                                     || control.checked ? Theme.radiusMedium : Theme.radiusXS
    bottomRightRadius: bottomLeftRadius
    // Keep the plate geometry available for native menu positioning while
    // hidden. Hover and focus layers are only needed while a row is showing.
    Loader {
        anchors.fill: parent
        active: rowBackground.visible
        sourceComponent: Item {
            Rectangle {
                objectName: "menuItemStateLayer"
                anchors.fill: parent
                radius: rowBackground.radius
                topLeftRadius: rowBackground.topLeftRadius
                topRightRadius: rowBackground.topRightRadius
                bottomLeftRadius: rowBackground.bottomLeftRadius
                bottomRightRadius: rowBackground.bottomRightRadius
                color: control.checked ? Theme.onTertiaryContainer : Theme.onSurface
                opacity: !control.enabled ? 0 : control.down ? 0.1 : control.highlighted
                                                               || control.hovered ? 0.08 : 0
                Behavior on opacity {
                    enabled: Motion.effectsEnabled
                    NumberAnimation {
                        duration: Motion.hoverDuration
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Motion.hoverCurve
                    }
                }
            }
            // An inset ring has the same surface on both sides of its stroke; the
            // selected foreground keeps its contrast against the tertiary fill.
            Rectangle {
                anchors.fill: parent
                anchors.margins: Theme.spaceXS
                radius: Math.max(0, rowBackground.radius - Theme.spaceXS)
                topLeftRadius: Math.max(0, rowBackground.topLeftRadius - Theme.spaceXS)
                topRightRadius: Math.max(0, rowBackground.topRightRadius - Theme.spaceXS)
                bottomLeftRadius: Math.max(0, rowBackground.bottomLeftRadius - Theme.spaceXS)
                bottomRightRadius: Math.max(0, rowBackground.bottomRightRadius - Theme.spaceXS)
                color: "transparent"
                visible: control.enabled && control.activeFocus
                border.width: Theme.focusStrokeWidth
                border.color: control.checked ? Theme.onTertiaryContainer : Theme.focusRingColor
            }
        }
    }
    Behavior on topLeftRadius {
        enabled: Motion.effectsEnabled
        NumberAnimation {
            duration: Motion.pressDuration
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Motion.pressCurve
        }
    }
    Behavior on bottomLeftRadius {
        enabled: Motion.effectsEnabled
        NumberAnimation {
            duration: Motion.pressDuration
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Motion.pressCurve
        }
    }
    Behavior on radius {
        enabled: Motion.effectsEnabled
        NumberAnimation {
            duration: Motion.pressDuration
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Motion.pressCurve
        }
    }
}
