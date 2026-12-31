import QtQuick

Item {
    id: root
    required property string typeName
    required property Component icon
    property color textColor: "white"
    property real progress: 1
    readonly property real fraction: Math.min(1, Math.max(0, progress))
    readonly property real side: Math.min(width, height)
    readonly property real gap: Math.min(8, height / 12)
    clip: true

    Loader {
        id: glyph
        sourceComponent: root.icon
        width: root.side + (Math.min(48, root.width, root.height / 2) - root.side) * root.fraction
        height: width
        anchors.horizontalCenter: parent.horizontalCenter
        y: (root.height - height - (label.height + root.gap) * root.fraction) / 2
    }
    Text {
        id: label
        anchors.horizontalCenter: parent.horizontalCenter
        y: glyph.y + glyph.height + root.gap
        width: Math.max(0, root.width - 16)
        height: Math.min(implicitHeight, root.height / 3)
        visible: y + height <= root.height && height >= fontMetrics.height
        opacity: root.fraction
        text: root.typeName
        textFormat: Text.PlainText
        color: root.textColor
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.Wrap
        maximumLineCount: 2
        elide: Text.ElideRight
        FontMetrics { id: fontMetrics; font: label.font }
    }
}
