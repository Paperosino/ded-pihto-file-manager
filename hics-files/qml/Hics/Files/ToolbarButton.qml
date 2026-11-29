pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
Button {
    id: control
    property string symbol: ""
    property bool compact: false
    property bool wrapText: false
    property color contentColor: Theme.mOnSurface
    ToolTip.visible: hovered && compact
    ToolTip.text: text
    ToolTip.delay: 700
    implicitHeight: wrapText ? Math.max(Theme.rowHeights[3], contentItem.implicitHeight + topPadding + bottomPadding) : 40
    horizontalPadding: Theme.medium
    focusPolicy: Qt.StrongFocus
    Accessible.name: text
    contentItem: RowLayout {
        spacing: Theme.small
        MaterialIcon { visible: control.symbol.length > 0; symbol: control.symbol; color: control.contentColor; opacity: control.enabled ? 1 : 0.38 }
        Text {
            visible: !control.compact
            text: control.text
            font: control.font
            color: control.contentColor
            opacity: control.enabled ? 1 : 0.38
            textFormat: Text.PlainText
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            wrapMode: control.wrapText ? Text.Wrap : Text.NoWrap
        }
    }
    background: Rectangle {
        color: control.checked ? Theme.primaryContainer : "transparent"
        radius: control.down ? Theme.radiusSmall : control.checked ? Theme.radiusMedium : Theme.radiusLarge
        border.width: control.activeFocus ? 2 : 0
        border.color: Theme.primary
        Rectangle {
            anchors.fill: parent
            radius: parent.radius
            color: control.contentColor
            opacity: !control.enabled ? 0 : control.down ? 0.1 : control.hovered ? 0.08 : 0
            Behavior on opacity {
                enabled: Motion.effectsEnabled
                NumberAnimation { duration: Motion.hoverDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.hoverCurve }
            }
        }
        Behavior on radius {
            enabled: Motion.effectsEnabled
            NumberAnimation { duration: Motion.pressDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.pressCurve }
        }
    }
}
