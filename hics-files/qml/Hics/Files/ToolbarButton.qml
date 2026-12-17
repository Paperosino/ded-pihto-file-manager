pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
Button {
    id: control
    property string symbol: ""
    property string trailingSymbol: ""
    property string toolTipText: text
    property bool destructive: false
    // A focused destructive button still requires deliberate Space or a pointer click.
    Keys.onPressed: event => {
        if (destructive && (event.key === Qt.Key_Enter || event.key === Qt.Key_Return))
            event.accepted = true
    }
    Keys.onReleased: event => {
        if (destructive && (event.key === Qt.Key_Enter || event.key === Qt.Key_Return))
            event.accepted = true
    }
    property bool compact: false
    property bool wrapText: false
    property int textAlignment: Text.AlignHCenter
    property color contentColor: checked ? Theme.onPrimaryContainer : Theme.onSurface
    ToolTip {
        id: toolTip
        objectName: "toolbarToolTip"
        parent: control
        popupType: Popup.Item
        visible: control.hovered && control.compact
        text: control.toolTipText
        delay: 700
        width: Math.min(implicitWidth, control.Window.window
            ? Math.max(0, control.Window.window.width - 2 * margins) : implicitWidth)
        padding: Theme.padM
        margins: Theme.small
        font.family: Theme.fontFamily
        font.pointSize: Theme.bodySmallPointSize
        contentItem: Text {
            text: toolTip.text
            font: toolTip.font
            color: Theme.inverseOnSurface
            textFormat: Text.PlainText
            wrapMode: Text.Wrap
        }
        background: Rectangle {
            color: Theme.inverseSurface
            radius: Theme.radiusMedium
        }
    }
    implicitHeight: wrapText ? Math.max(Theme.rowHeights[3], contentItem.implicitHeight + topPadding + bottomPadding) : 40
    horizontalPadding: Theme.medium
    focusPolicy: Qt.StrongFocus
    Accessible.name: text
    contentItem: RowLayout {
        spacing: Theme.small
        MaterialIcon { visible: control.symbol.length > 0; symbol: control.symbol; color: control.contentColor; opacity: control.enabled ? 1 : 0.38 }
        Text {
            visible: !control.compact || !control.symbol.length
            text: control.text
            font: control.font
            color: control.contentColor
            opacity: control.enabled ? 1 : 0.38
            textFormat: Text.PlainText
            horizontalAlignment: control.textAlignment
            verticalAlignment: Text.AlignVCenter
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            wrapMode: control.wrapText ? Text.Wrap : Text.NoWrap
        }
        MaterialIcon {
            visible: control.trailingSymbol.length > 0
            symbol: control.trailingSymbol
            color: control.contentColor
            opacity: control.enabled ? 1 : 0.38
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
