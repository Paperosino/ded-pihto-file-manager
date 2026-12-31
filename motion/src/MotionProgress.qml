pragma ComponentBehavior: Bound
import QtQuick

// A complete transfer is not a successful operation. Only the controller
// can confirm the terminal state after verification and publication.
Item {
    id: root
    enum Phase { Working, Finalizing, Succeeded, Failed, Cancelled }
    required property int phase
    required property real confirmed
    required property real total
    required property string description
    required property color textColor
    required property color trackColor
    required property color fillColor
    property int layoutDirection: Application.layoutDirection
    property real thickness: 4
    property real spacing: 6
    readonly property bool successful: phase === MotionProgress.Succeeded
    readonly property bool measurable: total > 0 && isFinite(total)
                                          && confirmed >= 0 && isFinite(confirmed)
    readonly property bool showBar: successful || (measurable
        && (phase === MotionProgress.Working || phase === MotionProgress.Finalizing))
    readonly property real fraction: successful ? 1
        : showBar ? Math.min(0.99, confirmed / total) : 0
    readonly property int percent: successful ? 100 : !showBar ? -1
        : Math.min(99, Math.floor(confirmed * 100 / total))

    implicitHeight: label.implicitHeight + (showBar ? spacing + thickness : 0)
    implicitWidth: 240
    Accessible.role: Accessible.StaticText
    Accessible.name: label.text

    Text {
        id: label
        width: parent.width
        text: root.showBar ? root.description + " · " + root.percent.toLocaleString(Qt.locale(), "f", 0) + "%"
                           : root.description
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
        color: root.textColor
        Accessible.ignored: true
    }
    Rectangle {
        id: track
        visible: root.showBar
        width: parent.width
        y: label.height + root.spacing
        height: root.thickness
        radius: height / 2
        color: root.trackColor
        Rectangle {
            height: parent.height
            width: parent.width * root.fraction
            x: root.layoutDirection === Qt.RightToLeft ? parent.width - width : 0
            radius: parent.radius
            color: root.fillColor
        }
    }
}
