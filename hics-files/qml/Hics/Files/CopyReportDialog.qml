pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

Dialog {
    id: dialog
    required property var copyJob
    readonly property bool linkReport: !!summary.symbolicLinks || !!summary.hardlinks
    readonly property string accessibleName: linkReport ? qsTr("Link creation report") : qsTr(
                                                              "Copy report")
    readonly property int skippedCount: summary.skipped || 0
    readonly property int errorCount: summary.errors ?? summary.failed
    property Item returnFocusItem
    property bool showResults: false
    property bool exportFailed: false
    property bool undoArmed: false
    property int pageIndex: 0
    readonly property var pageData: showResults && visible && copyJob.reportPage.length ? JSON.parse(
                                                                                              copyJob.reportPage) :
                                                                                          ({
                                                                                               page: 0,
                                                                                               pages: 1,
                                                                                               count: 0,
                                                                                               query: "",
                                                                                               rows: []
                                                                                           })
    readonly property bool searchPending: showResults && visible && (searchDelay.running
                                                                     || reportSearch.inputMethodComposing
                                                                     || copyJob.reportLoading || (
                                                                         !copyJob.reportPageError.length
                                                                         && pageData.query
                                                                         !== reportSearch.text))
    readonly property var summary: copyJob.reportSummary.length ? JSON.parse(copyJob.reportSummary) :
                                                                  ({
                                                                       total: 0,
                                                                       processed: 0,
                                                                       copied: 0,
                                                                       failed: 0,
                                                                       warnings: 0,
                                                                       error: ""
                                                                   })
    signal showDirectory(string directory)
    function copyErrorList() {
        if (opened && copyJob.reportErrors.length)
            exportFailed = !cutLifecycle.copyReportErrors(copyJob.reportErrors);
    }
    function loadPage(index) {
        if (reportSearch.inputMethodComposing)
            return;
        searchDelay.stop();
        pageIndex = index;
        copyJob.searchReportPage(index, problems.checked, reportSearch.text);
    }
    function statusText(row) {
        if (row.uncertain)
            return qsTr("Outcome not confirmed");
        switch (row.status) {
        case "ok":
            return dialog.linkReport ? qsTr("Link created") : qsTr("Copied");
        case "warning":
            return qsTr("Warning");
        case "cancelled":
            return qsTr("Cancelled");
        case "skipped":
            return qsTr("Skipped");
        case "unprocessed":
            return qsTr("Not processed");
        default:
            return qsTr("Error");
        }
    }
    function fullText(row) {
        //: %1 is a folder or file location. Preserve its spelling.
        const lines = [row.detail || "", "", qsTr("Source: %1").arg(Format.displayPath(row.uri))];
        //: %1 is a folder or file location. Preserve its spelling.
        if (row.targetUri)
            lines.push(qsTr("Destination: %1").arg(Format.displayPath(row.targetUri)));
        //: %1 is the operation identifier.
        if (row.operationId)
            lines.push(qsTr("Operation: %1").arg(row.operationId));
        if (row.holeBytes !== undefined && row.dataBytes !== undefined) {
            //: %1 and %2 are localized amounts of data and skipped sparse ranges.
            lines.push(qsTr("Transferred data: %1 · Holes: %2").arg(Format.dataSizeText(
                                                                        row.dataBytes)).arg(
                           Format.dataSizeText(row.holeBytes)));
        }
        //: %1 is a localized storage amount including the unit.
        if (row.logicalBytes !== undefined)
            lines.push(qsTr("Data size: %1").arg(Format.dataSizeText(typeof row.logicalBytes
                                                                     === "string"
                                                                     ? row.logicalBytes : "")
                                                 || qsTr("Unavailable")));
        if (row.metadataWarnings) {
            if (row.metadataWarnings.nfsServerDenied && row.nfsInDetail !== true)
                lines.push(qsTr("The NFS server restricts changes to file metadata."));
            if (row.metadataWarnings.xattrsUnsupported)
                lines.push(qsTr(
                               "Extended attributes were not preserved: the filesystem does not support them."));
            if (row.metadataWarnings.selinuxDenied)
                lines.push(qsTr(
                               "Saving the SELinux context is denied by the current permissions."));
            if (row.metadataWarnings.capabilitiesDenied)
                lines.push(qsTr("Saving file capabilities is denied by the current permissions."));
            if (row.metadataWarnings.ownerDenied)
                lines.push(qsTr(
                               "The file owner could not be preserved: the filesystem refused the ownership change."));
            if (row.metadataWarnings.specialBitsCleared)
                lines.push(qsTr(
                               "Set-user-ID and set-group-ID bits were removed because the final owner differs from the source."));
        }
        if (row.completedSteps) {
            //: The numerus argument counts entries in this operation or view. Use the plural forms of the target language.
            lines.push("", qsTr("Tree steps completed: %Ln", "", Number(row.completedStepCount
                                                                        || row.completedSteps.length)
                                || 0));
            for (const step of row.completedSteps)
                lines.push(step.operationId + " → " + Format.displayPath(step.targetUri));
            if (row.completedStepCount > row.completedSteps.length)
                lines.push(qsTr(
                               "The first 25 steps are shown. The full list is in the saved JSON report."));
        }
        return lines.join("\n");
    }
    Shortcut {
        sequence: "Alt+PgUp"
        enabled: dialog.activeFocus && previousPage.visible && previousPage.enabled && !reportSearchPaste.confirmationBlocked
        onActivated: previousPage.click()
    }
    Shortcut {
        sequence: "Alt+PgDown"
        enabled: dialog.activeFocus && nextPage.visible && nextPage.enabled && !reportSearchPaste.confirmationBlocked
        onActivated: nextPage.click()
    }
    onOpened: {
        reportScroll.rewind();
        statusScroll.rewind();
        locationScroll.rewind();
        exportFailed = false;
        summaryDetails.checked = false;
        showResults = false;
        closeReport.forceActiveFocus();
    }
    onAboutToShow: undoArmed = false
    onAboutToHide: {
        searchDelay.stop();
        copyJob.cancelReportPage();
        reportSearchPaste.invalidateScope();
        undoArmed = false;
    }
    onClosed: if (returnFocusItem)
                  returnFocusItem.forceActiveFocus()
    objectName: "copyReportDialog"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(700, parent ? parent.width - Theme.space3XL : 700)
    height: Math.min(showResults ? 680 : implicitHeight, 680,
                     parent ? parent.height - Theme.space3XL : 680)
    padding: Theme.space2XL
    modal: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.blobLargeRadius
        border.color: Theme.outline
        border.width: 1
    }
    header: Label {
        text: dialog.accessibleName
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontLarge
        padding: Theme.space2XL
        bottomPadding: Theme.spaceM
        color: Theme.mOnSurface
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceS
        Label {
            visible: !dialog.showResults
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontLarge
            font.weight: Font.DemiBold
            Layout.fillWidth: true
            objectName: "copyOutcome"
            text: dialog.summary.unconfirmed || dialog.summary.uncertainDirect ?
                      qsTranslate("OperationCenter", "Result unconfirmed. Check the destination before trying again.") :
                  dialog.summary.phase === 4 && dialog.linkReport ? qsTr(
                                                                        "Cancelled. Created links are kept.") :
                                                                    dialog.summary.phase === 4
                                                                    ? qsTr("Job cancelled. Completed copies are kept.") :
                                                                      dialog.summary.phase === 5
                                                                      ? qsTr("Operations stopped. The reason is listed below.") :
                                            dialog.errorCount > 0 ? qsTr("Finished with errors.") :
                                            dialog.skippedCount > 0 ? qsTr("Finished with skipped items.") :
                                            dialog.linkReport ? qsTr("Link creation finished.") :
                                                                qsTr("Copy finished.")
            color: dialog.summary.unconfirmed || dialog.errorCount > 0 || dialog.summary.phase === 5 ? Theme.error :
                                                                        Theme.mOnSurface
            wrapMode: Text.Wrap
        }
        Label {
            objectName: "copyReportSummary"
            Layout.fillWidth: true
            text: {
                const remaining = Format.number(Math.max(0, dialog.summary.total - dialog.summary.processed));
                const errors = Format.number(dialog.errorCount);
                const warnings = Format.number(dialog.summary.warnings);
                //: %1 links, %2 errors, %3 warnings, %4 unprocessed items.
                const totals = dialog.linkReport ? qsTr(
                    "Links created: %1 · Errors: %2 · Warnings: %3 · Not processed: %4").arg(
                    Format.number(dialog.summary.copied)).arg(errors).arg(warnings).arg(remaining) :
                    //: %Ln copies, %1 errors, %2 warnings, %3 unprocessed items.
                    qsTr("Copied: %Ln · Errors: %1 · Warnings: %2 · Not processed: %3", "",
                         Number(dialog.summary.copied) || 0).arg(errors).arg(warnings).arg(remaining);
                return !dialog.skippedCount ? totals : totals + " · " +
                    qsTranslate("CopyDialog", "Skipped: %1").arg(Format.number(dialog.skippedCount));
            }
            color: Theme.mOnSurface
            wrapMode: Text.Wrap
        }

        Label {
            Layout.fillWidth: true
            visible: dialog.exportFailed || (dialog.summary.failed > 0 &&
                                             !dialog.copyJob.reportErrors.length)
            text: dialog.exportFailed ? qsTr("Could not copy errors. Try again.") : qsTr(
                                            "The error list exceeds 4 MiB. Save the full report instead.")
            color: Theme.error
            wrapMode: Text.Wrap
            Accessible.role: Accessible.AlertMessage
        }
        DocumentScroll {
            id: reportScroll
            Layout.preferredHeight: reportDetails.implicitHeight
            objectName: "copyReportScroll"
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumHeight: dialog.parent && dialog.parent.height < 600 ? 24 : 80
            visible: !dialog.showResults
            contentWidth: availableWidth
            clip: true
            ColumnLayout {
                FormFocus { viewport: reportScroll.contentItem }
                id: reportDetails
                width: reportScroll.availableWidth
                spacing: Theme.spaceS
                RowLayout {
                    Layout.fillWidth: true
                    spacing: Theme.spaceS
                    ToolbarButton {
                        onClicked: dialog.copyErrorList()
                        objectName: "copyReportErrors"
                        Layout.minimumHeight: Theme.touchTargetSize
                        visible: dialog.copyJob.reportErrors.length > 0
                        text: dialog.skippedCount ? qsTr("Copy issues") : qsTr("Copy error list")
                        wrapText: true
                        symbol: "content_copy"
                        contentColor: Theme.onPrimaryContainer
                        background: Rectangle {
                            color: parent.down || parent.hovered ? Theme.secondaryContainer :
                                                                   Theme.primaryContainer
                            radius: parent.down ? Theme.radiusMedium : height / 2
                            border.color: parent.activeFocus ? Theme.focusRingColor : "transparent"
                            border.width: Theme.focusStrokeWidth
                            Behavior on radius {
                                enabled: Motion.effectsEnabled
                                NumberAnimation {
                                    duration: Motion.pressDuration
                                    easing.type: Easing.BezierSpline
                                    easing.bezierCurve: Motion.pressCurve
                                }
                            }
                        }
                    }
                    ToolbarButton {
                        id: summaryDetails
                        objectName: "copyReportExplanation"
                        Layout.minimumHeight: Theme.touchTargetSize
                        checkable: true
                        text: checked ? qsTr("Hide details") : qsTr("Details")
                        symbol: checked ? "expand_less" : "expand_more"
                        wrapText: true
                    }
                    Item { Layout.fillWidth: true }
                }
                CopyableMessage {
                    Layout.fillWidth: true
                    visible: dialog.summary.error.length > 0
                    text: dialog.summary.error
                    textFormat: Text.PlainText
                    padding: Theme.spaceM
                    color: Theme.onErrorContainer
                    Accessible.role: Accessible.AlertMessage
                    background: Rectangle {
                        color: Theme.errorContainer
                        radius: Theme.radiusMedium
                    }
                    wrapMode: Text.Wrap
                }
                Label {
                    visible: summaryDetails.checked
                    Layout.fillWidth: true
                    text: qsTr(
                              "The last available report. It stays available after the dialog closes until the next job finishes. A saved report can be loaded from the operation journal after a restart.")
                    color: Theme.mOnSurfaceVariant
                    wrapMode: Text.Wrap
                }
                Label {
                    visible: summaryDetails.checked
                    Layout.fillWidth: true
                    text: qsTr(
                              "The JSON report contains every result, full failure reasons and exact URIs, including names that do not fit the preview list. Saving replaces only the app's previously exported report.")
                    color: Theme.mOnSurfaceVariant
                    wrapMode: Text.Wrap
                }
            }
        }
        RowLayout {
            onVisibleChanged: if (!visible && reportSearchPaste)
                                  reportSearchPaste.invalidateScope()
            Layout.fillWidth: true
            visible: dialog.showResults
            ToolbarButton {
                id: problems
                onToggled: if (dialog.showResults)
                               dialog.loadPage(0)
                objectName: "copyReportProblems"
                text: qsTr("Problems")
                checkable: true
                Accessible.description: qsTr("Errors, warnings, cancelled and unprocessed objects")
            }
            TextField {
                id: reportSearch
                // TextPasteMenu can remove a selection through the editor API.
                // Keep the result page in sync with all changes to the query.
                onTextChanged: {
                    if (dialog.showResults && dialog.visible && !inputMethodComposing)
                        searchDelay.restart();
                }
                onInputMethodComposingChanged: {
                    if (inputMethodComposing)
                        searchDelay.stop();
                    else if (dialog.showResults && dialog.visible)
                        searchDelay.restart();
                }
                onAccepted: if (!inputMethodComposing)
                                dialog.loadPage(0)
                Keys.onEscapePressed: event => {
                    if (inputMethodComposing) {
                        Qt.inputMethod.reset();
                        event.accepted = true;
                    } else if (text.length) {
                        clear();
                        dialog.loadPage(0);
                        event.accepted = true;
                    } else
                        event.accepted = false;
                }
                objectName: "copyReportSearch"
                ContextMenu.menu: TextPasteMenu {
                    editor: reportSearch
                    policy: reportSearchPaste
                }
                Layout.fillWidth: true
                implicitHeight: Math.max(Theme.touchTargetSize, Theme.scaled(40))
                maximumLength: 16384
                placeholderText: qsTr("Name, reason or URI")
                placeholderTextColor: Theme.mOnSurfaceVariant
                color: Theme.mOnSurface
                selectionColor: Theme.primaryContainer
                selectedTextColor: Theme.mOnSurface
                font.family: Theme.fontFamily
                background: Rectangle {
                    color: Theme.surfaceContainerLow
                    radius: Theme.radiusSmall
                    border.width: reportSearch.activeFocus ? Theme.focusStrokeWidth : 1
                    border.color: reportSearch.activeFocus ? Theme.focusRingColor : Theme.outline
                }
                Accessible.name: qsTr("Search the copy results")
            }
            ToolbarButton {
                onClicked: {
                    reportSearch.clear();
                    dialog.loadPage(0);
                    reportSearch.forceActiveFocus();
                }
                objectName: "copyReportClearSearch"
                text: qsTr("Clear")
                visible: reportSearch.text.length > 0
                enabled: !reportSearch.inputMethodComposing
            }
        }
        TextPasteStatus {
            objectName: "copyReportPasteStatus"
            policy: reportSearchPaste
        }
        CopyableMessage {
            Layout.fillWidth: true
            visible: dialog.showResults && dialog.copyJob.reportPageError.length > 0
            text: dialog.copyJob.reportPageError
            textFormat: Text.PlainText
            color: Theme.error
            wrapMode: Text.Wrap
        }
        ReviewList {
            id: reportResults
            onModelChanged: Qt.callLater(resetPosition)
            Keys.onReturnPressed: if (currentItem) currentItem.expanded = !currentItem.expanded
            Keys.onEnterPressed: if (currentItem) currentItem.expanded = !currentItem.expanded
            objectName: "copyReportResults"
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumHeight: Theme.scaled(40)
            visible: dialog.showResults
            clip: true
            spacing: Theme.spaceS
            model: dialog.searchPending ? [] : dialog.pageData.rows
            ScrollBar.vertical: ScrollBar {
                policy: ScrollBar.AsNeeded
            }
            delegate: Frame {
                id: resultRow
                required property var modelData
                property bool expanded: false
                width: reportResults.width
                padding: Theme.spaceS
                background: Rectangle {
                    color: Theme.surfaceContainer
                    radius: Theme.radiusMedium
                    readonly property bool focused: reportResults.activeFocus && resultRow.ListView.isCurrentItem
                    border.color: focused ? Theme.focusRingColor : Theme.outline
                    border.width: focused ? Theme.focusStrokeWidth : 1
                }
                contentItem: ColumnLayout {
                    spacing: Theme.spaceXS
                    Label {
                        Layout.fillWidth: true
                        text: resultRow.modelData.name ? Format.displayName(
                                                             resultRow.modelData.name) :
                                                         Format.displayPath(resultRow.modelData.uri)
                        textFormat: Text.PlainText
                        color: Theme.mOnSurface
                        elide: Text.ElideRight
                        FullTextHint {}
                    }
                    Label {
                        Layout.fillWidth: true
                        text: dialog.statusText(resultRow.modelData)
                        color: resultRow.modelData.status === "error"
                               || resultRow.modelData.uncertain ? Theme.error :
                                                                  Theme.mOnSurfaceVariant
                        wrapMode: Text.Wrap
                    }
                    Label {
                        Layout.fillWidth: true
                        text: resultRow.modelData.uncertain ?
                              qsTr("Check the original and the destination. Open Details for the operation ID.") :
                              resultRow.modelData.status === "warning" && Object.values(resultRow.modelData.metadataWarnings || {}).some(flag => flag === true) ?
                              qsTr("Some file properties could not be saved. Open Details to see which ones.") :
                              resultRow.modelData.detail || ""
                        textFormat: Text.PlainText
                        color: Theme.mOnSurfaceVariant
                        wrapMode: Text.Wrap
                        maximumLineCount: 2
                        elide: Text.ElideRight
                        FullTextHint {}
                    }
                    ToolbarButton {
                        onClicked: resultRow.expanded = !resultRow.expanded
                        objectName: "copyReportDetails"
                        text: resultRow.expanded ? qsTr("Hide details") : qsTr("Details")
                    }
                    ScrollView {
                        id: detailScroll
                        objectName: "copyReportDetailScroll"
                        Layout.fillWidth: true
                        Layout.preferredHeight: Math.min(Theme.scaled(240),
                                                         fullDetail.implicitHeight)
                        visible: resultRow.expanded
                        contentWidth: availableWidth
                        clip: true
                        TextArea {
                            id: fullDetail
                            objectName: "copyReportFullDetail"
                            width: detailScroll.availableWidth
                            persistentSelection: true
                            ContextMenu.menu: ReadOnlyTextMenu { editor: fullDetail }
                            readOnly: true
                            selectByMouse: true
                            implicitHeight: Math.max(Theme.touchTargetSize, contentHeight
                                                     + topPadding + bottomPadding)
                            wrapMode: TextEdit.WrapAtWordBoundaryOrAnywhere
                            textFormat: TextEdit.PlainText
                            text: dialog.fullText(resultRow.modelData)
                            font.family: Theme.fontFamily
                            color: Theme.mOnSurface
                            selectionColor: Theme.primaryContainer
                            selectedTextColor: Theme.mOnSurface
                            background: Rectangle {
                                color: Theme.surfaceContainerLow
                                radius: Theme.radiusSmall
                                border.width: fullDetail.activeFocus ? Theme.focusStrokeWidth : 0
                                border.color: Theme.focusRingColor
                            }
                            //: %1 is diagnostic detail supplied by the operation or system service.
                            Accessible.name: qsTr("Result details: %1").arg(
                                                 resultRow.modelData.name ? Format.displayName(
                                                                                resultRow.modelData.name) :
                                                                            Format.displayPath(
                                                                                resultRow.modelData.uri))
                        }
                    }
                }
            }
            Label {
                anchors.centerIn: parent
                visible: !dialog.searchPending && !dialog.copyJob.reportPageError.length
                         && reportResults.count === 0
                text: qsTr("No results")
                color: Theme.mOnSurfaceVariant
            }
        }
        RowLayout {
            Layout.fillWidth: true
            visible: dialog.showResults
            ToolbarButton {
                onClicked: dialog.loadPage(dialog.pageIndex - 1)
                id: previousPage
                objectName: "copyReportPrevious"
                text: qsTr("Back")
                enabled: !dialog.searchPending && dialog.pageIndex > 0
            }
            Label {
                objectName: "copyReportPagination"
                Layout.fillWidth: true
                text: dialog.searchPending ? (reportSearch.text.length ? qsTr("Search…") :
                                                                         qsTranslate(
                                                                             "RecoveryDialog",
                                                                             "Reading report…")) :
                                             //: %1 is the page number. %Ln counts pages unless %2 gives the page count, then it counts entries.
                                             qsTr("Page %1 of %2 · Total: %Ln", "", Number(
                                                      dialog.pageData.count) || 0).arg(Format.number(
                                                                                           dialog.pageData.page
                                                                                           + 1)).arg(
                                                 Format.number(dialog.pageData.pages))
                color: Theme.mOnSurfaceVariant
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
            }
            ToolbarButton {
                onClicked: dialog.loadPage(dialog.pageIndex + 1)
                id: nextPage
                objectName: "copyReportNext"
                text: qsTr("Next")
                enabled: !dialog.searchPending && dialog.pageIndex + 1 < dialog.pageData.pages
            }
        }
        RowLayout {
            Layout.fillWidth: true
            visible: !dialog.showResults
            spacing: Theme.spaceS
            ToolbarButton {
                onClicked: dialog.copyJob.saveReport()
                objectName: "saveCopyReport"
                highlighted: enabled && !dialog.copyJob.reportUri.length
                visible: !dialog.showResults && !dialog.copyJob.savingReport
                text: qsTr("Save the full report")
                enabled: dialog.copyJob.hasReport && !dialog.copyJob.savingReport
                wrapText: true
                Layout.maximumWidth: dialog.availableWidth
            }
            ToolbarButton {
                onClicked: dialog.copyJob.cancelReportSave()
                objectName: "cancelCopyReportSave"
                visible: !dialog.showResults && dialog.copyJob.savingReport
                text: qsTranslate("PropertiesDialog", "Cancel")
                symbol: "close"
                wrapText: true
                Layout.maximumWidth: dialog.availableWidth
            }
            ToolbarButton {
                onClicked: {
                    if (dialog.undoArmed) {
                        dialog.undoArmed = false;
                        dialog.copyJob.undoCopy();
                    } else {
                        dialog.undoArmed = true;
                    }
                }
                objectName: "undoCopyButton"
                visible: !dialog.showResults && dialog.copyJob.canUndo
                text: dialog.copyJob.busy ? qsTr("Undoing…") : dialog.linkReport ? (dialog.undoArmed ? qsTr(
                                                                                                           "Confirm link removal") :
                                                                                                       qsTr("Remove created links")) :
                                                                                   dialog.undoArmed
                                                                                   ? qsTr("Confirm undo copy") :
                                                                                     qsTr("Undo copy")
                wrapText: true
                symbol: "undo"
                enabled: dialog.copyJob.canUndo && !dialog.copyJob.busy
            }
            Item { Layout.fillWidth: true }
        }
        DocumentScroll {
            id: statusScroll
            Layout.fillWidth: true
            Layout.preferredHeight: Math.min(Theme.scaled(dialog.parent && dialog.parent.height
                                                          < 600 ? 48 : 80),
                                             statusLabel.implicitHeight)
            visible: !dialog.showResults && dialog.copyJob.reportStatus.length > 0
            contentWidth: availableWidth
            clip: true
            Label {
                id: statusLabel
                objectName: "copyReportStatus"
                width: statusScroll.availableWidth
                text: dialog.copyJob.reportStatus
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
                color: dialog.copyJob.reportError ? Theme.error : Theme.mOnSurfaceVariant
                Accessible.role: Accessible.StaticText
            }
        }
        DocumentScroll {
            id: locationScroll
            Layout.fillWidth: true
            Layout.preferredHeight: Theme.scaled(dialog.parent && dialog.parent.height < 600 ? 44 :
                                                                                               60)

            visible: !dialog.showResults && dialog.copyJob.reportUri.length > 0
            contentWidth: availableWidth
            clip: true
            TextArea {
                objectName: "copyReportLocation"
                width: locationScroll.availableWidth
                text: Format.displayPath(dialog.copyJob.reportUri)
                id: reportLocationText
                persistentSelection: true
                ContextMenu.menu: ReadOnlyTextMenu { editor: reportLocationText }
                readOnly: true
                padding: Theme.spaceXS
                selectByMouse: true
                implicitHeight: Math.max(Theme.touchTargetSize, contentHeight + topPadding
                                         + bottomPadding)
                wrapMode: TextEdit.WrapAnywhere
                textFormat: TextEdit.PlainText
                color: Theme.mOnSurface
                selectionColor: Theme.primaryContainer
                selectedTextColor: Theme.mOnSurface
                font.family: Theme.fontFamily
                background: Rectangle {
                    color: Theme.surfaceContainer
                    radius: Theme.radiusSmall
                    border.width: parent.activeFocus ? Theme.focusStrokeWidth : 0
                    border.color: Theme.focusRingColor
                }
            }
        }
    }
    footer: Item {
        implicitHeight: Math.max(Theme.scaled(64), actions.implicitHeight + 2 * Theme.padM)
        RowLayout {
            id: actions
            anchors.right: parent.right
            anchors.rightMargin: Theme.space2XL
            width: Math.min(implicitWidth, parent.width - Theme.space2XL * 2)
            anchors.verticalCenter: parent.verticalCenter
            spacing: Theme.spaceS
            DialogActionButton {
                onClicked: {
                    if (dialog.showResults) {
                        dialog.showResults = false;
                        searchDelay.stop();
                        dialog.copyJob.cancelReportPage();
                    } else {
                        problems.checked = false;
                        reportSearch.clear();
                        dialog.showResults = true;
                        dialog.loadPage(0);
                    }
                }
                objectName: "viewCopyReportResults"
                text: dialog.searchPending ? qsTranslate("PropertiesDialog", "Cancel") :
                                             dialog.showResults ? qsTr("Summary") : qsTr("Results")
                enabled: !dialog.copyJob.savingReport
            }
            DialogActionButton {
                onClicked: dialog.showDirectory(dialog.copyJob.reportUri.slice(0,
                                                                               dialog.copyJob.reportUri.lastIndexOf(
                                                                                   "/")))
                objectName: "showCopyReportDirectory"
                highlighted: true
                visible: !dialog.showResults && dialog.copyJob.reportUri.length > 0
                text: qsTr("Show report in folder")
                wrapText: true
            }
            DialogActionButton {
                id: closeReport
                onClicked: dialog.close()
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
    // REQ-UX-023: the report search field only. Read-only report/preview
    // TextAreas (detail, URI) deliberately have no insertion policy.
    FilenamePastePolicy {
        id: reportSearchPaste
        target: reportSearch
        plainText: true
    }
    Timer {
        id: searchDelay
        onTriggered: if (dialog.visible && dialog.showResults && !reportSearch.inputMethodComposing)
                         dialog.loadPage(0)
        interval: 150
        repeat: false
    }
    // REQ-KBD-001 §13 №122. The worker prepares all errors, independently of page and filter.
    Shortcut {
        onActivated: dialog.copyErrorList()
        sequence: "Ctrl+Alt+Shift+C"
        autoRepeat: false
        enabled: dialog.opened && dialog.activeFocus && dialog.copyJob.reportErrors.length > 0
    }
    Shortcut {
        onActivated: {
            reportSearch.forceActiveFocus();
            reportSearch.selectAll();
        }
        sequence: "Ctrl+F"
        enabled: dialog.visible && dialog.showResults
    }
    Connections {
        function onReportSummaryChanged() {
            Qt.callLater(() => {
                if (dialog.visible && dialog.showResults)
                    dialog.loadPage(0);
            });
        }
        target: dialog.copyJob
    }
}
