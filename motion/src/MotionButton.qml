pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Templates as T

// Keep the hit target and keyboard outline stationary. Only the fill moves.
T.Button {
    id: control
    required property MotionHost host
    property bool available: true
    property string busyText: ""
    property string errorText: ""
    readonly property bool busy: busyText.length > 0
    readonly property bool failed: errorText.length > 0
    required property color errorColor
    property color focusColor: palette.highlight
    property real cornerRadius: 8

    enabled: available && !busy
    hoverEnabled: true
    focusPolicy: Qt.StrongFocus
    implicitWidth: Math.max(44, Math.max(caption.implicitWidth, failed ? problem.implicitWidth : 0) + leftPadding + rightPadding)
    implicitHeight: Math.max(44, implicitContentHeight + topPadding + bottomPadding)
    padding: 10
    Accessible.name: busy ? busyText : text
    Accessible.description: errorText

    readonly property MotionValue feedback: MotionValue {
        profile: MotionProfile.Feedback
        target: !control.enabled ? 0 : control.down ? 1 : control.hovered ? 0.4 : 0
    }
    Component.onCompleted: host.track(feedback)
    background: Item {
        Rectangle {
            anchors.fill: parent
            anchors.margins: 3
            radius: control.cornerRadius
            border.width: control.failed ? 2 : 0
            border.color: control.errorColor
            opacity: control.enabled || control.busy ? 1 : 0.6
            color: control.checked ? control.palette.highlight : control.palette.button
            scale: 1 - 0.04 * control.feedback.value
            Rectangle {
                anchors.fill: parent
                radius: parent.radius
                color: control.checked ? control.palette.highlightedText : control.palette.buttonText
                opacity: 0.15 * control.feedback.value
            }
        }
        Rectangle {
            objectName: "motionButtonFocus"
            anchors.fill: parent
            visible: control.activeFocus && control.enabled
            color: "transparent"
            radius: control.cornerRadius + 3
            border.width: 2
            border.color: control.focusColor
        }
    }
    contentItem: Column {
        spacing: 2
        Text {
            id: caption
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            textFormat: Text.PlainText
            wrapMode: Text.Wrap
            text: control.busy ? control.busyText : control.text
            color: control.checked ? control.palette.highlightedText : control.palette.buttonText
            font: control.font
        }
        Text {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            textFormat: Text.PlainText
            wrapMode: Text.Wrap
            id: problem
            visible: control.failed
            text: control.errorText
            color: control.errorColor
            font: control.font
        }
    }
}
