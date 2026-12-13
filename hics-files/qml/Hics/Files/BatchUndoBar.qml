pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

Rectangle {
    id: bar
    objectName: "batchUndoBar"
    required property var renameModel
    required property string outcome
    required property bool blocked
    required property Item returnFocusItem
    property bool offered: false
    property bool awaitingUndo: false
    property string failure: ""
    readonly property bool hovered: hover.hovered
    readonly property bool actionFocused: action.activeFocus || dismiss.activeFocus
    readonly property bool paused: hovered || actionFocused || !visible || !Window.window || !Window.window.active

    function dismissNotice() {
        if (actionFocused) returnFocusItem.forceActiveFocus()
        lifetime.stop()
        offered = false
        failure = ""
    }

    function undo() {
        if (blocked || renameModel.busy || !renameModel.canUndo) return
        dismissNotice()
        awaitingUndo = true
        renameModel.undo()
    }

    // The dialog clears its preview on close but leaves the undo receipt intact.
    onOutcomeChanged: {
        if (outcome === "applied") {
            failure = ""
            offered = true
            lifetime.restart()
            if (paused) lifetime.pause()
        } else if (outcome === "undone") {
            dismissNotice()
        }
    }
    Connections {
        target: bar.renameModel
        function onBusyChanged() {
            if (!bar.awaitingUndo || bar.renameModel.busy) return
            bar.awaitingUndo = false
            bar.failure = bar.renameModel.error
        }
    }

    PauseAnimation {
        id: lifetime
        duration: 10000
        onFinished: bar.offered = false
    }
    onPausedChanged: {
        if (!lifetime.running) return
        if (paused) lifetime.pause()
        else lifetime.resume()
    }

    visible: !blocked && (offered || failure.length > 0)
    onVisibleChanged: if (visible) message.Accessible.announce(message.text)
    implicitHeight: row.implicitHeight + 2 * Theme.padM
    radius: Theme.radiusLarge
    color: failure.length ? Theme.errorContainer : Theme.inverseSurface
    MouseArea { anchors.fill: parent; acceptedButtons: Qt.AllButtons }
    HoverHandler { id: hover; blocking: false }
    RowLayout {
        id: row
        anchors.fill: parent
        anchors.margins: Theme.padM
        spacing: Theme.spaceS
        ScrollView {
            id: scroller
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            Layout.preferredHeight: Math.min(120, message.implicitHeight)
            contentWidth: availableWidth
            clip: true
            Label {
                id: message
                objectName: "batchUndoMessage"
                width: scroller.availableWidth
                text: bar.failure || qsTr("Items renamed.")
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
                color: bar.failure.length ? Theme.onErrorContainer : Theme.inverseOnSurface
                Accessible.role: Accessible.AlertMessage
            }
        }
        ToolbarButton {
            id: action
            objectName: "batchUndoAction"
            text: qsTr("Undo all renames")
            symbol: "undo"
            contentColor: bar.failure.length ? Theme.onErrorContainer : Theme.inversePrimary
            Layout.maximumWidth: bar.width * 0.45
            wrapText: true
            focusPolicy: Qt.TabFocus
            enabled: bar.renameModel.canUndo && !bar.renameModel.busy
            onClicked: bar.undo()
        }
        ToolbarButton {
            id: dismiss
            objectName: "batchUndoDismiss"
            text: qsTr("Dismiss")
            symbol: "close"
            compact: true
            focusPolicy: Qt.TabFocus
            contentColor: message.color
            onClicked: bar.dismissNotice()
        }
    }
}
