pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

// Generated menu choices have no command lookup or shortcut column.
// Keep native MenuItem activation, font inheritance and accessibility.
MenuItem {
    id: option
    property string actionId: ""
    property string symbol: ""
    property color symbolColor: "transparent"
    Keys.onLeftPressed: event => {
        if (menu && menu.pageMode === true) {
            event.accepted = true;
            menu.close();
        } else {
            event.accepted = false;
        }
    }
    hoverEnabled: true
    indicator: null
    arrow: null
    padding: Theme.padM
    horizontalPadding: Theme.padL
    implicitWidth: metrics.advanceWidth + horizontalPadding * 2 + (Theme.iconSizes[1] + Theme.spaceM)
                   * 2
    implicitHeight: Math.max(Theme.touchTargetSize, Theme.space4XL, contentItem.implicitHeight
                             + topPadding + bottomPadding)
    Accessible.role: Accessible.MenuItem
    Accessible.name: text
    Accessible.checkable: checkable
    Accessible.checked: checked
    Accessible.description: enabled ? "" : qsTranslate("HicsMenuItem",
                                                       "Action unavailable in the current state")
    contentItem: RowLayout {
        id: line
        readonly property color ink: !option.enabled ? Qt.alpha(Theme.onSurface, 0.72) :
                                                       option.checked ? Theme.onTertiaryContainer :
                                                                        Theme.onSurface
        spacing: Theme.spaceM
        MaterialIcon {
            symbol: option.symbol
            Layout.preferredWidth: Theme.iconSizes[1]
            Layout.preferredHeight: Theme.iconSizes[1]
            font.pixelSize: Theme.iconSizes[1]
            color: !option.enabled || option.checked ? line.ink : option.symbolColor.a > 0 ? option.symbolColor : Theme.onSurfaceVariant
        }
        Text {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            text: option.text
            font: option.font
            color: line.ink
            textFormat: Text.PlainText
            wrapMode: Text.WrapAtWordBoundaryOrAnywhere
            verticalAlignment: Text.AlignVCenter
        }
        MaterialIcon {
            symbol: option.subMenu ? (option.mirrored ? "chevron_left" : "chevron_right") : "check"
            Layout.preferredWidth: Theme.iconSizes[1]
            Layout.preferredHeight: Theme.iconSizes[1]
            font.pixelSize: Theme.iconSizes[1]
            color: line.ink
            opacity: option.subMenu || option.checked ? 1 : 0
        }
    }
    background: MenuPlate {
        control: option
    }

    TextMetrics {
        id: metrics
        text: option.text
        font: option.font
    }
}
