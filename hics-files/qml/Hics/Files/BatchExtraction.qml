pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

Dialog {
    id: dialog
    required property var owner
    property string phase: ""
    property var rows: []
    property int validCount: 0
    property int saved: 0
    property int failed: 0
    readonly property bool finished: ["done", "cancelled", "error"].includes(phase)
    readonly property var current: rows[archives.currentIndex] || null
    signal published
    function start(snapshot: string): void {
        if (visible)
            return;
        rows = [];
        statuses.clear();
        validCount = saved = failed = 0;
        flatten.checked = true;
        phase = owner.planBatchExtraction(snapshot) ? "planning" : "error";
        open();
    }
    function display(uri: string): string {
        try {
            return decodeURIComponent(uri.replace(/^file:\/\//, ""));
        } catch (e) {
            return uri;
        }
    }
    function statusText(code: string): string {
        switch (code) {
        case "running": return qsTr("Extracting…");
        case "saved": return qsTr("Extracted");
        case "failed": return qsTr("Extraction not confirmed");
        case "invalid": return qsTr("Cannot plan this archive");
        default: return finished ? qsTr("Not started") : qsTr("Planned");
        }
    }
    function pathAt(index: int): string {
        if (!current)
            return "";
        const skip = flatten.checked && !!current.root;
        const path = current.paths[index + (skip ? 1 : 0)] || "";
        return skip ? path.slice(current.root.length + 1) : path;
    }
    objectName: "batchExtraction"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(900), parent.width - Theme.spaceL)
    height: Math.min(Theme.scaled(620), parent.height - Theme.spaceL)
    padding: Theme.spaceL
    modal: true
    closePolicy: Popup.NoAutoClose
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        border.color: Theme.outline
        radius: Theme.radiusDialog
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceM
        Label {
            Layout.fillWidth: true
            color: Theme.onSurface
            font.pixelSize: Theme.fontHeadline
            text: qsTr("Extract archives into separate folders")
            wrapMode: Text.Wrap
        }
        Label {
            Layout.fillWidth: true
            color: dialog.phase === "ready" && dialog.failed ? Theme.error : Theme.onSurfaceVariant
            text: dialog.phase === "planning" ? qsTr("Checking archive contents…") :
                  dialog.phase === "error" ? qsTr("Cannot prepare the full plan. Try a smaller local selection.") :
                  dialog.phase === "ready" && !dialog.validCount ? qsTr("None of the selected archives can be extracted.") :
                  //: %1 is the count of archives excluded from the plan.
                  dialog.phase === "ready" && dialog.failed ? qsTr("Cannot extract: %1. Continue with the remaining archives or cancel.").arg(dialog.failed) :
                  dialog.phase === "ready" ? qsTr("Select an archive to inspect all output paths. Existing folders are never merged.") :
                  dialog.phase === "cancelled" ? qsTr("Stopped. Completed folders were kept.") :
                  //: %1 confirmed folders, %2 failures, %3 selected archives.
                  qsTr("Extracted %1 · Unconfirmed or skipped %2 · Total %3").arg(dialog.saved).arg(dialog.failed).arg(dialog.rows.length)
            wrapMode: Text.Wrap
        }
        ToolbarButton {
            id: flatten
            objectName: "batchOmitRoot"
            checkable: true
            enabled: dialog.phase === "ready"
            visible: dialog.rows.some(row => !!row.root)
            text: qsTr("Skip a single enclosing folder")
            symbol: checked ? "check_box" : "check_box_outline_blank"
        }
        GridLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            columns: dialog.width < Theme.scaled(640) ? 1 : 2
            ReviewList {
                id: archives
                onCurrentIndexChanged: if (files) Qt.callLater(files.resetPosition)
                objectName: "batchArchiveRows"
                Layout.fillWidth: true
                Layout.preferredWidth: 1
                Layout.fillHeight: true
                Layout.preferredHeight: 1
                clip: true
                spacing: Theme.spaceXS
                model: statuses
                ScrollBar.vertical: ScrollBar {}
                delegate: ToolbarButton {
                    id: archive
                    required property int index
                    required property string code
                    onClicked: archives.currentIndex = index
                    objectName: "batchArchive" + index
                    width: archives.width - Theme.spaceM
                    checked: ListView.isCurrentItem
                    wrapText: true
                    textAlignment: Text.AlignLeft
                    text: dialog.display(dialog.rows[index].source) + "\n" + dialog.statusText(code)
                }
            }
            ColumnLayout {
                Layout.fillWidth: true
                Layout.preferredWidth: 1
                Layout.fillHeight: true
                Layout.preferredHeight: 1
                Label {
                    objectName: "batchOutputFolder"
                    Layout.fillWidth: true
                    color: Theme.primary
                    textFormat: Text.PlainText
                    wrapMode: Text.WrapAnywhere
                    text: dialog.current?.target ? dialog.display(dialog.current.target) : ""
                }
                ReviewList {
                    id: files
                    markCurrent: true
                    onModelChanged: Qt.callLater(resetPosition)
                    objectName: "batchOutputPaths"
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    model: dialog.current ? dialog.current.paths.length - (flatten.checked && dialog.current.root ? 1 : 0) : 0
                    ScrollBar.vertical: ScrollBar {}
                    delegate: Label {
                        required property int index
                        width: files.width - Theme.spaceM
                        textFormat: Text.PlainText
                        wrapMode: Text.WrapAnywhere
                        color: Theme.onSurface
                        text: dialog.pathAt(index)
                    }
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            ToolbarButton {
                onClicked: dialog.finished ? dialog.close() : dialog.owner.stopArchive()
                objectName: "batchExtractClose"
                text: dialog.finished ? qsTr("Close") : qsTr("Cancel")
            }
            Item { Layout.fillWidth: true }
            ToolbarButton {
                onClicked: {
                    dialog.phase = "running";
                    dialog.owner.confirmBatchExtraction(flatten.checked);
                }
                objectName: "batchExtractConfirm"
                visible: dialog.phase === "ready"
                enabled: dialog.validCount > 0
                //: %1 number of archives passing preflight.
                text: qsTr("Extract %1 archives").arg(dialog.validCount)
                symbol: "folder_zip"
            }
        }
    }
    ListModel { id: statuses }
    Connections {
        function onBatchExtractionUpdate(raw) {
            const update = JSON.parse(raw);
            if (update.phase === "step") {
                statuses.setProperty(update.index, "code", update.status);
                if (update.status === "saved")
                    ++dialog.saved;
                if (update.status === "failed")
                    ++dialog.failed;
                return;
            }
            if (update.phase === "ready") {
                dialog.rows = update.rows;
                for (const row of dialog.rows) {
                    statuses.append({code: row.status || "planned"});
                    if (row.target)
                        ++dialog.validCount;
                    else
                        ++dialog.failed;
                }
                archives.currentIndex = 0;
            }
            dialog.phase = update.phase;
            if (dialog.finished && dialog.saved)
                dialog.published();
        }
        target: dialog.owner
    }
}
