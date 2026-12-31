pragma ComponentBehavior: Bound
import QtQuick
import Hics.Motion 1.0

// Validation is synchronous. Only the optional part of the layout is clipped.
Item {
    id: section
    required property MotionHost host
    required property string title
    required property color textColor
    required property color errorColor
    property string errorText: ""
    readonly property bool valid: errorText.length === 0
    property bool expanded: false
    property real spacing: 8
    default property alias fields: body.data
    property alias details: extra.data
    readonly property MotionValue disclosure: MotionValue {
        profile: MotionProfile.Compact
        target: section.expanded ? 1 : 0
    }

    Component.onCompleted: {
        host.track(disclosure)
        disclosure.settle()
    }
    implicitWidth: 280
    implicitHeight: reveal.y + reveal.height

    Text {
        id: heading
        width: section.width
        text: section.title
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
        color: section.textColor
        font.bold: true
        Accessible.role: Accessible.Heading
        Accessible.name: text
    }
    Column {
        id: body
        width: section.width
        y: heading.height + section.spacing
        spacing: section.spacing
    }
    Text {
        id: error
        objectName: "motionFormError"
        width: section.width
        y: body.y + body.height + section.spacing
        visible: !section.valid
        text: section.errorText
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
        color: section.errorColor
        Accessible.role: Accessible.AlertMessage
        Accessible.name: text
    }
    Item {
        id: reveal
        width: section.width
        y: error.visible ? error.y + error.height : body.y + body.height
        height: extra.height > 0 ? (extra.height + section.spacing) * section.disclosure.value : 0
        clip: true
        visible: height > 0
        enabled: section.expanded && section.disclosure.value === 1
        Column {
            id: extra
            width: parent.width
            y: section.spacing
            spacing: section.spacing
        }
    }
}
