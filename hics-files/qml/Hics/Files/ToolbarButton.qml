pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

Button {
    id: control
    property string symbol: ""
    property string trailingSymbol: ""
    property string labelText: ""
    property string toolTipText: labelText || text
    property bool destructive: false
    property bool tonal: false
    property bool compact: false
    property bool wrapText: false
    property int textAlignment: Text.AlignHCenter
    property color contentColor: highlighted ? (destructive ? Theme.onError : Theme.onPrimary) : checked ? Theme.onPrimaryContainer : tonal ? Theme.onSecondaryContainer : Theme.onSurface
    // A focused destructive button still requires deliberate Space or a pointer click.
    Keys.onPressed: event => {
        if (destructive && (event.key === Qt.Key_Enter || event.key === Qt.Key_Return))
            event.accepted = true;
    }
    Keys.onReleased: event => {
        if (destructive && (event.key === Qt.Key_Enter || event.key === Qt.Key_Return))
            event.accepted = true;
    }
    // REQ-A11Y-035: 44 px touch target (mouse minimum 24 px is smaller).
    implicitHeight: Math.max(Theme.toolbarHeight, contentItem.implicitHeight
                             + (wrapText ? topPadding + bottomPadding : Theme.scaled(2)))
    // REQ-A11Y-035: even short labels such as "Go" or "Aa" keep a 44 px touch width.
    implicitWidth: Math.max(Theme.touchTargetSize, contentItem.implicitWidth + leftPadding
                            + rightPadding)
    horizontalPadding: Theme.medium
    font: Qt.font({
                      family: Theme.fontFamily,
                      pixelSize: Theme.fontNormal
                  })
    focusPolicy: Qt.StrongFocus
    Accessible.name: text
    // Detached popup buttons keep their action and accessible name. Build
    // the label synchronously on window attachment, before the first layout.
    contentItem: Loader {
        active: control.Window.window !== null
        sourceComponent: RowLayout {
            readonly property bool clippedLabel: caption.visible && caption.truncated
            spacing: Theme.small
            MaterialIcon {
                visible: control.symbol.length > 0
                symbol: control.symbol
                color: control.contentColor
                opacity: control.enabled ? 1 : 0.72
            }
            Text {
                id: caption
                elide: control.wrapText ? Text.ElideNone : Text.ElideRight
                visible: !control.compact || !control.symbol.length
                text: control.labelText || control.text
                font: control.font
                color: control.contentColor
                opacity: control.enabled ? 1 : 0.72
                textFormat: Text.PlainText
                horizontalAlignment: control.textAlignment
                verticalAlignment: Text.AlignVCenter
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                wrapMode: control.wrapText ? Text.Wrap : Text.NoWrap
            }
            // A missing trailing glyph occupies no layout slot and needs no texture cache.
            Loader {
                active: control.trailingSymbol.length > 0
                visible: active
                sourceComponent: MaterialIcon {
                    symbol: control.trailingSymbol
                    color: control.contentColor
                    opacity: control.enabled ? 1 : 0.72
                }
            }
        }
    }
    // Background geometry is owned by Button. Keep keyboard and focus
    // handling alive, but allocate paint and motion only on show.
    background: Loader {
        active: control.visible
        sourceComponent: Rectangle {
            color: control.highlighted ? (control.destructive ? Theme.error : Theme.primary) : control.checked ? Theme.primaryContainer : control.tonal ? Theme.secondaryContainer : "transparent"
            radius: control.down ? Theme.radiusSmall : control.checked ? Theme.radiusMedium :
                                                                         Theme.radiusLarge

            border.width: control.activeFocus ? Theme.focusStrokeWidth : 0
            border.color: Theme.focusRingColor
            Rectangle {
                anchors.fill: parent
                radius: parent.radius
                color: control.contentColor
                opacity: !control.enabled ? 0 : control.down ? 0.1 : control.hovered ? 0.08 : 0
                Behavior on opacity {
                    enabled: Motion.effectsEnabled
                    NumberAnimation {
                        duration: Motion.hoverDuration
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Motion.hoverCurve
                    }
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
    }
    // The full label remains available when horizontal space runs out.
    Loader {
        active: control.visible && (control.compact || !!control.contentItem.item?.clippedLabel)
        sourceComponent: ToolTip {
            id: toolTip
            objectName: "toolbarToolTip"
            parent: control
            popupType: Popup.Item
            visible: control.hovered && control.toolTipText.length > 0
            text: control.toolTipText
            delay: 700
            width: Math.min(implicitWidth, control.Window.window ? Math.max(0,
                                                                            control.Window.window.width
                                                                            - 2 * margins) :
                                                                   implicitWidth)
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
    }
}
