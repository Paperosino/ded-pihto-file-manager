pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

ColumnLayout {
    id: panel
    required property var owner
    required property bool selectionMenuVisible
    property bool pendingPasswordFocus: false
    property var report: ({})
    property bool expanded: false
    readonly property bool running: report.phase === "running" || report.phase === "undoing"
    readonly property bool challenge: report.phase === "password" || report.phase === "retry"
    readonly property bool available: !running && !report.op && !challenge
    property string pendingSource
    property bool pendingTemp
    property int failures: 0
    readonly property string temporaryTitle: owner.fuseUnavailable ? qsTr(
                                                                         "Extract to temporary folder (no FUSE)") :
                                                                     qsTr("Extract to temporary folder")
    signal finished(string folder, string operation, string description)
    signal retireNotice
    signal navigate(string uri)
    // A closing popup restores its opener after the exit transition.
    // Hand off only the pending challenge, never a later manual focus change.
    function focusPassword() {
        if (!pendingPasswordFocus || selectionMenuVisible)
            return;
        pendingPasswordFocus = false;
        if (challenge && visible)
            password.forceActiveFocus();
    }
    onSelectionMenuVisibleChanged: {
        if (!selectionMenuVisible && pendingPasswordFocus)
            Qt.callLater(panel.focusPassword);
    }
    function submitPassword() {
        if (!challenge || !password.length || cooldown.running)
            return;
        const started = owner.startExtraction(pendingSource, pendingTemp, password.text);
        password.text = "";
        report = {
            phase: started ? "running" : "failed"
        };
    }
    function undo(operation) {
        if (running || !operation || operation !== report.op || !owner.undoExtraction(operation))
            return;
        retireNotice();
        report = {
            phase: "undoing"
        };
    }
    function dismiss() {
        pendingPasswordFocus = false;
        retireNotice();
        password.text = "";
        pendingSource = "";
        report = ({});
    }
    function start(snapshot, temporary) {
        if (!available)
            return;
        retireNotice();
        expanded = false;
        pendingSource = snapshot;
        pendingTemp = !!temporary;
        report = {
            phase: owner.startExtraction(snapshot, pendingTemp, "") ? "running" : "failed"
        };
    }
    Component.onCompleted: owner.checkFuse()
    objectName: "extractionPanel"
    visible: !!report.phase
    Layout.fillWidth: true
    spacing: Theme.small
    Timer {
        id: cooldown
        interval: 2000
    }
    Connections {
        function onExtractionUpdate(value) {
            panel.report = JSON.parse(value);
            if (panel.challenge) {
                if (panel.report.phase === "retry" && ++panel.failures >= 5)
                    cooldown.restart();
                panel.pendingPasswordFocus = true;
                Qt.callLater(panel.focusPassword);
            } else if (!panel.running) {
                panel.pendingSource = "";
                panel.failures = 0;
                const r = panel.report;
                if (r.phase === "complete" && r.folder)
                    panel.finished(r.folder, "", statusLabel.text);
                else if (r.op && (r.phase === "failed" || r.phase === "cancelled"))
                    panel.finished("", r.op, statusLabel.text);
            }
        }
        target: panel.owner
    }
    RowLayout {
        Layout.fillWidth: true
        Label {
            id: statusLabel
            objectName: "extractStatus"
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            color: panel.report.phase === "failed" ? Theme.error : Theme.onSurfaceVariant
            text: {
                const r = panel.report;
                switch (r.phase) {
                    //: %1 is processed entries, %2 is the total number of entries.
                case "running":
                    return r.total ? qsTr("Extracting %1 of %2").arg(r.processed).arg(r.total) : qsTr(
                                         "Preparing extraction…");
                case "password":
                    return qsTr("ZipCrypto provides weak protection. Enter the archive password.");
                case "retry":
                    return qsTr(
                                "Wrong password or damaged archive. ZipCrypto provides weak protection.");
                case "complete":
                    return r.damaged ? qsTr(
                                           "Recovered entries extracted. The archive is incomplete.") :
                                       qsTr("Extraction complete.");
                case "uncertain":
                    return qsTr("Check the operation journal before retrying extraction.");
                case "occupied":
                    return qsTr("Destination exists or is inaccessible.");
                case "cancelled":
                    return qsTr("Extraction cancelled.");
                case "undoing":
                    return qsTr("Moving partial results to Trash…");
                case "undone":
                    return qsTr("Partial results moved to Trash.");
                case "undoFailed":
                    return qsTr("Could not move partial results to Trash.");
                    //: %1 is the count of corrupt archive members.
                case "failed":
                    return r.failed ? qsTr("Damaged entries: %1").arg(r.failed) : qsTr(
                                          "Extraction failed. Check the format, permissions and free space.");
                default:
                    return "";
                }
            }
        }
        ToolbarButton {
            onClicked: panel.navigate(panel.report.temporary)
            objectName: "openTemporaryExtraction"
            visible: !!panel.report.temporary
            text: qsTr("Open temporary folder")
            symbol: "folder_open"
        }
        ToolbarButton {
            onClicked: panel.owner.stopArchive()
            objectName: "extractStop"
            visible: panel.report.phase === "running"
            text: qsTr("Cancel")
        }
        ToolbarButton {
            onClicked: panel.expanded = !panel.expanded
            objectName: "extractDetails"
            visible: !panel.running && !!panel.report.details?.length
            text: qsTr("Details")
            symbol: panel.expanded ? "expand_less" : "expand_more"
        }
        ToolbarButton {
            onClicked: panel.undo(panel.report.op)
            objectName: "extractUndo"
            visible: !panel.running && !!panel.report.op
            text: qsTr("Undo")
            symbol: "undo"
        }
        ToolbarButton {
            onClicked: panel.dismiss()
            objectName: "extractDismiss"
            visible: !panel.running
            compact: true
            text: qsTr("Close")
            symbol: "close"
        }
    }
    FilenamePastePolicy {
        id: passwordPaste
        target: password
        plainText: true
    }
    RowLayout {
        visible: panel.challenge
        Layout.fillWidth: true
        TextField {
            id: password
            onVisibleChanged: if (!visible) {
                                  if (passwordPaste)
                                      passwordPaste.invalidateScope();
                                  password.text = "";
                              }
            onAccepted: panel.submitPassword()
            Keys.onEscapePressed: panel.dismiss()
            objectName: "archivePassword"
            echoMode: TextInput.Password
            passwordMaskDelay: 0
            placeholderText: qsTr("Archive password")
            ContextMenu.menu: TextPasteMenu {
                editor: password
                policy: passwordPaste
            }
            Layout.fillWidth: true
            Layout.minimumWidth: Theme.spaceXL
            implicitHeight: Theme.rowHeights[4]
            leftPadding: Theme.padM
            rightPadding: Theme.padM
            color: Theme.onSurface
            placeholderTextColor: Theme.onSurfaceVariant
            Accessible.name: placeholderText
            font.family: Theme.fontFamily
            inputMethodHints: Qt.ImhNoPredictiveText | Qt.ImhSensitiveData
            background: Rectangle {
                radius: height / 2
                color: Theme.surfaceContainerLow
                border.width: parent.activeFocus ? Theme.focusStrokeWidth : 1
                border.color: parent.activeFocus ? Theme.focusRingColor : Theme.outline
            }
        }
        ToolbarButton {
            onClicked: panel.submitPassword()
            objectName: "archiveUnlock"
            text: qsTr("Extract")
            enabled: password.length > 0 && !cooldown.running
        }
    }
    TextPasteStatus {
        busy: passwordPaste.busy
        failed: passwordPaste.readError.length > 0 || passwordPaste.pasteRejected
    }
    Label {
        visible: !panel.running && !!panel.report.op
        Layout.fillWidth: true
        color: Theme.onSurfaceVariant
        wrapMode: Text.Wrap
        text: qsTr("Partial results were kept. Undo moves the staging folder to Trash.")
    }
    ListView {
        objectName: "extractIssues"
        visible: panel.expanded && count > 0
        Layout.fillWidth: true
        Layout.preferredHeight: Math.min(120, contentHeight)
        model: panel.report.details || []
        clip: true
        keyNavigationEnabled: true
        activeFocusOnTab: true
        ScrollBar.vertical: ScrollBar {}
        delegate: Label {
            required property string modelData
            width: ListView.view.width - Theme.space2XL
            text: modelData
            textFormat: Text.PlainText
            color: Theme.onSurfaceVariant
            wrapMode: Text.WrapAnywhere
        }
    }
}
