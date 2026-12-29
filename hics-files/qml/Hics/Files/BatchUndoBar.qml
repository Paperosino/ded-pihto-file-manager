pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

Rectangle {
    id: bar
    required property var renameModel
    property int trashRestored: 0
    property string undoKey: "Ctrl+Z"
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
    readonly property string progressText: {
        const percent = renameModel.undoPercent;
        if (percent === -2)
            return qsTr("Restoring names after interruption…");
        if (percent === 100)
            return qsTr("Verifying changes…");
        if (stopping)
            return qsTr("Stopping undo…");
        if (percent < 0)
            return qsTranslate("PropertiesDialog", "Working…");
        //: %1 is a percentage without the percent sign.
        return redoing ? qsTr("Redoing changes — %1%").arg(Format.number(percent)) :
                         //: %1 is a percentage without the percent sign.
                         qsTr("Undoing changes — %1%").arg(Format.number(percent));
    }
    property string failure: ""
    readonly property bool hovered: hover.hovered
    readonly property bool actionFocused: action.activeFocus || redoButton.activeFocus
                                          || dismiss.activeFocus || stopButton.activeFocus
    readonly property bool paused: hovered || actionFocused || !visible || !Window.window ||
                                   !Window.window.active
    signal completionNotice
    function stopUndo() {
        if (!awaitingUndo || stopping || renameModel.undoPercent < 0 || renameModel.undoPercent
                === 100)
            return;
        stopping = true;
        renameModel.cancel();
    }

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
    onPausedChanged: {
        if (!lifetime.running)
            return;
        if (paused)
            lifetime.pause();
        else
            lifetime.resume();
    }
    // An existing offer may change without hiding the bar. Coalesce bindings
    // and never speak transient progress as a completed operation.
    function speakOutcome() {
        if (!visible || awaitingUndo || renameModel.busy || !message.text)
            return;
        const hint = renameModel.trashUndo && renameModel.canUndo && !failure && !undone && undoKey;
        //: %1 describes the completed action and %2 is the current undo shortcut.
        message.Accessible.announce(hint ? qsTr("%1 Undo: %2").arg(message.text).arg(undoKey) :
                                           message.text);
    }
    onVisibleChanged: if (visible)
                          Qt.callLater(bar.speakOutcome)
    objectName: "batchUndoBar"

    visible: !blocked && (awaitingUndo || offered || failure.length > 0 || (renameModel.canRedo &&
                                                                            !redoDismissed))
    implicitHeight: row.implicitHeight + 2 * Theme.padM
    radius: Theme.radiusLarge
    color: failure.length ? Theme.errorContainer : Theme.inverseSurface
    Connections {
        function showJournalOffer() {
            bar.undone = false;
            bar.failure = "";
            bar.offered = true;
            lifetime.restart();
            if (bar.paused)
                lifetime.pause();
        }
        function onCreateUndoChanged() {
            if (bar.renameModel.createUndo && !bar.awaitingUndo)
                showJournalOffer();
        }
        function onMoveUndoChanged() {
            if (bar.renameModel.moveUndo && !bar.awaitingUndo)
                showJournalOffer();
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
        target: bar.renameModel
    }

    PauseAnimation {
        id: lifetime
        onFinished: bar.offered = false
        duration: Theme.undoWindowMs
    }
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
                readonly property string creationText: bar.renameModel.createFolderUndo ? qsTr(
                                                                                              "Folder created.") :
                                                                                          qsTr("File created.")
                onTextChanged: if (bar.visible && !bar.awaitingUndo)
                                   Qt.callLater(bar.speakOutcome)
                objectName: "batchUndoMessage"
                width: scroller.availableWidth
                text: bar.awaitingUndo ? bar.progressText : bar.failure || (bar.undone || (
                                                                                bar.renameModel.canRedo
                                                                                && !bar.renameModel.canUndo)
                                                                            ? (bar.trashRestored
                                                                               > 0 ?
                                                                                   //: %n counts entries restored by this successful undo.
                                                                                   qsTr("Restored %n items from Trash",
                                                                                        "", bar.trashRestored) :
                                                                                   qsTr("Changes undone.")) :
                                                                              bar.renameModel.trashUndo
                                                                              ? qsTr("Moved to Trash.") :
                                                                                bar.renameModel.createUndo
                                                                                ? message.creationText :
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
            onClicked: bar.stopUndo()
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
        }
        Shortcut {
            onActivated: bar.stopUndo()
            sequence: "Escape"
            // REQ-KBD-017: a modeless panel never intercepts keys while focus is outside it.
            enabled: bar.visible && bar.awaitingUndo && stopButton.enabled && bar.actionFocused
        }
        ToolbarButton {
            id: action
            onClicked: bar.undo()
            visible: !bar.awaitingUndo && bar.renameModel.canUndo
            objectName: "batchUndoAction"
            text: bar.renameModel.trashUndo ? qsTranslate("BatchUndoBar", "Restore from Trash") :
                                              bar.renameModel.createUndo ? qsTr("Undo create") :
                                                                           bar.renameModel.moveUndo
                                                                           ? qsTr("Undo move") :
                                                                             qsTr("Undo all renames")
            symbol: "undo"
            contentColor: bar.failure.length ? Theme.onErrorContainer : Theme.inversePrimary
            Layout.maximumWidth: bar.width * 0.45
            wrapText: true
            focusPolicy: Qt.TabFocus
            enabled: bar.renameModel.canUndo && !bar.renameModel.busy
        }
        ToolbarButton {
            id: redoButton
            onClicked: bar.redo()
            visible: !bar.awaitingUndo && bar.renameModel.canRedo
            objectName: "batchRedoAction"
            text: bar.renameModel.groupedMove ? qsTr("Redo move") : qsTr("Redo all renames")
            symbol: "redo"
            contentColor: bar.failure.length ? Theme.onErrorContainer : Theme.inversePrimary
            Layout.maximumWidth: bar.width * 0.45
            wrapText: true
            focusPolicy: Qt.TabFocus
            enabled: bar.renameModel.canRedo && !bar.renameModel.busy
        }
        ToolbarButton {
            id: dismiss
            onClicked: bar.dismissNotice()
            visible: !bar.awaitingUndo
            objectName: "batchUndoDismiss"
            text: qsTr("Dismiss")
            symbol: "close"
            compact: true
            focusPolicy: Qt.TabFocus
            contentColor: message.color
        }
    }
}
