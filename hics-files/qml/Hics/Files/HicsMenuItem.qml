pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

// Native menu activation, dismissal and keyboard traversal with the HICS choice
// surface (shell/components/controls/Menu.qml). A choice remains one menu entry,
// rather than a nested button with a second focus/activation path.
MenuItem {
    id: control
    property string actionId: ""
    property var commands: ({})
    readonly property var command: commands[actionId] || null
    readonly property string shortcutLabel: command && command.keys.length ? command.keys[0] : ""
    readonly property string disabledReason: enabled ? "" : (command && command.reason || qsTr("Action unavailable in the current state"))
    Accessible.description: disabledReason || shortcutLabel
    property string searchKeywords: ""

    property string symbol: ""
    property bool choice: false
    property bool firstChoice: false
    property bool lastChoice: false
    readonly property color foreground: !enabled ? Qt.alpha(Theme.onSurface, 0.72)
        : checked ? Theme.onTertiaryContainer : Theme.onSurface

    autoExclusive: choice
    indicator: null
    arrow: MaterialIcon {
        visible: control.subMenu !== null
        symbol: control.mirrored ? "chevron_left" : "chevron_right"
        color: control.foreground
        font.pixelSize: Theme.iconSizes[1]
        x: control.mirrored ? control.horizontalPadding : control.width - width - control.horizontalPadding
        y: (control.height - height) / 2
    }
    rightPadding: horizontalPadding + (subMenu && !mirrored ? Theme.iconSizes[1] + spacing : 0)
    leftPadding: horizontalPadding + (subMenu && mirrored ? Theme.iconSizes[1] + spacing : 0)
    hoverEnabled: true
    padding: Theme.padM
    horizontalPadding: Theme.padL
    spacing: Theme.spaceM
    font.family: Theme.fontFamily
    font.pointSize: Theme.menuTextPointSize
    font.variableAxes: ({ "opsz": Theme.menuTextPointSize })
    implicitWidth: labelMetrics.advanceWidth + horizontalPadding * 2
        + Theme.iconSizes[1] * 2 + spacing * 2 + (shortcutLabel ? keys.width + spacing : 0)
    implicitHeight: Math.max(Theme.touchTargetSize, Theme.space4XL, contentItem.implicitHeight + topPadding + bottomPadding)
    Accessible.role: choice ? Accessible.RadioButton : Accessible.MenuItem
    Accessible.name: text
    Accessible.checkable: checkable
    Accessible.checked: checked

    TextMetrics { id: labelMetrics; text: control.text; font: control.font }

    contentItem: RowLayout {
        spacing: control.spacing
        MaterialIcon {
            symbol: control.symbol
            Layout.preferredWidth: Theme.iconSizes[1]
            Layout.preferredHeight: Theme.iconSizes[1]
            font.pixelSize: Theme.iconSizes[1]
            color: !control.enabled || control.checked ? control.foreground : Theme.onSurfaceVariant
        }
        Text {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            text: control.text
            font: control.font
            color: control.foreground
            textFormat: Text.PlainText
            wrapMode: Text.WrapAtWordBoundaryOrAnywhere
            verticalAlignment: Text.AlignVCenter
        }
        Text {
            id: keys
            visible: text.length > 0
            text: control.shortcutLabel
            textFormat: Text.PlainText
            font: control.font
            color: control.foreground
        }
        MaterialIcon {
            visible: !control.subMenu && !control.shortcutLabel
            symbol: "check"
            Layout.preferredWidth: Theme.iconSizes[1]
            Layout.preferredHeight: Theme.iconSizes[1]
            font.pixelSize: Theme.iconSizes[1]
            color: control.foreground
            opacity: control.checked ? 1 : 0
        }
    }

    background: Rectangle {
        id: rowBackground
        color: control.checked ? Theme.tertiaryContainer : "transparent"
        radius: control.down ? Theme.radiusSmall : control.checked ? Theme.radiusMedium : Theme.radiusXS
        topLeftRadius: control.down ? Theme.radiusSmall
            : control.firstChoice || control.checked ? Theme.radiusMedium : Theme.radiusXS
        topRightRadius: topLeftRadius
        bottomLeftRadius: control.down ? Theme.radiusSmall
            : control.lastChoice || control.checked ? Theme.radiusMedium : Theme.radiusXS
        bottomRightRadius: bottomLeftRadius
        Rectangle {
            objectName: "menuItemStateLayer"
            anchors.fill: parent
            radius: parent.radius
            topLeftRadius: rowBackground.topLeftRadius
            topRightRadius: rowBackground.topRightRadius
            bottomLeftRadius: rowBackground.bottomLeftRadius
            bottomRightRadius: rowBackground.bottomRightRadius
            color: control.checked ? Theme.onTertiaryContainer : Theme.onSurface
            opacity: !control.enabled ? 0 : control.down ? 0.1 : control.highlighted || control.hovered ? 0.08 : 0
            Behavior on opacity {
                enabled: Motion.effectsEnabled
                NumberAnimation { duration: Motion.hoverDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.hoverCurve }
            }
        }
        // An inset ring has the same surface on both sides of its stroke; the
        // selected foreground keeps its contrast against the tertiary fill.
        Rectangle {
            anchors.fill: parent
            anchors.margins: Theme.spaceXS
            radius: Math.max(0, parent.radius - Theme.spaceXS)
            topLeftRadius: Math.max(0, rowBackground.topLeftRadius - Theme.spaceXS)
            topRightRadius: Math.max(0, rowBackground.topRightRadius - Theme.spaceXS)
            bottomLeftRadius: Math.max(0, rowBackground.bottomLeftRadius - Theme.spaceXS)
            bottomRightRadius: Math.max(0, rowBackground.bottomRightRadius - Theme.spaceXS)
            color: "transparent"
            visible: control.enabled && control.activeFocus
            border.width: Theme.focusStrokeWidth
            border.color: control.checked ? Theme.onTertiaryContainer : Theme.focusRingColor
        }
        Behavior on topLeftRadius {
            enabled: Motion.effectsEnabled
            NumberAnimation { duration: Motion.pressDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.pressCurve }
        }
        Behavior on bottomLeftRadius {
            enabled: Motion.effectsEnabled
            NumberAnimation { duration: Motion.pressDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.pressCurve }
        }
        Behavior on radius {
            enabled: Motion.effectsEnabled
            NumberAnimation { duration: Motion.pressDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.pressCurve }
        }
    }
}
