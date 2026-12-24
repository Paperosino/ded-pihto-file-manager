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
    // Closing the dialog clears its report. Keep the confirmed outcome until
    // the next operation, independently of whether Redo is supported.
    property bool undone: false
    property bool redoDismissed: false
    property bool awaitingUndo: false
    property bool stopping: false
    property bool redoing: false
    signal completionNotice
    readonly property string progressText: renameModel.undoPercent === -2 ? qsTr(
                                                                                "Restoring names after interruption…") :
                                                                            renameModel.undoPercent
                                                                            === 100 ? qsTr(
                                                                                          "Verifying changes…") :
                                                                                      stopping
                                                                                      ? qsTr("Stopping undo…") :
                                                                                        //: %1 is a percentage without the percent sign.
                                                                                        redoing ?
                                                                                            //: %1 is a percentage without the percent sign.
                                                                                            qsTr("Redoing changes — %1%").arg(
                                                                                                Format.number(
                                                                                                    renameModel.undoPercent)) :
                                                                                            //: %1 is a percentage without the percent sign.
                                                                                            qsTr("Undoing changes — %1%").arg(
                                                                                                Format.number(
                                                                                                    renameModel.undoPercent))
    function stopUndo() {
        if (!awaitingUndo || stopping || renameModel.undoPercent < 0 || renameModel.undoPercent
                === 100)
            return;
        stopping = true;
        renameModel.cancel();
    }
    property string failure: ""
    readonly property bool hovered: hover.hovered
    readonly property bool actionFocused: action.activeFocus || redoButton.activeFocus
                                          || dismiss.activeFocus || stopButton.activeFocus
    readonly property bool paused: hovered || actionFocused || !visible || !Window.window ||
                                   !Window.window.active

    function dismissNotice() {
        redoDismissed = true;
        if (actionFocused)
            returnFocusItem.forceActiveFocus();
        lifetime.stop();
        offered = false;
        failure = "";
    }

    function undo() {
        if (blocked || renameModel.busy || !renameModel.canUndo)
            return;
        dismissNotice();
        stopping = false;
        redoing = false;
        awaitingUndo = true;
        renameModel.undo();
    }

    function redo() {
        if (blocked || renameModel.busy || !renameModel.canRedo)
            return;
        dismissNotice();
        stopping = false;
        redoing = true;
        awaitingUndo = true;
        renameModel.redo();
    }

    // The dialog clears its preview on close but leaves the undo receipt intact.
    onOutcomeChanged: {
        if (outcome === "applied") {
            undone = false;
            redoDismissed = false;
            failure = "";
            offered = true;
            lifetime.restart();
            if (paused)
                lifetime.pause();
            if (renameModel.canUndo && !renameModel.groupedMove)
                completionNotice();
        } else if (outcome === "undone") {
            undone = true;
            redoDismissed = false;
            offered = true;
            lifetime.restart();
            if (paused)
                lifetime.pause();
        }
    }
    Connections {
        target: bar.renameModel
        function onMoveUndoChanged() {
            if (bar.renameModel.moveUndo && !bar.awaitingUndo) {
                bar.undone = false;
                bar.failure = "";
                bar.offered = true;
                lifetime.restart();
                if (bar.paused)
                    lifetime.pause();
            }
        }
        function onBusyChanged() {
            if (!bar.awaitingUndo || bar.renameModel.busy)
                return;
            if (stopButton.activeFocus)
                bar.returnFocusItem.forceActiveFocus();
            bar.awaitingUndo = false;
            bar.redoing = false;
            bar.failure = bar.renameModel.error;
        }
    }

    PauseAnimation {
        id: lifetime
        duration: Theme.undoWindowMs
        onFinished: bar.offered = false
    }
    onPausedChanged: {
        if (!lifetime.running)
            return;
        if (paused)
            lifetime.pause();
        else
            lifetime.resume();
    }

    visible: !blocked && (awaitingUndo || offered || failure.length > 0 || (renameModel.canRedo &&
                                                                            !redoDismissed))
    onVisibleChanged: if (visible)
                          message.Accessible.announce(message.text)
    implicitHeight: row.implicitHeight + 2 * Theme.padM
    radius: Theme.radiusLarge
    color: failure.length ? Theme.errorContainer : Theme.inverseSurface
    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.AllButtons
    }
    HoverHandler {
        id: hover
        blocking: false
    }
    RowLayout {
        id: row
        anchors.fill: parent
        anchors.margins: Theme.padM
        spacing: Theme.spaceS
        ScrollView {
            id: scroller
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            Layout.preferredHeight: Math.min(Theme.scaled(120), message.implicitHeight)
            contentWidth: availableWidth
            clip: true
            Label {
                id: message
                objectName: "batchUndoMessage"
                width: scroller.availableWidth
                text: bar.awaitingUndo ? bar.progressText : bar.failure || (bar.undone || (
                                                                                bar.renameModel.canRedo
                                                                                && !bar.renameModel.canUndo)
                                                                            ? qsTr("Changes undone.") :
                                                                              bar.renameModel.trashUndo
                                                                              ? qsTr("Moved to Trash.") :
                                                                                bar.renameModel.groupedMove
                                                                                ? qsTr("Items moved.") :
                                                                                  bar.renameModel.moveUndo
                                                                                  ? qsTr("Item moved.") :
                                                                                    qsTr("Items renamed."))
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
                color: bar.failure.length ? Theme.onErrorContainer : Theme.inverseOnSurface
                Accessible.role: Accessible.AlertMessage
            }
        }
        ToolbarButton {
            id: stopButton
            objectName: "batchUndoStop"
            visible: bar.awaitingUndo
            enabled: !bar.stopping && bar.renameModel.undoPercent >= 0
                     && bar.renameModel.undoPercent < 100
            text: bar.redoing ? qsTr("Stop redo") : qsTr("Stop undo")
            symbol: "close"
            contentColor: Theme.inversePrimary
            focusPolicy: Qt.TabFocus
            Layout.maximumWidth: bar.width * 0.45
            wrapText: true
            onClicked: bar.stopUndo()
        }
        Shortcut {
            sequence: "Escape"
            // REQ-KBD-017: a modeless panel never intercepts keys while focus is outside it.
            enabled: bar.visible && bar.awaitingUndo && stopButton.enabled && bar.actionFocused
            onActivated: bar.stopUndo()
        }
        ToolbarButton {
            id: action
            visible: !bar.awaitingUndo && bar.renameModel.canUndo
            objectName: "batchUndoAction"
            text: bar.renameModel.trashUndo ? qsTranslate("BatchUndoBar", "Restore from Trash") :
                                              bar.renameModel.moveUndo ? qsTr("Undo move") : qsTr(
                                                                             "Undo all renames")
            symbol: "undo"
            contentColor: bar.failure.length ? Theme.onErrorContainer : Theme.inversePrimary
            Layout.maximumWidth: bar.width * 0.45
            wrapText: true
            focusPolicy: Qt.TabFocus
            enabled: bar.renameModel.canUndo && !bar.renameModel.busy
            onClicked: bar.undo()
        }
        ToolbarButton {
            id: redoButton
            visible: !bar.awaitingUndo && bar.renameModel.canRedo
            objectName: "batchRedoAction"
            text: bar.renameModel.groupedMove ? qsTr("Redo move") : qsTr("Redo all renames")
            symbol: "redo"
            contentColor: bar.failure.length ? Theme.onErrorContainer : Theme.inversePrimary
            Layout.maximumWidth: bar.width * 0.45
            wrapText: true
            focusPolicy: Qt.TabFocus
            enabled: bar.renameModel.canRedo && !bar.renameModel.busy
            onClicked: bar.redo()
        }
        ToolbarButton {
            id: dismiss
            visible: !bar.awaitingUndo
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
