pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import Hics.Files 1.0

// Child of an eliding text item. Never take a press from its row.
Item {
    id: hint
    anchors.fill: parent
    visible: !!parent?.truncated
    HoverHandler { id: pointer }
    Loader {
        active: hint.visible && pointer.hovered
        sourceComponent: ToolTip {
            id: tip
            objectName: "fullTextHint"
            parent: hint
            popupType: Popup.Item
            visible: true
            delay: 500
            margins: Theme.spaceS
            padding: Theme.padM
            width: Math.min(implicitWidth, Theme.scaled(560),
                            Math.max(1, (hint.Window.window?.width ?? 560) - margins * 2))
            text: hint.parent?.text ?? ""
            font.family: Theme.fontFamily
            font.pointSize: Theme.bodySmallPointSize
            contentItem: Text {
                text: tip.text
                font: tip.font
                textFormat: Text.PlainText
                wrapMode: Text.WrapAnywhere
                color: Theme.inverseOnSurface
            }
            background: Rectangle {
                color: Theme.inverseSurface
                radius: Theme.radiusMedium
            }
        }
    }
}
