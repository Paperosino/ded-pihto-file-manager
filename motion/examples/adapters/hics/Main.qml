import QtQuick
import Hics.Motion 1.0

Window {
    id: panel
    width: 360
    height: 100
    visible: true
    title: "HICS panel"
    readonly property bool applied: panelState.visible
    function toggle(): void {
        panelState.visible = !panelState.visible
        panelState.backingWindowVisible = false
        if (panelState.visible)
            readiness.defer(readiness.begin(panel.contentItem), 0)
        else
            readiness.cancel()
    }

    // Mirror PanelWindow readiness without requiring a Wayland compositor.
    QtObject {
        id: panelState
        property bool visible: false
        property bool backingWindowVisible: false
    }
    MotionReply {
        id: readiness
        onDue: function(ticket) {
            if (readiness.accept(ticket))
                panelState.backingWindowVisible = panelState.visible
        }
    }
    Presentation {
        id: channel
        objectName: "channel"
        requestedVisible: panelState.visible
        backingWindowVisible: panelState.backingWindowVisible
    }
    MotionHost {
        anchors.fill: parent
        Component.onCompleted: track(channel)
        Rectangle {
            width: parent.width
            height: 8
            radius: 4
            color: "#63519c"
            opacity: channel.value
        }
        Text {
            anchors.centerIn: parent
            text: panel.applied ? qsTr("Hide panel") : qsTr("Show panel")
        }
        TapHandler { onTapped: panel.toggle() }
    }
}
