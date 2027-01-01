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
    property string unavailableReason: ""
    readonly property string disabledReason: enabled ? "" : (unavailableReason || command && command.reason || qsTr(
                                                                 "Action unavailable in the current state"))
    property string searchKeywords: ""
    Keys.onLeftPressed: event => {
        if (menu && menu.pageMode === true) {
            event.accepted = true;
            menu.close();
        } else {
            event.accepted = false;
        }
    }

    property string symbol: ""
    property bool choice: false
    property bool firstChoice: false
    property bool lastChoice: false
    readonly property color foreground: !enabled ? Qt.alpha(Theme.onSurface, 0.72) : actionId === "deletePermanent" ? Theme.error : checked
                                                   ? Theme.onTertiaryContainer : Theme.onSurface
    Accessible.description: disabledReason || shortcutLabel

    autoExclusive: choice
    indicator: null
    // Keep the native item and text metrics for keyboard traversal and positioning.
    // The popup makes its rows visible before painting, so only rows in the
    // open menu need a symbol font, curve renderer and live glyph cache.
    arrow: Loader {
        active: menuControl.visible && menuControl.subMenu !== null
        sourceComponent: MaterialIcon {
            symbol: menuControl.mirrored ? "chevron_left" : "chevron_right"
            color: menuControl.foreground
            font.pixelSize: Theme.iconSizes[1]
        }
        x: menuControl.mirrored ? menuControl.horizontalPadding : menuControl.width - width
                                  - menuControl.horizontalPadding
        y: (menuControl.height - height) / 2
    }
    rightPadding: horizontalPadding + (subMenu && !mirrored ? Theme.iconSizes[1] + spacing : 0)
    leftPadding: horizontalPadding + (subMenu && mirrored ? Theme.iconSizes[1] + spacing : 0)
    hoverEnabled: true
    padding: Theme.spaceXS
    horizontalPadding: Theme.padL
    spacing: Theme.spaceM
    font.family: Theme.fontFamily
    font.pointSize: Theme.menuTextPointSize
    font.variableAxes: ({
                            "opsz": Theme.menuTextPointSize
                        })
    implicitWidth: labelMetrics.advanceWidth + horizontalPadding * 2 + Theme.iconSizes[1] * 2 + spacing
                   * 2 + (shortcutLabel ? keyMetrics.advanceWidth + spacing : 0)
    implicitHeight: Math.max(Theme.menuHeight, contentItem.implicitHeight
                             + topPadding + bottomPadding)
    Accessible.role: choice ? Accessible.RadioButton : Accessible.MenuItem
    Accessible.name: text
    Accessible.checkable: checkable
    Accessible.checked: checked

    // Keep the native menu entry measurable while closed. Build its visual
    // tree synchronously when the popup exposes the row, before painting.
    contentItem: Loader {
        active: menuControl.visible
        sourceComponent: RowLayout {
            spacing: menuControl.spacing
            Loader {
                active: menuControl.visible && menuControl.symbol.length > 0
                Layout.preferredWidth: Theme.iconSizes[1]
                Layout.preferredHeight: Theme.iconSizes[1]
                sourceComponent: MaterialIcon {
                    symbol: menuControl.symbol
                    font.pixelSize: Theme.iconSizes[1]
                    color: !menuControl.enabled || menuControl.checked ? menuControl.foreground :
                                                                         Theme.onSurfaceVariant
                }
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
                visible: text.length > 0
                text: menuControl.shortcutLabel
                textFormat: Text.PlainText
                font: menuControl.font
                color: menuControl.foreground
            }
            Loader {
                visible: !menuControl.subMenu && !menuControl.shortcutLabel
                active: visible && menuControl.checked
                Layout.preferredWidth: Theme.iconSizes[1]
                Layout.preferredHeight: Theme.iconSizes[1]
                sourceComponent: MaterialIcon {
                    symbol: "check"
                    font.pixelSize: Theme.iconSizes[1]
                    color: menuControl.foreground
                }
            }
        }
    }

    background: Loader {
        active: menuControl.visible
        sourceComponent: MenuPlate {
            control: menuControl
            firstChoice: menuControl.firstChoice
            lastChoice: menuControl.lastChoice
        }
    }

    TextMetrics {
        id: keyMetrics
        text: menuControl.shortcutLabel
        font: menuControl.font
    }
    TextMetrics {
        id: labelMetrics
        text: menuControl.text
        font: menuControl.font
    }
}
