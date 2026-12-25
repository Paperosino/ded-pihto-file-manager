pragma ComponentBehavior: Bound
import QtQuick
import Hics.Files 1.0

Item {
    id: placeholder
    required property bool loading
    required property string label
    objectName: "loadingPlaceholder"
    visible: loading
    clip: true
    Accessible.role: Accessible.StaticText
    Accessible.name: label

    Text {
        visible: Motion.reduced
        anchors.centerIn: parent
        width: parent.width
        text: placeholder.label
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
        horizontalAlignment: Text.AlignHCenter
        color: Theme.onSurface
        font.family: Theme.fontFamily
        font.pointSize: Theme.bodySmallPointSize
        Accessible.ignored: true
    }

    // REQ-SEL-968 takes precedence over the table's static reduced-motion rows.
    Loader {
        objectName: "loadingSkeleton"
        active: placeholder.visible && !Motion.reduced
        visible: active
        anchors.fill: parent
        anchors.margins: Theme.padM
        sourceComponent: Column {
            Repeater {
                model: 12
                delegate: Row {
                    required property int index
                    width: parent.width
                    height: Theme.rowHeights[2]
                    spacing: Theme.spaceM
                    Rectangle {
                        anchors.verticalCenter: parent.verticalCenter
                        width: Theme.iconSizes[0]
                        height: width
                        radius: Theme.radiusXS
                        color: Theme.outline
                    }
                    Rectangle {
                        anchors.verticalCenter: parent.verticalCenter
                        width: Math.max(0, parent.width - Theme.iconSizes[0] - parent.spacing) * (0.45
                                                                                                  + (parent.index
                                                                                                     % 4) * 0.1)
                        height: Theme.spaceM
                        radius: Theme.radiusFull
                        color: Theme.surfaceContainerHighest
                    }
                }
            }
        }
    }
}
