pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

// Native menu activation, dismissal and keyboard traversal with the HICS choice
// surface (shell/components/controls/Menu.qml). A choice remains one menu entry,
// rather than a nested button with a second focus/activation path.
MenuItem {
    id: menuControl
    property string actionId: ""
    property var commands: ({})
    readonly property var command: commands[actionId] || null
    readonly property string shortcutLabel: command && command.keys.length ? command.keys[0] : ""
    readonly property string disabledReason: enabled ? "" : (command && command.reason || qsTr(
                                                                 "Action unavailable in the current state"))
    Accessible.description: disabledReason || shortcutLabel
    property string searchKeywords: ""

    property string symbol: ""
    property bool choice: false
    property bool firstChoice: false
    property bool lastChoice: false
    readonly property color foreground: !enabled ? Qt.alpha(Theme.onSurface, 0.72) : checked
                                                   ? Theme.onTertiaryContainer : Theme.onSurface

    autoExclusive: choice
    indicator: null
    arrow: MaterialIcon {
        visible: menuControl.subMenu !== null
        symbol: menuControl.mirrored ? "chevron_left" : "chevron_right"
        color: menuControl.foreground
        font.pixelSize: Theme.iconSizes[1]
        x: menuControl.mirrored ? menuControl.horizontalPadding : menuControl.width - width
                                  - menuControl.horizontalPadding
        y: (menuControl.height - height) / 2
    }
    rightPadding: horizontalPadding + (subMenu && !mirrored ? Theme.iconSizes[1] + spacing : 0)
    leftPadding: horizontalPadding + (subMenu && mirrored ? Theme.iconSizes[1] + spacing : 0)
    hoverEnabled: true
    padding: Theme.padM
    horizontalPadding: Theme.padL
    spacing: Theme.spaceM
    font.family: Theme.fontFamily
    font.pointSize: Theme.menuTextPointSize
    font.variableAxes: ({
                            "opsz": Theme.menuTextPointSize
                        })
    implicitWidth: labelMetrics.advanceWidth + horizontalPadding * 2 + Theme.iconSizes[1] * 2 + spacing
                   * 2 + (shortcutLabel ? keys.width + spacing : 0)
    implicitHeight: Math.max(Theme.touchTargetSize, Theme.space4XL, contentItem.implicitHeight
                             + topPadding + bottomPadding)
    Accessible.role: choice ? Accessible.RadioButton : Accessible.MenuItem
    Accessible.name: text
    Accessible.checkable: checkable
    Accessible.checked: checked

    TextMetrics {
        id: labelMetrics
        text: menuControl.text
        font: menuControl.font
    }

    contentItem: RowLayout {
        spacing: menuControl.spacing
        MaterialIcon {
            symbol: menuControl.symbol
            Layout.preferredWidth: Theme.iconSizes[1]
            Layout.preferredHeight: Theme.iconSizes[1]
            font.pixelSize: Theme.iconSizes[1]
            color: !menuControl.enabled || menuControl.checked ? menuControl.foreground :
                                                                 Theme.onSurfaceVariant
        }
        Text {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            text: menuControl.text
            font: menuControl.font
            color: menuControl.foreground
            textFormat: Text.PlainText
            wrapMode: Text.WrapAtWordBoundaryOrAnywhere
            verticalAlignment: Text.AlignVCenter
        }
        Text {
            id: keys
            visible: text.length > 0
            text: menuControl.shortcutLabel
            textFormat: Text.PlainText
            font: menuControl.font
            color: menuControl.foreground
        }
        MaterialIcon {
            visible: !menuControl.subMenu && !menuControl.shortcutLabel
            symbol: "check"
            Layout.preferredWidth: Theme.iconSizes[1]
            Layout.preferredHeight: Theme.iconSizes[1]
            font.pixelSize: Theme.iconSizes[1]
            color: menuControl.foreground
            opacity: menuControl.checked ? 1 : 0
        }
    }

    background: MenuPlate {
        control: menuControl
        firstChoice: menuControl.firstChoice
        lastChoice: menuControl.lastChoice
    }
}
