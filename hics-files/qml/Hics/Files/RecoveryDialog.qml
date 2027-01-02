pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

Dialog {
    id: dialog
    required property var pathResolver
    readonly property string accessibleName: qsTr("Operation journal")
    readonly property var retainedHistory: {
        try {
            return JSON.parse(recovery.retained || '{"items":[],"total":0,"truncated":false}');
        } catch (error) {
            return ({
                        items: [],
                        total: 0,
                        truncated: false
                    });
        }
    }
    property bool hasCopyReport: false
    property bool restoringCopyReport: false
    property bool canLoadCopyReport: true
    property string copyReportLoadStatus: ""
    property bool copyReportLoadError: false
    signal cancelCopyReportLoadRequested
    signal loadCopyReportRequested
    signal copyReportRequested
    signal showDirectory(string directory)
    function parentDirectory(uri) {
        return pathResolver && typeof uri === "string" ? pathResolver.parentLocation(uri) : "";
    }
    property Item returnFocusItem
    property string confirmId: ""
    function restoreUnavailable(reason) {
        if (reason === "source already restored")
            return qsTr("The source has already been restored.");
        if (reason === "previous restore requires review")
            return qsTr("Review the previous restore attempt before trying again.");
        if (reason === "retained payload location is unconfirmed")
            return qsTr("The retained location is unknown; automatic restore is unavailable.");
        return qsTr("This record lacks the verified identities required for automatic restore.");
    }
    function warningText(flags) {
        const reasons = [];
        if (flags.xattrs_unsupported)
            reasons.push(qsTr(
                             "Some extended attributes were not preserved: the filesystem does not support them."));
        if (flags.selinux_denied)
            reasons.push(qsTr("Could not save the SELinux context: insufficient permissions."));
        if (flags.capabilities_denied)
            reasons.push(qsTr("Could not save file capabilities: insufficient permissions."));
        return reasons.join("\n");
    }
    property string requestedOperation: ""
    property bool locatingReview: false
    function openReview(op) {
        requestedOperation = op || "";
        open();
    }
    function revealRequested() {
        if (!opened || !locatingReview || recovery.busy)
            return;
        // History is oldest first. A new move can be beyond the first page.
        // Redirect at most once, without overriding later manual navigation.
        if (recovery.retainedOffset === 0 && retainedHistory.truncated &&
                !retainedHistory.items.some(entry => entry.op === requestedOperation)) {
            recovery.loadRetainedPage(50 * Math.floor((retainedHistory.total - 1) / 50));
            return;
        }
        locatingReview = false;
        for (let i = 0; i < retainedRows.count; ++i) {
            const row = retainedRows.itemAt(i);
            if (!row?.requested)
                continue;
            const flick = recoveryScroll.contentItem;
            const y = row.mapToItem(flick.contentItem, 0, 0).y;
            flick.contentY = Math.max(0, Math.min(flick.contentHeight - flick.height, y
                                                  - Theme.spaceM));
            return;
        }
    }
    // Start the read with the popup, without spending its progress budget
    // waiting for the opening transition.
    onAboutToShow: {
        confirmId = "";
        locatingReview = !!requestedOperation;
        if (requestedOperation)
            recovery.loadRetainedPage(0);
        else
            recovery.refresh();
    }
    // Escape and the close button must be available during the fade-in.
    onVisibleChanged: if (visible)
                          closeButton.forceActiveFocus()
    onOpened: Qt.callLater(revealRequested)
    onAboutToHide: recovery.cancelReview()
    onClosed: {
        locatingReview = false;
        requestedOperation = "";
        if (returnFocusItem)
            returnFocusItem.forceActiveFocus();
    }
    objectName: "recoveryDialog"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(700, parent ? parent.width - 32 : 700)
    height: Math.min(640, parent ? parent.height - 32 : 640)
    padding: Theme.dialogInset
    modal: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    font.family: Theme.fontFamily
    Connections {
        function onBusyChanged() {
            if (!recovery.busy && dialog.requestedOperation)
                Qt.callLater(dialog.revealRequested);
        }
        target: recovery
    }
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusDialog
        border.width: 1
        border.color: Theme.outline
    }
    header: Label {
        text: qsTr("Operation journal")
        font.pixelSize: Theme.fontDialogTitle
        color: Theme.mOnSurface
        padding: Theme.dialogInset
        bottomPadding: Theme.padM
    }
    signal sourceRestored(string operationId)
    RecoveryModel {
        id: recovery
        onRestoredOpChanged: if (restoredOp.length)
                                 dialog.sourceRestored(restoredOp)
        objectName: "recoveryModel"
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceM
        ToolbarButton {
            onClicked: dialog.copyReportRequested()
            objectName: "lastCopyReportButton"
            visible: dialog.hasCopyReport
            text: qsTr("Report on the last copy")
        }
        ToolbarButton {
            onClicked: {
                if (dialog.restoringCopyReport)
                    dialog.cancelCopyReportLoadRequested();
                else
                    dialog.loadCopyReportRequested();
            }
            objectName: "loadSavedCopyReportButton"
            visible: !dialog.hasCopyReport
            enabled: dialog.restoringCopyReport || dialog.canLoadCopyReport
            Accessible.description: dialog.restoringCopyReport ? qsTr("Reading report…") : ""
            text: dialog.restoringCopyReport ? qsTranslate("PropertiesDialog", "Cancel") : qsTr(
                                                   "Load saved report")
        }
        Label {
            objectName: "savedCopyReportLoadStatus"
            Layout.fillWidth: true
            visible: dialog.copyReportLoadStatus.length > 0
            text: dialog.copyReportLoadStatus
            color: dialog.copyReportLoadError ? Theme.error : Theme.mOnSurfaceVariant
            textFormat: Text.PlainText
            wrapMode: Text.Wrap
            maximumLineCount: 4
            elide: Text.ElideRight
            Accessible.name: text
        }
        Label {
            id: recoveryDiagnostic
            padding: Theme.spaceXS
            Layout.fillWidth: true
            visible: recovery.error.length > 0
            text: recovery.error
            wrapMode: Text.Wrap
            maximumLineCount: 3
            elide: Text.ElideRight
            color: Theme.mError
            textFormat: Text.PlainText
            activeFocusOnTab: truncated
            background: Rectangle {
                color: "transparent"
                radius: Theme.radiusSmall
                border.width: parent.activeFocus ? Theme.focusStrokeWidth : 0
                border.color: Theme.focusRingColor
            }
            MetadataTip {
                limitLines: false
                visible: recoveryDiagnostic.visible && (recoveryErrorHover.hovered || recoveryDiagnostic.activeFocus)
                text: recoveryDiagnostic.text
            }
            HoverHandler {
                id: recoveryErrorHover
            }
        }
        Label {
            id: restoreDiagnostic
            padding: Theme.spaceXS
            objectName: "retainedRestoreStatus"
            Layout.fillWidth: true
            visible: recovery.restoreStatus.length > 0
            text: recovery.restoreStatus
            wrapMode: Text.Wrap
            maximumLineCount: 3
            elide: Text.ElideRight
            color: Theme.primary
            textFormat: Text.PlainText
            activeFocusOnTab: truncated
            background: Rectangle {
                color: "transparent"
                radius: Theme.radiusSmall
                border.width: parent.activeFocus ? Theme.focusStrokeWidth : 0
                border.color: Theme.focusRingColor
            }
            MetadataTip {
                limitLines: false
                visible: restoreDiagnostic.visible && (restoreStatusHover.hovered || restoreDiagnostic.activeFocus)
                text: restoreDiagnostic.text
            }
            HoverHandler {
                id: restoreStatusHover
            }
        }
        Label {
            objectName: "reviewJournalProgress"
            visible: recovery.busy
            text: qsTr("Reading and writing the journal…")
            color: Theme.mOnSurface
        }
        RowLayout {
            Layout.fillWidth: true
            visible: dialog.retainedHistory.total > 0
            ToolbarButton {
                onClicked: recovery.loadRetainedPage(Math.max(0, recovery.retainedOffset - 50))
                objectName: "retainedPreviousPage"
                text: qsTr("Previous")
                enabled: !recovery.busy && recovery.retainedOffset > 0
            }
            Label {
                Layout.fillWidth: true
                //: %1 is the current count or position, %Ln the total number of entries.
                text: qsTr("Shown: %1 of %Ln", "", Number(dialog.retainedHistory.total) || 0).arg(
                          Format.number(dialog.retainedHistory.items.length))
                color: Theme.mOnSurfaceVariant
                wrapMode: Text.Wrap
            }
            ToolbarButton {
                onClicked: recovery.loadRetainedPage(recovery.retainedOffset + 50)
                objectName: "retainedNextPage"
                text: qsTr("Next")
                enabled: !recovery.busy && dialog.retainedHistory.truncated
            }
        }
        ScrollView {
            id: recoveryScroll
            objectName: "recoveryScroll"
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            contentWidth: availableWidth
            ColumnLayout {
                width: recoveryScroll.availableWidth
                Label {
                    Layout.fillWidth: true
                    text: recovery.entries === "[]" && recovery.warnings === "[]" ? qsTr(
                                                                                        "Unfinished operations and metadata warnings are shown here.") :
                                                                                    recovery.entries
                                                                                    === "[]" ? qsTr(
                                                                                                   "Warnings are kept in the history. Check the listed metadata; a completed operation cannot be confirmed again.") :
                                                                                               qsTr("Check the files yourself. Confirming releases the operation lock and keeps the history; it does not mean the operation succeeded. Files are not modified; no cancellation operation is created.")
                    wrapMode: Text.Wrap
                    color: Theme.mOnSurface
                    textFormat: Text.PlainText
                }
                Repeater {
                    model: recovery.entries.length ? JSON.parse(recovery.entries).filter(entry
                                                                                         => entry.retirement
                                                                                            !== "retained_source") :
                                                     []
                    delegate: Frame {
                        id: row
                        required property var modelData
                        Layout.fillWidth: true
                        padding: Theme.padM
                        background: Rectangle {
                            color: Theme.surfaceContainer
                            radius: Theme.radiusMedium
                        }
                        ColumnLayout {
                            width: parent.width
                            Label {
                                objectName: "pendingOperationTitle"
                                Layout.fillWidth: true
                                text: dialog.operationTitle(row.modelData)
                                textFormat: Text.PlainText
                                wrapMode: Text.Wrap
                                color: Theme.mOnSurface
                                font.bold: true
                            }
                            Label {
                                Layout.fillWidth: true
                                text: row.modelData.op + "\n" + row.modelData.started + "\n" + (
                                          row.modelData.source ? row.modelData.source + "\n→ " :
                                                                 "") + row.modelData.target
                                wrapMode: Text.WrapAnywhere
                                textFormat: Text.PlainText
                                color: Theme.mOnSurface
                            }
                            Label {
                                Layout.fillWidth: true
                                //: %Ln is the number of journaled steps, not confirmed changes.
                                text: qsTr("Steps written: %Ln. Outcome not confirmed.", "", Number(
                                               row.modelData.completed_steps) || 0)
                                wrapMode: Text.Wrap
                                color: Theme.mOnSurfaceVariant
                            }
                            Label {
                                Layout.fillWidth: true
                                visible: !!row.modelData.restore_claim
                                //: %1 is a folder or file location. Preserve its spelling.
                                text: qsTr("Recovery claim recorded before restore: %1").arg(
                                          row.modelData.restore_claim || "")
                                wrapMode: Text.WrapAnywhere
                                textFormat: Text.PlainText
                                color: Theme.mOnSurfaceVariant
                            }
                            Label {
                                Layout.fillWidth: true
                                visible: !!row.modelData.restore_result
                                         && row.modelData.restore_result.status === "unknown"
                                text: row.modelData.restore_result
                                      && row.modelData.restore_result.confirmed ?
                                          //: %1 is a folder or file location. Preserve its spelling.
                                          qsTr("Last observed location: %1").arg(Format.displayPath(
                                                                                     row.modelData.restore_result.confirmed)) :
                                          qsTr("The restore outcome is unknown. Check the original, retained and recorded claim locations; no rollback is assumed.")
                                wrapMode: Text.WrapAnywhere
                                textFormat: Text.PlainText
                                color: Theme.mOnSurface
                            }
                            Flow {
                                Layout.fillWidth: true
                                spacing: Theme.spaceM
                                ToolbarButton {
                                    onClicked: dialog.showDirectory(dialog.parentDirectory(
                                                                        row.modelData.source))
                                    objectName: "showRecoverySource"
                                    text: qsTr("Show source folder")
                                    enabled: dialog.parentDirectory(row.modelData.source).length > 0
                                }
                                ToolbarButton {
                                    onClicked: dialog.showDirectory(dialog.parentDirectory(
                                                                        row.modelData.target))
                                    objectName: "showRecoveryDestination"
                                    text: qsTr("Show destination folder")
                                    enabled: dialog.parentDirectory(row.modelData.target).length > 0
                                }
                            }
                            ToolbarButton {
                                onClicked: {
                                    if (dialog.confirmId === row.modelData.op) {
                                        dialog.confirmId = "";
                                        recovery.acknowledge(row.modelData.op);
                                    } else
                                        dialog.confirmId = row.modelData.op;
                                }
                                objectName: "reviewOperationButton"
                                text: dialog.confirmId === row.modelData.op ? qsTr(
                                                                                  "Confirm review") :
                                                                              qsTr("I checked the result…")
                                enabled: !recovery.busy
                            }
                        }
                    }
                }
                Label {
                    Layout.fillWidth: true
                    visible: dialog.retainedHistory.total > 0
                    text: qsTr("Retained source data")
                    font.bold: true
                    color: Theme.mOnSurface
                }
                Label {
                    Layout.fillWidth: true
                    visible: dialog.retainedHistory.total > 0
                    text: qsTr(
                              "Review keeps the retained data. Restore is available only for records with verified identities and never replaces an existing source. Permanent purge is available only after review and revalidates the pinned identities before deletion.")
                    wrapMode: Text.Wrap
                    color: Theme.mOnSurfaceVariant
                }
                Repeater {
                    id: retainedRows
                    model: dialog.retainedHistory.items
                    delegate: Frame {
                        id: retainedRow
                        required property var modelData
                        readonly property bool requested: !!dialog.requestedOperation
                                                          && dialog.requestedOperation
                                                          === modelData.op
                        objectName: "retainedSourceRow"
                        Layout.fillWidth: true
                        padding: Theme.spaceM
                        background: Rectangle {
                            color: Theme.surfaceContainer
                            radius: Theme.radiusMedium
                            border.width: retainedRow.requested ? 2 : 0
                            border.color: Theme.primary
                        }
                        ColumnLayout {
                            width: parent.width
                            Label {
                                Layout.fillWidth: true
                                text: retainedRow.modelData.purged ? qsTr(
                                                                         "Retained payload permanently purged; destination copy kept") :
                                                                     retainedRow.modelData.restored
                                                                     ? qsTr("Source restored; destination copy kept") :
                                                                       retainedRow.modelData.reviewed
                                                                       ? qsTr("Reviewed; retained data kept") :
                                                                         qsTr("Review required")
                                color: Theme.mOnSurface
                                font.bold: true
                                wrapMode: Text.Wrap
                            }
                            Label {
                                Layout.fillWidth: true
                                //: %1 is a folder or file location. Preserve its spelling.
                                text: qsTr("Original source: %1").arg(Format.displayPath(
                                                                          retainedRow.modelData.source))
                                color: Theme.mOnSurface
                                textFormat: Text.PlainText
                                wrapMode: Text.WrapAnywhere
                            }
                            Label {
                                Layout.fillWidth: true
                                //: %1 is a folder or file location. Preserve its spelling.
                                text: qsTr("Intended location: %1").arg(Format.displayPath(
                                                                            retainedRow.modelData.intended_payload))
                                color: Theme.mOnSurfaceVariant
                                textFormat: Text.PlainText
                                wrapMode: Text.WrapAnywhere
                            }
                            Label {
                                objectName: "retainedConfirmedPath"
                                Layout.fillWidth: true
                                text: retainedRow.modelData.payload ?
                                          //: %1 is a folder or file location. Preserve its spelling.
                                          qsTr("Location observed during the operation: %1").arg(
                                              Format.displayPath(retainedRow.modelData.payload)) :
                                          qsTr("The retained location was not confirmed. The intended path is not proof of where the data is now.")
                                color: Theme.mOnSurface
                                textFormat: Text.PlainText
                                wrapMode: Text.WrapAnywhere
                            }
                            Label {
                                Layout.fillWidth: true
                                visible: !retainedRow.modelData.can_restore &&
                                         !retainedRow.modelData.restored &&
                                         !retainedRow.modelData.purged
                                text: dialog.restoreUnavailable(
                                          retainedRow.modelData.restore_unavailable_reason)
                                color: Theme.mOnSurfaceVariant
                                wrapMode: Text.Wrap
                                textFormat: Text.PlainText
                            }
                            Flow {
                                Layout.fillWidth: true
                                spacing: Theme.spaceM
                                ToolbarButton {
                                    onClicked: dialog.showDirectory(dialog.parentDirectory(
                                                                        retainedRow.modelData.payload))
                                    objectName: "showRetainedFolder"
                                    text: qsTr("Show retained folder")
                                    visible: !retainedRow.modelData.restored &&
                                             !retainedRow.modelData.purged
                                    enabled: !recovery.busy && !!retainedRow.modelData.payload
                                }
                                ToolbarButton {
                                    onClicked: {
                                        const id = "restore:" + retainedRow.modelData.op;
                                        if (dialog.confirmId === id) {
                                            dialog.confirmId = "";
                                            recovery.restoreRetained(retainedRow.modelData.op);
                                        } else
                                            dialog.confirmId = id;
                                    }
                                    objectName: "restoreRetainedSource"
                                    visible: !retainedRow.modelData.restored &&
                                             !retainedRow.modelData.purged
                                    enabled: !recovery.busy && !recovery.error.length && !
                                             !retainedRow.modelData.can_restore
                                    text: dialog.confirmId === "restore:"
                                          + retainedRow.modelData.op ? qsTr(
                                                                           "Confirm source restore") :
                                                                       qsTr("Restore source…")
                                }
                                ToolbarButton {
                                    onClicked: dialog.showDirectory(dialog.parentDirectory(
                                                                        retainedRow.modelData.source))
                                    objectName: "showRestoredSource"
                                    visible: !!retainedRow.modelData.restored
                                    text: qsTr("Show restored source folder")
                                }
                                ToolbarButton {
                                    onClicked: {
                                        const id = "purge:" + retainedRow.modelData.op;
                                        if (dialog.confirmId === id) {
                                            dialog.confirmId = "";
                                            recovery.purgeRetained(retainedRow.modelData.op);
                                        } else
                                            dialog.confirmId = id;
                                    }
                                    objectName: "purgeRetainedSource"
                                    visible: !retainedRow.modelData.restored &&
                                             !retainedRow.modelData.purged && !
                                             !retainedRow.modelData.can_purge
                                    enabled: !recovery.busy && !recovery.error.length
                                    text: dialog.confirmId === "purge:" + retainedRow.modelData.op
                                          ? qsTr("Confirm permanent purge") : qsTr(
                                                "Purge retained source…")
                                }
                                ToolbarButton {
                                    onClicked: {
                                        if (dialog.confirmId === retainedRow.modelData.op) {
                                            dialog.confirmId = "";
                                            recovery.acknowledge(retainedRow.modelData.op);
                                        } else
                                            dialog.confirmId = retainedRow.modelData.op;
                                    }
                                    objectName: "reviewRetainedSource"
                                    visible: !retainedRow.modelData.reviewed
                                    enabled: !recovery.busy && !recovery.error.length
                                    text: dialog.confirmId === retainedRow.modelData.op ? qsTr(
                                                                                              "Confirm review") :
                                                                                          qsTr("I checked the result…")
                                }
                            }
                        }
                    }
                }
                Repeater {
                    model: recovery.warnings.length ? JSON.parse(recovery.warnings) : []
                    delegate: Frame {
                        id: warningRow
                        required property var modelData
                        objectName: "copyWarningRow"
                        Layout.fillWidth: true
                        padding: Theme.padM
                        background: Rectangle {
                            color: Theme.surfaceContainer
                            radius: Theme.radiusMedium
                        }
                        ColumnLayout {
                            width: parent.width
                            Label {
                                Layout.fillWidth: true
                                text: warningRow.modelData.kind === "directory_metadata" ? qsTr(
                                                                                               "Folder metadata saved with warnings") :
                                                                                           warningRow.modelData.kind
                                                                                           === "copy_symlink"
                                                                                           ? qsTr("Link copied with warnings") :
                                                                                             qsTr("Copied with warnings")
                                font.bold: true
                                wrapMode: Text.Wrap
                                color: Theme.mOnSurface
                            }
                            Label {
                                Layout.fillWidth: true
                                text: Format.displayLocation(warningRow.modelData.target) + "\n"
                                      + warningRow.modelData.completed
                                textFormat: Text.PlainText
                                wrapMode: Text.WrapAnywhere
                                color: Theme.mOnSurface
                            }
                            Label {
                                objectName: "copyWarningReasons"
                                Layout.fillWidth: true
                                text: dialog.warningText(warningRow.modelData.warnings)
                                textFormat: Text.PlainText
                                wrapMode: Text.Wrap
                                color: Theme.mOnSurfaceVariant
                            }
                            Label {
                                Layout.fillWidth: true
                                text: warningRow.modelData.kind === "directory_metadata" ? qsTr(
                                                                                               "Operation finished; the listed metadata needs review.") :
                                                                                           warningRow.modelData.kind
                                                                                           === "copy_symlink"
                                                                                           ? qsTr("Link text saved; the listed metadata needs review.") :
                                                                                             qsTr("Data copied; the listed metadata needs review.")
                                wrapMode: Text.Wrap
                                color: Theme.mOnSurface
                            }
                        }
                    }
                }
                Label {
                    visible: !recovery.busy && !recovery.error.length && recovery.entries === "[]"
                             && recovery.warnings === "[]" && dialog.retainedHistory.total === 0
                    text: qsTr("No unfinished operations or warnings")
                    color: Theme.mOnSurface
                }
            }
        }
    }
    footer: Item {
        implicitHeight: Theme.scaled(64)
        RowLayout {
            anchors.fill: parent
            anchors.margins: Theme.padM
            ToolbarButton {
                onClicked: {
                    dialog.confirmId = "";
                    recovery.refresh();
                }
                text: qsTr("Refresh")
                enabled: !recovery.busy
            }
            Item {
                Layout.fillWidth: true
            }
            ToolbarButton {
                id: closeButton
                onClicked: dialog.close()
                objectName: "reviewJournalClose"
                text: qsTr("Close")
            }
        }
    }
    enter: Transition {
        NumberAnimation {
            property: "opacity"
            from: 0
            to: 1
            duration: Motion.popupEffectsDuration
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Motion.popupEffectsCurve
        }
    }
    exit: Transition {
        NumberAnimation {
            property: "opacity"
            from: 1
            to: 0
            duration: Motion.popupEffectsDuration
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Motion.popupEffectsCurve
        }
    }
    function operationTitle(entry) {
        if (entry.retirement === "restore_source")
            return qsTr("Source restoration");
        switch (entry.kind) {
        case "trash":
            return qsTr("Move to Trash");
        case "restore_trash":
            return qsTr("Restore from Trash");
        case "delete_permanent":
            return qsTr("Permanent deletion");
        case "permissions":
            return qsTr("Permission change");
        case "user_metadata":
            return qsTr("Tags and file metadata");
        case "batch_rename":
            return qsTr("Batch rename");
        case "directory_metadata":
            return qsTr("Folder metadata");
        case "copy_symlink":
            return qsTr("Symbolic link copy");
        case "hardlink":
            return qsTr("Hard link");
        case "mkdir":
            return qsTr("Folder creation");
        case "create_file":
            return qsTr("File creation");
        case "rename":
            return qsTr("Rename");
        case "copy":
            return qsTr("File copy");
        case "copy_unsafe":
            return qsTr("Direct copy without staging");
        default:
            return qsTr("Unknown operation");
        }
    }
}
