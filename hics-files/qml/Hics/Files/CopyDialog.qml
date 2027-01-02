pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

Dialog {
    id: dialog
    readonly property DurationText etaText: DurationText {}
    readonly property string accessibleName: title
    property Item returnFocusItem
    property string sourcesJson: "[]"
    property bool cancelling: false
    readonly property string phaseText: body.item?.phaseText ?? ""
    readonly property real fraction: {
        const total = Number(report.total || 0);
        if (!total)
            return 0;
        if (report.phase === 1)
            return Math.min(1, Number(report.checkedSources || 0) / total);
        const size = Number(report.currentTotalBytes || 0);
        const part = report.phase === 2 && size > 0 ? Math.min(1, Number(report.currentBytes || 0)
                                                               / size) : 0;
        return Math.min(1, (Number(report.processed || 0) + part) / total);
    }
    readonly property CopyJob reportJob: job
    property bool pathEdited: false
    property string peerLocation: ""
    property var openLocations: []
    property string placeEntries: ""
    property string pickedUri: ""
    property bool choosingShortcut: false
    function shortcuts() {
        const rows = [];
        const seen = new Set();
        function add(location, label, icon) {
            if (!location || location.startsWith("search://"))
                return;
            const uri = destination.localDestination(location);
            if (!uri || seen.has(uri))
                return;
            seen.add(uri);
            rows.push({ uri, label, icon });
        }
        add(peerLocation, qsTr("Other panel"), "view_column");
        for (const location of openLocations)
            add(location, qsTr("Open tab"), "tab");
        for (const row of placeEntries ? JSON.parse(placeEntries) : []) {
            if (row.bookmarkId && row.available)
                add(row.uri, row.label, "bookmark");
        }
        return rows;
    }
    property bool creatingTarget: false
    readonly property bool pasteBusy: !!copyTargetNamePaste?.busy
    readonly property bool pasteFailed: !!copyTargetNamePaste?.readError.length
                                        || !!copyTargetNamePaste?.pasteRejected
    // Paste locks navigation, not the conflict policy. Cut uses the move job.
    readonly property bool canCompare: !report.hardlinks && choosingTarget && report.phase !== 6 &&
                                       !movePending

    readonly property bool canBrowse: canCompare && !frozenTarget
    readonly property bool choosingTarget: !job.busy && !destination.creatingDirectory &&
                                           !creatingTarget
    readonly property var report: job.snapshot.length ? JSON.parse(job.snapshot) : ({
                                                                                        checkedSources:
                                                                                        0,
                                                                                        pauseStatus:
                                                                                        "running",
                                                                                        currentSpeedBps:
                                                                                        null,
                                                                                        currentEtaSeconds:
                                                                                        null,
                                                                                        currentStalled:
                                                                                        false,
                                                                                        currentBytes:
                                                                                        "0",
                                                                                        currentTotalBytes:
                                                                                        null,
                                                                                        currentStage:
                                                                                        "preparing",
                                                                                        requiredBytes:
                                                                                        null,
                                                                                        availableBytes:
                                                                                        null,
                                                                                        spaceWarning:
                                                                                        "",
                                                                                        phase: 0,
                                                                                        total: 0,
                                                                                        processed: 0,
                                                                                        copied: 0,
                                                                                        failed: 0,
                                                                                        warnings: 0,
                                                                                        bytes: "0",
                                                                                        current: "",
                                                                                        error: "",
                                                                                        rows: [],
                                                                                        truncated:
                                                                                        false
                                                                                    })
    property string frozenUri: ""
    property string frozenTarget: ""
    property bool movePending: false
    property bool portalImport: false
    property bool linkMode: false
    readonly property bool creatingLinks: linkMode || !!report.hardlinks || !!report.symbolicLinks
    property int pasteSourceCount: 0
    property var automaticPaste: null

    // A report may outlive its selection refresh. Never dismiss a later job.
    function finishPaste(ticket) {
        if (!ticket || ticket !== automaticPaste || !visible || job.busy || !ticket.view
                || ticket.view !== returnFocusItem || ticket.view.activeDirectoryModel
                !== ticket.model || ticket.view.selectionCount !== pasteSourceCount ||
                !pasteSourceCount)
            return;
        if (report.phase === 3 && report.processed === report.total && report.copied === pasteSourceCount
                && !report.failed && !report.skipped && !report.warnings && !report.error)
            close();
    }
    property bool waitingForScan: false
    property var exceptions: []
    property var savedDecisions: []
    property string decisionPath: ""
    property string decisionNotice: ""
    function forgetDecisions() {
        savedDecisions = [];
        exceptions = [];
        decisionPath = "";
        decisionNotice = "";
        job.rememberConflicts("[]");
    }
    function reconcileDecisions() {
        if (!savedDecisions.length || !conflicts || job.busy || report.phase !== 0)
            return;
        if (!job.sameConflictFolder()) {
            exceptions = [];
            if (!pathEdited || body.item.pathField.text === decisionPath) {
                forgetDecisions();
                decisionNotice = qsTr("Destination changed. Review conflicts again.");
            } else {
                decisionNotice = qsTr("Individual decisions are paused for this address.");
            }
            return;
        }
        const retained = savedDecisions.filter(index => job.sameConflict(index));
        if (retained.length !== savedDecisions.length)
            decisionNotice = qsTr("Some files changed. Review their conflicts again.");
        else if (decisionNotice === qsTr("Individual decisions are paused for this address."))
            decisionNotice = "";
        savedDecisions = retained;
        exceptions = retained;
        if (!retained.length)
            decisionPath = "";
    }
    readonly property int currentSource: comparing && conflicts && pairIndex < conflicts.length
                                         ? conflicts[pairIndex] : -1
    property string conflictRequest: ""
    readonly property bool keepBothChecked: body.item?.keepBothChecked ?? false
    readonly property bool pairKeepBoth: keepBothChecked !== exceptions.includes(currentSource)
    readonly property bool defaultSkip: conflictsLeft > 0 && report.phase === 0 && conflicts.every(
                                            index => keepBothChecked === exceptions.includes(index))
    readonly property var conflicts: !report.hardlinks && job.conflictRows.length ? JSON.parse(
                                                                                        job.conflictRows) :
                                                                                    null
    readonly property int conflictsLeft: conflicts === null ? -1 : conflicts.filter(i => !job.busy
                                                                                         || i >= report.processed).length
    readonly property string comparisonState: {
        if (!comparing || !pair)
            return "inactive";
        if (body.item.cards.count !== 2)
            return "loading";
        return [body.item.cards.itemAt(0)?.previewState, body.item.cards.itemAt(1)?.previewState].join(
                    "/");
    }
    property int resumeSourceIndex: -1
    property int pairIndex: -1
    readonly property bool comparing: pairIndex >= 0 && canCompare && conflictsLeft > 0
    readonly property var pair: comparing && job.conflictDetail.length ? JSON.parse(
                                                                             job.conflictDetail) :
                                                                         null
    property bool minimized: false
    property var publishedBatch: null
    signal revealPublished(string directory, string sources)
    signal reportRequested
    signal directoryChanged(string directory)
    signal entriesPublished(string directory, string sources)
    signal moveDecision(bool proceed)
    function sizeText(decimal) {
        return Format.dataSizeText(typeof decimal === "string" ? decimal : "") || qsTr("unknown");
    }
    function speedText(bytesPerSecond) {
        return Format.dataRate(bytesPerSecond) || qsTr("unknown");
    }
    function touchDirectoryWatchers() {
        if (destination)
            destination.touchWatcher();
    }
    function setWatchActivity(state) {
        if (destination)
            destination.setWatchActivity(state);
    }
    function confirmMove(sources, target) {
        showFor(sources, target, true);
        frozenTarget = target;
        movePending = true;
        refreshConflicts();
    }
    function togglePair() {
        const index = currentSource;
        if (index < 0 || !choosingTarget)
            return;
        exceptions = exceptions.includes(index) ? exceptions.filter(i => i !== index) : exceptions.concat(
                                                      [index]);
        decisionPath = exceptions.length ? body.item.pathField.text : "";
        decisionNotice = "";
        savedDecisions = exceptions;
        job.rememberConflicts(JSON.stringify(exceptions));
    }
    function submit() {
        return submitWithPolicy(false);
    }
    function submitWithPolicy(automatic) {
        if (job.busy || nameCheck.pending)
            return;
        // A consumed prefix cannot be retried under a new conflict policy.
        if (report.phase === 6 && report.processed > 0 && report.remainingSelection) {
            chooseRemaining(body.item.pathField.text);
            return;
        }
        if (movePending || linkMode || portalImport) {
            dispatchCopy(automatic);
            return;
        }
        waitingForScan = false;
        nameCheck.automatic = automatic;
        nameCheck.pending = true;
        nameCheck.target = frozenTarget ? frozenUri : body.item.pathField.text;
        copyNames.inspect(sourcesJson, "copy:" + nameCheck.target);
    }
    function dispatchCopy(automatic) {
        if (!automatic)
            automaticPaste = null;
        waitingForScan = false;
        cancelling = false;
        if (movePending) {
            movePending = false;
            moveDecision(true);
            close();
            return;
        }
        if (frozenTarget)
            job.startFrozen(sourcesJson, frozenUri, frozenTarget, linkMode ? "link" : "copy",
                            report.phase === 6, keepBothChecked);
        else
            job.start(sourcesJson, body.item.pathField.text, report.phase === 6, keepBothChecked);
        if (!job.busy)
            dialog.conflictRequest = "";
    }
    property string updateSummaryText: ""
    readonly property bool updateFinished: !!updateSummaryText && report.phase >= 3 && report.phase <= 5
    property bool redirectedBatch: false
    function chooseRemaining(target) {
        const tail = report.remainingSelection;
        if (!tail || job.busy || destination.creatingDirectory || movePending || portalImport || linkMode)
            return;
        showFor(tail, target, false);
        redirectedBatch = true;
    }
    function showFor(sources, initialTarget, locked, createCopies = false) {
        if (nameCheck && nameCheck.pending) nameCheck.discard();
        body.active = true;
        if (!job.busy && !destination.creatingDirectory) {
            redirectedBatch = false;
            publishedBatch = null;
            automaticPaste = null;
            pasteSourceCount = 0;
            resumeSourceIndex = -1;
            choosingShortcut = false;
            pickedUri = "";
            showComparison(-1);
            frozenUri = locked ? initialTarget : "";
            portalImport = false;
            frozenTarget = "";
            linkMode = false;
            waitingForScan = false;
            forgetDecisions();
            dialog.conflictRequest = "";
            creatingTarget = false;
            body.item.keepBothChecked = createCopies;
            destination.clearCreationError();
            job.reset();
            cancelling = false;
            sourcesJson = sources;
            pathEdited = false;
            body.item.pathField.text = initialTarget;
            if (!locked)
                destination.openDirectory(initialTarget);
        }
        open();
    }
    function startPortal(key, target, snapshot) {
        if (job.busy || destination.creatingDirectory || !snapshot)
            return false;
        showFor("[]", target, true);
        portalImport = true;
        frozenTarget = snapshot;
        job.startFrozen(key, target, snapshot, "portal", false, true);
        return true;
    }
    function startPaste(sources, target, targetSnapshot, links) {
        return startPasteWithTicket(sources, target, targetSnapshot, links, 0, null);
    }
    function startPasteWithTicket(sources, target, targetSnapshot, links, count, ticket) {
        if (job.busy || destination.creatingDirectory)
            return false;
        showFor(sources, target, true);
        frozenTarget = targetSnapshot;
        linkMode = !!links;
        pasteSourceCount = links ? 0 : count;
        automaticPaste = links ? null : ticket;
        waitingForScan = true;
        refreshConflicts();
        return true;
    }
    function refreshObservedFolder() {
        if (!body.item)
            return;
        if (comparing && conflicts && pairIndex < conflicts.length)
            resumeSourceIndex = conflicts[pairIndex];
        if (!job.busy)
            job.inspectConflicts(visible ? sourcesJson : "", body.item.pathField.text, canBrowse
                                 && report.phase === 0);
    }
    // Submission updates report.hardlinks, which is an input of conflicts.
    // Recheck the live scan after the binding has settled and after cancellation.
    function submitScannedDrop() {
        if (visible && waitingForScan && !job.busy && conflicts !== null && !conflicts.length)
            submitWithPolicy(true);
    }
    function showComparison(index) {
        body.item.applyToAllChecked = false;
        pairIndex = index;
        job.compareConflict(index < 0 ? "" : sourcesJson, body.item.pathField.text, index < 0 ? -1 :
                                                                                                conflicts[index]);
    }
    function refreshConflicts() {
        if (!body.item)
            return;
        resumeSourceIndex = -1;
        if (pairIndex >= 0)
            showComparison(-1);
        if (!job.busy)
            job.inspectConflicts(visible ? sourcesJson : "", body.item.pathField.text, canBrowse
                                 && report.phase === 0);
    }
    onConflictsChanged: {
        reconcileDecisions();
        if (movePending && visible && conflicts)
            startButton.forceActiveFocus();
        if (visible && waitingForScan && conflicts !== null) {
            if (!conflicts.length) {
                Qt.callLater(submitScannedDrop);
                return;
            }
            automaticPaste = null;
            waitingForScan = false;
            startButton.forceActiveFocus();
        }
        if (!conflicts || resumeSourceIndex < 0)
            return;
        const next = conflicts.indexOf(resumeSourceIndex);
        resumeSourceIndex = -1;
        showComparison(next);
    }
    onVisibleChanged: Qt.callLater(refreshConflicts)
    onSourcesJsonChanged: {
        if (nameCheck && nameCheck.pending) nameCheck.discard();
        forgetDecisions();
        dialog.conflictRequest = "";
        Qt.callLater(refreshConflicts);
    }
    onAboutToHide: {
        if (nameCheck && nameCheck.pending) nameCheck.discard();
        automaticPaste = null;
        if (movePending) {
            movePending = false;
            moveDecision(false);
        }
        waitingForScan = false;
        copyChooser.dismiss();
        copyTargetNamePaste.invalidateScope();
        minimized = job.busy;
    }
    onAboutToShow: {
        body.active = true;
        minimized = false;
    }
    onOpened: {
        if (job.busy)
            minimizeAction.forceActiveFocus();
        else if (defaultSkip)
            startButton.forceActiveFocus();
        else if (body.item.pathField.enabled && body.item.pathField.visible)
            body.item.pathField.forceActiveFocus();
    }
    onClosed: {
        copyChooser.dismiss();
        copyTargetNamePaste.invalidateScope();
        creatingTarget = false;
        destination.stopWatching();
        if (returnFocusItem)
            returnFocusItem.forceActiveFocus();
    }
    objectName: "copyDialog"
    title: report.hardlinks ? qsTr("Hard links") : movePending ? qsTr("Move") : linkMode ? qsTr(
                                                                                               "Link") : qsTr(
                                                                                               "Copy to folder")
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(720, parent ? parent.width - 32 : 720)
    padding: Theme.dialogInset
    modal: true
    closePolicy: (body.item?.conflictModal ?? false) ? Popup.NoAutoClose : Popup.CloseOnEscape | Popup.CloseOnPressOutside
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusDialog
        border.color: Theme.outline
        border.width: 1
    }
    header: Label {
        text: dialog.title
        font.family: Theme.fontFamily
        font.pixelSize: Theme.iconStandard
        color: Theme.mOnSurface
        padding: Theme.dialogInset
        bottomPadding: Theme.padM
    }
    // Keep the job and its report available at startup. The destination
    // controls are created synchronously before the first command uses them.
    contentItem: Loader {
        id: body
        active: false
        focus: true
        sourceComponent: ScrollView {
            id: scroll
            readonly property alias cards: comparisonCards
            readonly property alias pathField: path
            readonly property alias nameField: targetName
            readonly property alias phaseText: phaseLabel.text
            readonly property bool conflictModal: differenceView.visible || conflictTable.visible
            property alias keepBothChecked: keepBoth.checked
            property alias applyToAllChecked: applyToAll.checked
            objectName: "copyScroll"
            implicitHeight: Math.min(contents.implicitHeight, Math.max(80, dialog.parent
                                                                       ? dialog.parent.height - (
                                                                             dialog.header
                                                                             ? dialog.header.implicitHeight :
                                                                               0) - (dialog.footer
                                                                                     ? dialog.footer.implicitHeight :
                                                                                       0) - dialog.topPadding
                                                                         - dialog.bottomPadding
                                                                         - 32 : 460))
            contentWidth: availableWidth
            clip: true
            ColumnLayout {
                id: contents
                width: scroll.availableWidth
                spacing: Theme.small
                Label {
                    Layout.fillWidth: true
                    visible: dialog.portalImport
                    text: qsTr("External documents · Keep both on conflicts")
                    color: Theme.mOnSurface
                    wrapMode: Text.Wrap
                }
                Label {
                    Layout.fillWidth: true
                    visible: !dialog.updateFinished && !dialog.portalImport
                    //: The numerus argument counts entries in this operation or view. Use the plural forms of the target language.
                    text: qsTr("Selected: %Ln", "", Number(dialog.sourcesJson.length ? JSON.parse(
                                                                                           dialog.sourcesJson).length :
                                                                                       0) || 0)
                    color: Theme.mOnSurface
                    wrapMode: Text.Wrap
                }
                Label {
                    Layout.fillWidth: true
                    visible: !dialog.sourcesJson.length
                    text: qsTr(
                              "Could not capture the selection. Refresh the folder or select fewer items: at most 10 000 items and 4 MiB of data per run.")
                    color: Theme.error
                    wrapMode: Text.Wrap
                }
                Label {
                    Layout.fillWidth: true
                    visible: dialog.report.phase === 0 && dialog.conflictsLeft <= 0
                    text: dialog.linkMode ? qsTr(
                                                "Symbolic links point to the originals. Existing items will not be overwritten.") :
                                            qsTr("Files, folders and symbolic links are copied. Existing objects are never overwritten.")
                    color: Theme.mOnSurfaceVariant
                    wrapMode: Text.Wrap
                }
                ToolbarButton {
                    id: batchReview
                    onClicked: conflictTable.open()
                    objectName: "reviewConflicts"
                    visible: dialog.canCompare && dialog.conflictsLeft > 0 && !dialog.creatingLinks
                             && !dialog.movePending && !dialog.portalImport && dialog.report.phase === 0
                             && !keepBoth.checked && !dialog.exceptions.length
                    enabled: startButton.enabled && !dialog.pasteBusy
                    text: qsTr("Review conflicts")
                }
                ConflictTable {
                    id: conflictTable
                    pair: dialog.pair
                    sourceCount: dialog.sourcesJson.length ? JSON.parse(dialog.sourcesJson).length : 0
                    onInspect: index => dialog.showComparison(dialog.conflicts?.indexOf(index) ?? -1)
                    onApplyPlan: encoded => {
                        if (batchReview.visible && batchReview.enabled) {
                            dialog.conflictRequest = encoded;
                            dialog.submit();
                        }
                    }
                    objectName: "conflictTable"
                    job: dialog.reportJob
                    available: dialog.visible && batchReview.visible && batchReview.enabled
                }
                RowLayout {
                    Layout.fillWidth: true
                    visible: !dialog.updateFinished && !dialog.report.hardlinks && (dialog.report.phase === 0 || job.busy
                                                          || dialog.conflictsLeft > 0)
                             && dialog.sourcesJson.length > 2
                    Label {
                        objectName: "copyConflictCount"
                        Layout.fillWidth: true
                        text: dialog.defaultSkip && !dialog.movePending && !dialog.linkMode &&
                              dialog.conflictsLeft === conflictTable.sourceCount
                              ? qsTranslate("ConflictTable", "Nothing will be copied.") : dialog.conflictsLeft >= 0 ?
                                  //: The numerus argument counts entries in this operation or view. Use the plural forms of the target language.
                                  (job.busy ? qsTr("Remaining name conflicts: %n", "",
                                                   dialog.conflictsLeft) :
                                              //: %1 is the number of conflicting link names.
                                              dialog.linkMode ? qsTr("Link name conflicts: %1").arg(
                                                                    Format.number(
                                                                        dialog.conflictsLeft)) :
                                                                //: %n is the number of conflicting copy names.
                                                                qsTr("Name conflicts if copied now: %n",
                                                                     "", dialog.conflictsLeft)) :
                                  job.conflictRows.length ? qsTr("Conflict count unavailable") :
                                                            qsTr("Checking for conflicts…")
                        color: dialog.conflictsLeft > 0 ? Theme.primary : Theme.mOnSurfaceVariant
                        wrapMode: Text.Wrap
                    }
                    ToolbarButton {
                        id: compareAction
                        onClicked: dialog.showComparison(dialog.comparing ? -1 : 0)
                        compact: dialog.width < 560
                        visible: dialog.canCompare && dialog.conflictsLeft > 0
                        objectName: "copyCompare"
                        text: !dialog.comparing ? qsTr("Compare") : job.conflictDetail.length ? qsTr(
                                                                                                    "Hide comparison") :
                                                                                                qsTranslate(
                                                                                                    "PropertiesDialog",
                                                                                                    "Cancel")
                        symbol: dialog.comparing && !job.conflictDetail.length ? "close" :
                                                                                 "compare_arrows"
                    }
                    ToolbarButton {
                        onClicked: dialog.showComparison(dialog.pairIndex - 1)
                        compact: dialog.width < 560
                        visible: dialog.comparing && dialog.conflictsLeft > 1
                        text: qsTr("Previous")
                        symbol: "chevron_left"
                        enabled: dialog.pairIndex > 0
                    }
                    ToolbarButton {
                        objectName: "copyNextConflict"
                        onClicked: dialog.showComparison(dialog.pairIndex + 1)
                        compact: dialog.width < 560
                        visible: dialog.comparing && dialog.conflictsLeft > 1
                        text: qsTr("Next")
                        symbol: "chevron_right"
                        enabled: dialog.pairIndex + 1 < dialog.conflictsLeft
                    }
                }
                Flow {
                    Layout.fillWidth: true
                    spacing: Theme.small
                    visible: dialog.canCompare && (dialog.comparing || dialog.exceptions.length > 0)
                    ToolbarButton {
                        onClicked: dialog.togglePair()
                        objectName: "copyPairDecision"
                        visible: dialog.comparing && dialog.currentSource >= 0 && !!dialog.pair
                        symbol: dialog.pairKeepBoth ? "check" : "content_copy"
                        text: dialog.pairKeepBoth ? qsTr("Skip this conflict") : qsTr(
                                                        "Keep both for this conflict")
                    }
                    ToolbarButton {
                        onClicked: dialog.forgetDecisions()
                        objectName: "copyClearDecisions"
                        visible: dialog.exceptions.length > 0 && dialog.canCompare
                        symbol: "undo"
                        //: %1 is the count of selected exceptions to the batch conflict policy.
                        text: qsTr("Reset individual decisions (%1)").arg(Format.number(
                                                                              dialog.exceptions.length))
                    }
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    visible: dialog.comparing
                    Label {
                        Layout.fillWidth: true
                        objectName: "copyComparisonProgress"
                        visible: !dialog.pair
                        text: job.conflictDetail.length ? qsTr(
                                                              "Comparison unavailable. Refresh the folder.") :
                                                          qsTr("Checking for conflicts…")
                        color: Theme.mOnSurfaceVariant
                        wrapMode: Text.Wrap
                    }
                    ToolbarButton {
                        id: viewDifferences
                        onClicked: differenceView.open()
                        objectName: "viewDifferences"
                        visible: dialog.pair?.left.kind === "file" && dialog.pair?.right.kind === "file"
                                 && dialog.pair.left.uri.startsWith("file:") && dialog.pair.right.uri.startsWith("file:")
                        text: qsTr("View differences")
                    }
                    ConflictPreview {
                        id: differenceView
                    onClosed: if (dialog.visible && viewDifferences.visible) viewDifferences.forceActiveFocus()
                        pair: dialog.visible ? dialog.pair : null
                        objectName: "conflictPreview"
                    }
                    GridLayout {
                        Layout.fillWidth: true
                        columns: width < 500 ? 1 : 2
                        columnSpacing: Theme.small
                        rowSpacing: Theme.small
                        Repeater {
                            id: comparisonCards
                            model: dialog.pair ? [dialog.pair.left, dialog.pair.right] : []
                            delegate: Rectangle {
                                id: side
                                required property int index
                                required property var modelData
                                readonly property string previewState: picture.status
                                                                       === Image.Ready ? "ready" :
                                                                                         thumb.busy
                                                                                         ? "loading" :
                                                                                           thumb.kind
                                                                                           + "-" + thumb.errorCode
                                Layout.fillWidth: true
                                Layout.preferredWidth: 1
                                Layout.alignment: Qt.AlignTop
                                implicitHeight: facts.implicitHeight + 2 * Theme.small
                                radius: Theme.radiusMedium
                                color: Theme.surfaceContainerHighest
                                ColumnLayout {
                                    id: facts
                                    anchors.left: parent.left
                                    anchors.right: parent.right
                                    anchors.top: parent.top
                                    anchors.margins: Theme.small
                                    RowLayout {
                                        Layout.fillWidth: true
                                        PreviewModel {
                                            id: thumb
                                            function requestPreview() {
                                                if (side.modelData.kind === "file")
                                                    inspectThumbnail(side.modelData.uri);
                                            }
                                            Component.onCompleted: Qt.callLater(requestPreview)
                                            Component.onDestruction: cancel()
                                        }
                                        Image {
                                            id: picture
                                            visible: source.toString().length > 0
                                            cache: false
                                            source: thumb.imageSource
                                            Layout.preferredWidth: Theme.scaled(64)
                                            Layout.preferredHeight: Theme.scaled(64)
                                            fillMode: Image.PreserveAspectFit
                                            asynchronous: true
                                        }
                                        Label {
                                            Layout.fillWidth: true
                                            text: side.index === 0 ? qsTr("Source") : qsTr(
                                                                         "Existing item")
                                            font.bold: true
                                            color: Theme.mOnSurface
                                            wrapMode: Text.Wrap
                                        }
                                    }
                                    Label {
                                        Layout.fillWidth: true
                                        text: Format.displayPath(side.modelData.uri)
                                        textFormat: Text.PlainText
                                        color: Theme.mOnSurfaceVariant
                                        wrapMode: Text.WrapAnywhere
                                    }
                                    Label {
                                        readonly property string kind: side.modelData.kind
                                                                       === "file" ? qsTr("File") :
                                                                                    side.modelData.kind
                                                                                    === "folder"
                                                                                    ? qsTr("Folder") :
                                                                                      side.modelData.kind
                                                                                      === "link"
                                                                                      ? qsTr("Symbolic link") :
                                                                                        qsTr("Other")
                                        objectName: side.index === 0 ? "copySourceFacts" :
                                                                       "copyExistingFacts"
                                        Layout.fillWidth: true
                                        text: kind + " · " + dialog.sizeText(side.modelData.size)
                                              + "\n" + (side.modelData.seconds
                                                        ? Format.exactTimeText(
                                                              side.modelData.seconds,
                                                              side.modelData.nanos) : "—")
                                        textFormat: Text.PlainText
                                        color: Theme.mOnSurface
                                        wrapMode: Text.Wrap
                                    }
                                }
                            }
                        }
                    }
                    Label {
                        objectName: "copyComparisonOutcome"
                        Layout.fillWidth: true
                        visible: !!dialog.pair
                        text: !dialog.pairKeepBoth && dialog.linkMode ? qsTr(
                                                                            "The existing item will stay unchanged. No link will be created.") :
                                                                        !dialog.pairKeepBoth ? qsTr(
                                                                                                   "The default action skips this copy and leaves the existing item unchanged.") :
                                                                                               //: %1 is the proposed filename, including its extension.
                                                                                               dialog.pair
                                                                                               && dialog.pair.candidate
                                                                                               ? qsTr("Suggested name: %1").arg(
                                                                                                     Format.displayName(
                                                                                                         dialog.pair.candidate)) :
                                                                                                 dialog.linkMode
                                                                                                 ? qsTr("A free name will be checked when creating the link.") :
                                                                                                   qsTr("A free name will be checked when copying.")
                        textFormat: Text.PlainText
                        color: Theme.primary
                        wrapMode: Text.Wrap
                    }
                    GridLayout {
                        id: conflictActions
                        readonly property bool folders: !!dialog.pair && dialog.pair.left.kind === "folder"
                                                        && dialog.pair.right.kind === "folder"
                        function run(action: string) {
                            if (!visible || !enabled || dialog.currentSource < 0)
                                return;
                            const indices = applyToAll.visible && applyToAll.checked
                                  ? dialog.conflicts : [dialog.currentSource];
                            dialog.conflictRequest = JSON.stringify({
                                                                        action: action,
                                                                        indices: indices
                                                                    });
                            dialog.submit();
                        }
                        function reveal(button) {
                            const flick = scroll.contentItem;
                            const item = height <= flick.height ? conflictActions : button;
                            const top = item.mapToItem(flick.contentItem, 0, 0).y;
                            if (top < flick.contentY)
                                flick.contentY = top;
                            else if (top + item.height > flick.contentY + flick.height)
                                flick.contentY = Math.max(0, top + item.height - flick.height);
                        }
                        onVisibleChanged: if (!visible && applyToAll)
                                              applyToAll.checked = false
                        Layout.fillWidth: true
                        columns: width < Theme.scaled(480) ? 1 : 2
                        columnSpacing: Theme.small
                        rowSpacing: Theme.small
                        visible: !!dialog.pair && dialog.currentSource >= 0 &&
                                 !dialog.creatingLinks && !dialog.portalImport
                                 && dialog.report.phase === 0 && !keepBoth.checked &&
                                 !dialog.exceptions.length && (folders || (dialog.pair.left.kind
                                                                           === "file"
                                                                           && dialog.pair.right.kind
                                                                           === "file"))
                        enabled: startButton.enabled && !dialog.pasteBusy
                        Label {
                            id: conflictHint
                            Layout.columnSpan: conflictActions.columns
                            Layout.fillWidth: true
                            objectName: "copyConflictHint"
                            text: {
                                if (!applyToAll.checked)
                                    return conflictActions.folders ? qsTr(
                                                                         "Start copying now. Replace keeps the old folder under a backup name beside the copy. Merge keeps existing files and adds new ones.") :
                                                                     qsTr("Replace starts copying now and keeps the old file under a backup name beside the copy.");
                                const replacement = qsTr(
                                          "Choose Replace to replace all matching file pairs and entire folder pairs. Old files and folders stay beside the copies under backup names. Links and mismatched types are skipped. There is no Undo.");
                                if (!conflictActions.folders)
                                    return replacement;
                                //: %1 explains the Replace action for all conflicts.
                                return qsTr(
                                            "%1\nMerge combines all folder pairs and adds only missing entries. File conflicts, links in conflict and mismatched types are skipped.").arg(
                                            replacement);
                            }
                            color: Theme.mOnSurfaceVariant
                            wrapMode: Text.Wrap
                        }
                        ToolbarButton {
                            id: applyToAll
                            onActiveFocusChanged: if (activeFocus)
                                                      conflictActions.reveal(applyToAll)
                            objectName: "copyApplyToAll"
                            Layout.columnSpan: conflictActions.columns
                            Layout.fillWidth: true
                            visible: dialog.conflictsLeft > 1
                            checkable: true
                            symbol: checked ? "check" : ""
                            wrapText: true
                            text: qsTr("Apply to all conflicts")
                            Accessible.description: conflictHint.text
                        }
                        Label {
                            Layout.columnSpan: conflictActions.columns
                            Layout.fillWidth: true
                            visible: applyToAll.visible && !applyToAll.checked
                            text: qsTr(
                                      "Only this conflict will be resolved. Other conflicts will be skipped.")
                            color: Theme.mOnSurfaceVariant
                            wrapMode: Text.Wrap
                        }
                        ToolbarButton {
                            id: replaceAction
                            onActiveFocusChanged: if (activeFocus)
                                                      conflictActions.reveal(replaceAction)
                            onClicked: conflictActions.run("replace")
                            objectName: "copyReplace"
                            Layout.fillWidth: true
                            destructive: true
                            wrapText: true
                            text: qsTr("Replace")
                            Accessible.description: conflictHint.text
                        }
                        ToolbarButton {
                            id: mergeAction
                            onActiveFocusChanged: if (activeFocus)
                                                      conflictActions.reveal(mergeAction)
                            onClicked: conflictActions.run("merge")
                            objectName: "copyMerge"
                            Layout.fillWidth: true
                            visible: conflictActions.folders
                            wrapText: true
                            text: qsTr("Merge")
                            Accessible.description: conflictHint.text
                        }
                    }
                }
                Label {
                    objectName: "copyDecisionNotice"
                    Layout.fillWidth: true
                    visible: text.length > 0
                    text: dialog.decisionNotice
                    textFormat: Text.PlainText
                    wrapMode: Text.Wrap
                    color: Theme.mOnSurfaceVariant
                    Accessible.name: text
                }
                ToolbarButton {
                    objectName: "copyDestinations"
                    Layout.fillWidth: true
                    visible: dialog.canBrowse && !dialog.frozenUri
                    enabled: !destination.busy
                    checked: dialog.choosingShortcut
                    text: qsTr("Quick locations")
                    symbol: "folder_open"
                    trailingSymbol: checked ? "expand_less" : "expand_more"
                    wrapText: true
                    onClicked: dialog.choosingShortcut = !dialog.choosingShortcut
                }
                Repeater {
                    model: dialog.choosingShortcut && dialog.canBrowse ? dialog.shortcuts() : []
                    delegate: ToolbarButton {
                        required property var modelData
                        objectName: "copyShortcut"
                        Layout.fillWidth: true
                        Layout.minimumWidth: 0
                        text: modelData.label + "\n" + Format.displayPath(modelData.uri)
                        textAlignment: Text.AlignLeft
                        symbol: modelData.icon
                        wrapText: true
                        enabled: !destination.busy
                        onClicked: {
                            const uri = modelData.uri;
                            dialog.pathEdited = false;
                            path.text = uri;
                            dialog.pickedUri = uri;
                            dialog.reconcileDecisions();
                            dialog.choosingShortcut = false;
                            destination.openDirectory(uri);
                            path.forceActiveFocus();
                        }
                    }
                }
                Label {
                    objectName: "copyPickedPath"
                    Layout.fillWidth: true
                    visible: dialog.pickedUri.length > 0 && dialog.canBrowse
                    text: Format.displayPath(dialog.pickedUri)
                    textFormat: Text.PlainText
                    wrapMode: Text.Wrap
                    color: Theme.onSurface
                    Accessible.name: text
                }
                Label {
                    Layout.fillWidth: true
                    visible: dialog.redirectedBatch && dialog.canBrowse
                    color: Theme.onSurface
                    wrapMode: Text.Wrap
                    text: qsTr("Remaining files only. Review destination paths before copying. Conflicts are checked separately.")
                }
                ListView {
                    id: remainingPaths
                    readonly property string folder: visible ? destination.localDestination(path.text) : ""
                    objectName: "copyRemainingPaths"
                    Layout.fillWidth: true
                    Layout.preferredHeight: Math.min(contentHeight, Theme.scaled(112))
                    visible: dialog.redirectedBatch && dialog.canBrowse
                    clip: true
                    model: folder.length ? JSON.parse(dialog.sourcesJson) : []
                    ScrollBar.vertical: ScrollBar {}
                    delegate: Label {
                        required property var modelData
                        width: remainingPaths.width - Theme.spaceM
                        textFormat: Text.PlainText
                        color: Theme.onSurface
                        wrapMode: Text.WrapAnywhere
                        text: Format.displayPath(remainingPaths.folder.replace(/\/$/, "") + "/"
                                                 + modelData.uri.slice(modelData.uri.lastIndexOf("/") + 1))
                    }
                }
                Label {
                    text: qsTr("Destination folder")
                    color: Theme.mOnSurfaceVariant
                }
                RowLayout {
                    Layout.fillWidth: true
                    ToolbarButton {
                        id: path
                        function revalidateDestination() {
                            if (nameCheck && nameCheck.pending) nameCheck.discard();
                            if (dialog.pickedUri && destination.localDestination(text) !== dialog.pickedUri)
                                dialog.pickedUri = "";
                            dialog.exceptions = [];
                            if (!job.busy)
                                job.inspectConflicts("", "", false);
                            dialog.conflictRequest = "";
                            Qt.callLater(dialog.refreshConflicts);
                        }
                        onTextChanged: revalidateDestination()
                        onClicked: copyChooser.choose(text, path)
                        objectName: "copyDestinationPath"
                        labelText: text.startsWith("file:") ? Format.displayPath(text) : text
                        Layout.fillWidth: true
                        Layout.minimumWidth: 0
                        textAlignment: Text.AlignLeft
                        symbol: "folder_open"
                        trailingSymbol: "expand_more"
                        enabled: dialog.canBrowse && !destination.busy
                        Accessible.name: qsTr("Choose destination")
                        Accessible.description: labelText
                    }
                    ToolbarButton {
                        onClicked: {
                            dialog.pathEdited = false;
                            destination.goUp();
                        }
                        text: qsTr("Up one level")
                        symbol: "arrow_upward"
                        compact: true
                        enabled: dialog.canBrowse && !destination.busy
                    }
                    ToolbarButton {
                        onClicked: {
                            dialog.pathEdited = false;
                            destination.goHome();
                        }
                        text: qsTr("Home folder")
                        symbol: "home"
                        compact: true
                        enabled: dialog.canBrowse
                    }
                }
                Flow {
                    Layout.fillWidth: true
                    spacing: Theme.small
                    ToolbarButton {
                        onClicked: {
                            destination.clearCreationError();
                            targetName.clear();
                            dialog.creatingTarget = true;
                            targetName.forceActiveFocus();
                        }
                        objectName: "copyNewFolder"
                        text: qsTr("Create folder here")
                        symbol: "create_new_folder"
                        visible: dialog.report.phase < 2
                        enabled: dialog.canBrowse && !destination.busy && !dialog.pathEdited &&
                                 !destination.error.length
                    }
                    ToolbarButton {
                        id: keepBoth
                        onCheckedChanged: dialog.forgetDecisions()
                        objectName: "copyKeepBoth"
                        text: qsTr("Keep both for all conflicts")
                        symbol: checked ? "check" : ""
                        checkable: true
                        enabled: dialog.choosingTarget && dialog.report.phase !== 6
                        visible: !dialog.portalImport && !dialog.report.hardlinks &&
                                 !dialog.movePending && dialog.report.phase !== 6
                        Accessible.description: qsTr(
                                                    "When names collide, add a number before the extension for every file in this job. Existing files are not modified.")
                    }
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    visible: dialog.canBrowse && dialog.report.phase === 0
                    ToolbarButton {
                        onClicked: job.startHardlinks(dialog.sourcesJson, path.text,
                                                      keepBoth.checked)
                        objectName: "copyHardlinks"
                        text: qsTr("Create hard links")
                        symbol: "link"
                        enabled: job.hardlinkScanned === path.text && job.hardlinkReady &&
                                 !destination.busy && !dialog.pasteBusy
                        Accessible.description: hardlinkHint.text
                    }
                    Label {
                        id: hardlinkHint
                        Layout.fillWidth: true
                        wrapMode: Text.Wrap
                        color: Theme.mOnSurfaceVariant
                        text: qsTr(
                                  "Only regular files on the same volume. Changes to file contents are shared by all names.")
                    }
                }
                ColumnLayout {
                    onVisibleChanged: if (!visible && copyTargetNamePaste)
                                          copyTargetNamePaste.invalidateScope()
                    Layout.fillWidth: true
                    visible: dialog.creatingTarget
                    Label {
                        Layout.fillWidth: true
                        //: %1 is a folder or file location. Preserve its spelling.
                        text: qsTr("New folder in %1").arg(Format.displayPath(destination.location))
                        textFormat: Text.PlainText
                        wrapMode: Text.Wrap
                        color: Theme.mOnSurfaceVariant
                    }
                    TextField {
                        id: targetName
                        onAccepted: if (!inputMethodComposing && !destination.busy &&
                                            !destination.creatingDirectory)
                                        destination.createDirectory(text)
                        Keys.onEscapePressed: event => {
                            if (!inputMethodComposing && !destination.creatingDirectory) {
                                dialog.creatingTarget = false;
                                destination.clearCreationError();
                                path.forceActiveFocus();
                            }
                            event.accepted = true;
                        }
                        objectName: "copyNewFolderName"
                        ContextMenu.menu: TextPasteMenu {
                            editor: targetName
                            policy: copyTargetNamePaste
                        }
                        Layout.fillWidth: true
                        implicitHeight: Math.max(Theme.touchTargetSize, Theme.scaled(40))
                        enabled: !destination.creatingDirectory && !destination.busy
                        selectByMouse: true
                        placeholderText: qsTr("New folder name")
                        placeholderTextColor: Theme.mOnSurfaceVariant
                        Accessible.name: placeholderText
                        color: Theme.mOnSurface
                        selectionColor: Theme.primaryContainer
                        selectedTextColor: Theme.mOnPrimaryContainer
                        background: Rectangle {
                            color: Theme.surfaceContainer
                            radius: Theme.radiusSmall
                            border.width: targetName.activeFocus ? Theme.focusStrokeWidth : 1
                            border.color: targetName.activeFocus ? Theme.focusRingColor :
                                                                   Theme.outline
                        }
                    }
                    RowLayout {
                        ToolbarButton {
                            onClicked: destination.createDirectory(targetName.text)
                            objectName: "copyCreateFolder"
                            text: destination.creatingDirectory ? qsTr("Creating…") : qsTr("Create")
                            enabled: !destination.creatingDirectory && !destination.busy &&
                                     !targetName.inputMethodComposing
                        }
                        ToolbarButton {
                            onClicked: {
                                dialog.creatingTarget = false;
                                destination.clearCreationError();
                                path.forceActiveFocus();
                            }
                            text: qsTr("Discard input")
                            enabled: !destination.creatingDirectory
                        }
                    }
                    Label {
                        Layout.fillWidth: true
                        visible: destination.creationError.length > 0
                        text: destination.creationError
                        textFormat: Text.PlainText
                        wrapMode: Text.Wrap
                        color: Theme.error
                        Accessible.role: Accessible.AlertMessage
                    }
                }
                TextPasteStatus {
                    objectName: "copyPasteStatus"
                    busy: dialog.pasteBusy
                    failed: dialog.pasteFailed
                }
                Label {
                    Layout.fillWidth: true
                    visible: !dialog.frozenTarget && destination.watchMechanism === "polling"
                    text: qsTr("Folder auto-refresh: polling")
                    color: Theme.mOnSurfaceVariant
                    textFormat: Text.PlainText
                }
                Label {
                    Layout.fillWidth: true
                    visible: !dialog.frozenTarget && destination.watchError.length > 0
                    text: destination.watchError
                    textFormat: Text.PlainText
                    color: Theme.error
                    wrapMode: Text.Wrap
                    Accessible.role: Accessible.AlertMessage
                }
                Label {
                    Layout.fillWidth: true
                    visible: !dialog.frozenTarget && destination.error.length > 0
                    text: destination.error
                    textFormat: Text.PlainText
                    color: Theme.error
                    wrapMode: Text.Wrap
                }
                ListView {
                    id: folders
                    Keys.onReturnPressed: if (currentIndex >= 0) {
                                              dialog.pathEdited = false;
                                              destination.openDirectory(destination.rowUri(
                                                                            currentIndex));
                                          }
                    Keys.onEnterPressed: if (currentIndex >= 0) {
                                             dialog.pathEdited = false;
                                             destination.openDirectory(destination.rowUri(
                                                                           currentIndex));
                                         }
                    objectName: "copyFolderList"
                    Layout.fillWidth: true
                    Layout.preferredHeight: Theme.scaled(140)
                    visible: !dialog.frozenTarget && !job.busy && dialog.report.phase < 2
                    clip: true
                    activeFocusOnTab: true
                    enabled: visible
                    keyNavigationEnabled: true
                    model: destination
                    ScrollBar.vertical: ScrollBar {
                        policy: ScrollBar.AsNeeded
                    }
                    delegate: ItemDelegate {
                        id: entry
                        required property int index
                        required property string name
                        required property string entryUri
                        required property bool isDirectory
                        Keys.onReturnPressed: if (enabled) {
                                                  dialog.pathEdited = false;
                                                  destination.openDirectory(entryUri);
                                              }
                        Keys.onEnterPressed: if (enabled) {
                                                 dialog.pathEdited = false;
                                                 destination.openDirectory(entryUri);
                                             }
                        Keys.onSpacePressed: if (enabled) {
                                                 dialog.pathEdited = false;
                                                 destination.openDirectory(entryUri);
                                             }
                        onClicked: {
                            dialog.pathEdited = false;
                            destination.openDirectory(entryUri);
                        }
                        objectName: "copyDestinationRow-" + index
                        activeFocusOnTab: true
                        focusPolicy: Qt.StrongFocus
                        width: folders.width
                        height: Math.max(Theme.touchTargetSize, Theme.scaled(40))
                        enabled: isDirectory && !destination.busy && dialog.canBrowse
                        Accessible.name: name
                        background: Rectangle {
                            color: entry.down ? Theme.primaryContainer : entry.hovered
                                                ? Theme.surfaceContainerHighest : "transparent"
                            radius: Theme.radiusSmall
                            border.width: entry.activeFocus || (folders.activeFocus
                                                                && entry.ListView.isCurrentItem)
                                          ? Theme.focusStrokeWidth : 0
                            border.color: Theme.focusRingColor
                        }
                        contentItem: RowLayout {
                            MaterialIcon {
                                symbol: entry.isDirectory ? "folder" : "draft"
                                opacity: entry.enabled ? 1 : 0.72
                            }
                            Text {
                                Layout.fillWidth: true
                                text: entry.name
                                textFormat: Text.PlainText
                                elide: Text.ElideRight
                                color: Theme.mOnSurface
                                opacity: entry.enabled ? 1 : 0.72
                                font.family: Theme.fontFamily
                            }
                        }
                    }
                }
                Label {
                    id: phaseLabel
                    Layout.fillWidth: true
                    visible: dialog.report.phase > 0
                    objectName: "copyPhaseLabel"
                    text: dialog.cancelling && job.busy ? qsTr("Cancelling…") : job.busy
                                                          && job.pauseRequested ? (
                                                                                      dialog.report.pauseStatus
                                                                                      === "paused"
                                                                                      ? qsTr("Paused") :
                                                                                        qsTr("Pausing… The current step is finishing.")) :
                                                                                  ["", qsTr(
                                                                                       "Checking sources and destination…"),
                                                                                   dialog.report.hardlinks
                                                                                   ? qsTr("Creating hard links…") :
                                                                                     dialog.linkMode
                                                                                     ? qsTr("Creating symbolic links…") :
                                                                                       qsTr("Copying…"),
                                                                                   (dialog.report.errors
                                                                                    ?? dialog.report.failed)
                                                                                   > 0 ? qsTr(
                                                                                             "Finished with errors") :
                                                                                         dialog.creatingLinks
                                                                                         ? qsTr("Finished") :
                                                                                           qsTr("Copy finished"),
                                                                                   dialog.creatingLinks
                                                                                   ? qsTr("Cancelled. Created links are kept.") :
                                                                                     qsTr("Cancelled. Completed copies are kept."),
                                                                                   qsTr("Operations stopped"),
                                                                                   qsTr("Waiting for confirmation")][dialog.report.phase]
                    color: (dialog.report.errors ?? dialog.report.failed) > 0 || dialog.report.phase
                           === 5 ? Theme.error : Theme.mOnSurface
                    wrapMode: Text.Wrap
                    Accessible.role: Accessible.StaticText
                }
                Rectangle {
                    Layout.fillWidth: true
                    height: 4
                    radius: Theme.radiusProgress
                    color: Theme.surfaceContainer
                    visible: job.busy
                    Rectangle {
                        height: parent.height
                        radius: Theme.radiusProgress
                        color: Theme.primary
                        width: parent.width * dialog.fraction
                        objectName: "copyBatchFill"
                        x: Qt.application.layoutDirection === Qt.RightToLeft ? parent.width - width :
                                                                               0
                    }
                }
                Label {
                    objectName: "copyBatchEta"
                    Layout.fillWidth: true
                    visible: job.busy && !dialog.cancelling && !job.pauseRequested
                             && dialog.report.phase === 2 && dialog.report.batchEtaSeconds > 0
                    text: etaText.remaining(dialog.report.batchEtaSeconds || 0)
                    color: Theme.mOnSurfaceVariant
                    wrapMode: Text.Wrap
                }
                Label {
                    objectName: "copyPreflightProgress"
                    Layout.fillWidth: true
                    visible: job.busy && dialog.report.phase === 1
                    //: %1 is the current count or position, %Ln the total number of entries.
                    text: qsTr("Sources checked: %1 of %Ln", "", Number(dialog.report.total)
                               || 0).arg(Format.number(dialog.report.checkedSources || 0))
                    color: Theme.mOnSurfaceVariant
                    wrapMode: Text.Wrap
                }
                // REQ-OPS-951: a direct copy is named, not folded into the total. "5 copied"
                // must not hide that one of them could be incomplete after an interruption.
                Label {
                    objectName: "copyDirectSummary"
                    Layout.fillWidth: true
                    visible: dialog.report.directCopies > 0
                    textFormat: Text.PlainText
                    color: Theme.error
                    wrapMode: Text.Wrap
                    Accessible.role: Accessible.AlertMessage
                    //: %n counts files written directly, without staging.
                    text: qsTr(
                              "%n file(s) were written without a staging copy and may be incomplete if the copy was interrupted.",
                              "", Number(dialog.report.directCopies))
                }
                Label {
                    readonly property var record: dialog.report.uncertainDirect
                    objectName: "copyUncertainDirect"
                    Layout.fillWidth: true
                    visible: !!record
                    color: Theme.error
                    textFormat: Text.PlainText
                    wrapMode: Text.Wrap
                    Accessible.role: Accessible.AlertMessage
                    //: %1 includes skipped ranges and %2 is the incomplete destination path.
                    text: record ? qsTr(
                                       "Direct write interrupted. Logical range processed: %1. Check the destination for an incomplete file: %2").arg(
                                       dialog.sizeText(record.bytes)).arg(Format.displayPath(
                                                                              record.uri)) : ""
                }
                RowLayout {
                    Layout.fillWidth: true
                    visible: job.busy && dialog.report.phase === 2 && !dialog.creatingLinks
                    spacing: Theme.spaceS
                    BusyIndicator {
                        visible: !dialog.report.bytesTotal
                        running: visible && !Motion.reduced
                        Layout.preferredWidth: Theme.spaceL
                        Layout.preferredHeight: Theme.spaceL
                        Accessible.ignored: true
                    }
                    Label {
                        objectName: "copyLogicalTotal"
                        Layout.fillWidth: true
                        //: %1 is a localized storage amount including the unit.
                        text: dialog.report.bytesTotal ? qsTr("Data to copy: %1").arg(
                                                             dialog.sizeText(
                                                                 dialog.report.bytesTotal)) : qsTr(
                                                             "Total data size unknown")
                        color: Theme.mOnSurfaceVariant
                        wrapMode: Text.Wrap
                    }
                }
                Label {
                    objectName: "copyNotProcessed"
                    visible: (!dialog.updateFinished || dialog.report.phase !== 3 || dialog.report.warnings || dialog.report.skipped) && dialog.report.phase >= 3 && dialog.report.phase <= 5
                    //: The numerus argument counts entries in this operation or view. Use the plural forms of the target language.
                    text: qsTr("Not processed: %n", "", dialog.report.unprocessed || 0)
                    color: Theme.mOnSurfaceVariant
                    Layout.fillWidth: true
                }
                Label {
                    objectName: "updateTotals"
                    Layout.fillWidth: true
                    visible: text.length > 0
                    text: dialog.updateSummaryText
                    color: Theme.onSurface
                    font.bold: true
                    wrapMode: Text.Wrap
                }
                Label {
                    objectName: "copyHumanSummary"
                    Layout.fillWidth: true
                    visible: (!dialog.updateFinished || dialog.report.phase !== 3 || dialog.report.warnings || dialog.report.skipped) && dialog.report.phase > 0 && dialog.report.phase !== 1
                             && dialog.report.phase !== 6
                    text: dialog.creatingLinks ?
                              //: %1 processed, %2 linked, %3 errors, %4 warnings.
                              qsTr("Processed %1 · Links created %2 · Errors %3 · Warnings %4").arg(
                                  Format.number(dialog.report.processed)).arg(Format.number(
                                                                                  dialog.report.copied)).arg(
                                  Format.number(dialog.report.errors ?? dialog.report.failed)).arg(
                                  Format.number(dialog.report.warnings)) :
                              //: %1 of %Ln processed, %2 copied, %3 errors, %4 warnings, %5 additional progress detail.
                              qsTr("Processed %1 of %Ln · Copied %2 · Errors %3 · Warnings %4 · %5",
                                   "", Number(dialog.report.total) || 0).arg(Format.number(
                                                                                 dialog.report.processed)).arg(
                                  Format.number(dialog.report.copied)).arg(Format.number(
                                                                               dialog.report.errors
                                                                               ?? dialog.report.failed)).arg(
                                  Format.number(dialog.report.warnings)).arg(dialog.sizeText(
                                                                                 dialog.report.bytes))
                    color: Theme.mOnSurfaceVariant
                    wrapMode: Text.Wrap
                }
                Label {
                    objectName: "copySkipped"
                    Layout.fillWidth: true
                    visible: (!dialog.updateFinished || dialog.report.phase !== 3 || dialog.report.warnings || dialog.report.skipped) && dialog.report.phase >= 2 && dialog.report.phase <= 5
                    //: %1 is the number of skipped conflicts.
                    text: qsTr("Skipped: %1").arg(Format.number(dialog.report.skipped || 0))
                    color: Theme.mOnSurfaceVariant
                    wrapMode: Text.Wrap
                }
                Label {
                    objectName: "copyTransferProgress"
                    Layout.fillWidth: true
                    visible: job.busy && dialog.report.phase === 2
                    text: dialog.report.currentIsTree ? qsTr(
                                                            "Copying folder contents and preserving metadata… Detailed tree progress is not available yet.") :
                                                        dialog.report.currentStage === "finalizing"
                                                        ? qsTr("Data prepared · Verifying and saving the result…") :
                                                          dialog.report.currentTotalBytes !== null
                                                          && dialog.report.currentTotalBytes
                                                          !== undefined ?
                                                              //: %1 is the logical coverage including skipped holes and %2 the total.
                                                              qsTr("Current file: prepared %1 of %2").arg(
                                                                  dialog.sizeText(
                                                                      dialog.report.currentBytes)).arg(
                                                                  dialog.sizeText(
                                                                      dialog.report.currentTotalBytes)) :
                                                              qsTr("Preparing the current file…")
                    color: Theme.mOnSurfaceVariant
                    wrapMode: Text.Wrap
                    textFormat: Text.PlainText
                }
                Rectangle {
                    objectName: "copyTransferBar"
                    Layout.fillWidth: true
                    height: 4
                    radius: Theme.radiusProgress
                    color: Theme.surfaceContainer
                    visible: job.busy && dialog.report.phase === 2 && dialog.report.currentStage
                             === "data" && Number(dialog.report.currentTotalBytes) > 0
                    Rectangle {
                        height: parent.height
                        radius: parent.radius
                        color: Theme.primary
                        objectName: "copyFileFill"
                        x: Qt.application.layoutDirection === Qt.RightToLeft ? parent.width - width :
                                                                               0
                        width: parent.width * (Number(dialog.report.currentTotalBytes) > 0 ? Math.max(
                                                                                                 0, Math.min(
                                                                                                     1, Number(
                                                                                                         dialog.report.currentBytes
                                                                                                         || "0") / Number(
                                                                                                         dialog.report.currentTotalBytes))) :
                                                                                             0)
                    }
                }
                Label {
                    id: estimateLabel
                    objectName: "copyTransferEstimate"
                    Layout.fillWidth: true
                    visible: job.busy && !dialog.cancelling && !job.pauseRequested
                             && dialog.report.pauseStatus !== "paused" && dialog.report.phase === 2
                             && dialog.report.currentStage === "data" && (
                                 dialog.report.currentStalled || Number(
                                     dialog.report.currentSpeedBps) > 0)
                    // One complete sentence per state (REQ-I18N-003): the ETA variant is not
                    // assembled from a separately translated prefix and suffix.
                    text: {
                        if (dialog.report.currentStalled)
                            return qsTr("Waiting for data… Time estimate unavailable.");
                        const rate = dialog.speedText(Number(dialog.report.currentSpeedBps));
                        if (dialog.report.currentEtaSeconds > 0) {
                            const seconds = Number(dialog.report.currentEtaSeconds).toLocaleString(
                                      Qt.locale(), "f", 0);
                            //: %1 is a formatted transfer value. Where present, %2 estimates remaining time.
                            return qsTr("Preparation rate: %1 · current file about %2 s left").arg(
                                        rate).arg(seconds);
                        }
                        //: %1 is a formatted transfer value. Where present, %2 estimates remaining time.
                        return qsTr("Preparation rate: %1").arg(rate);
                    }
                    color: Theme.mOnSurfaceVariant
                    wrapMode: Text.Wrap
                    textFormat: Text.PlainText
                    Accessible.description: estimateTip.text
                    HoverHandler {
                        id: estimateHover
                    }
                    ToolTip {
                        id: estimateTip
                        visible: estimateHover.hovered && estimateLabel.visible
                        delay: 700
                        width: Math.max(128, Math.min(480, dialog.width - 48))
                        text: qsTr(
                                  "The estimate covers preparing the current file's data, including sparse areas. Verification, metadata and committing the result may take additional time.")
                        contentItem: Label {
                            text: estimateTip.text
                            textFormat: Text.PlainText
                            wrapMode: Text.Wrap
                            color: Theme.mOnSurface
                            font.family: Theme.fontFamily
                        }
                        background: Rectangle {
                            color: Theme.surfaceContainerHighest
                            radius: Theme.radiusSmall
                            border.color: Theme.outline
                            border.width: 1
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
                    }
                }
                Label {
                    Layout.fillWidth: true
                    visible: job.busy && dialog.report.current.length > 0
                    text: dialog.report.current
                    textFormat: Text.PlainText
                    elide: Text.ElideMiddle
                    color: Theme.mOnSurfaceVariant
                }
                Label {
                    objectName: "copyHumanSpace"
                    Layout.fillWidth: true
                    visible: !!dialog.report.availableBytes && dialog.report.phase !== 6
                    //: %1 is the estimated storage requirement, %2 the available space.
                    text: qsTr("Data estimate: %1 · Available to you: %2").arg(dialog.sizeText(
                                                                                   dialog.report.requiredBytes)).arg(
                              dialog.sizeText(dialog.report.availableBytes))
                    color: Theme.mOnSurfaceVariant
                    wrapMode: Text.Wrap
                }
                // REQ-OPS-948: the mode, the reason and the consequence, before anything is
                // copied. The text is built here so it is translated like every other string.
                Label {
                    readonly property var space: dialog.report.spaceWarningKind === "short"
                                                 ? Format.spacePair(dialog.report.requiredBytes
                                                                    || "", dialog.report.availableBytes
                                                                    || "") : []
                    objectName: "copyModeWarning"
                    Layout.fillWidth: true
                    visible: dialog.report.copySafety === "direct"
                             && dialog.report.spaceWarningKind.length > 0
                    textFormat: Text.PlainText
                    color: Theme.error
                    wrapMode: Text.Wrap
                    Accessible.role: Accessible.AlertMessage
                    text: dialog.report.spaceWarningKind === "short" ?
                              //: %1 is the estimated storage requirement, %2 the available space.
                              qsTr("Safe copy requires %1, available space is %2. Direct writing can use the safety margin but does not reduce the file size. An interruption may leave an incomplete file. Continue?").arg(
                                  space[0] || qsTr("unknown")).arg(space[1] || qsTr("unknown")) : qsTr(
                                  "The size of every file could not be determined, so free space is no guarantee. Continue?")
                }
                ToolbarButton {
                    onClicked: dialog.chooseRemaining(path.text)
                    objectName: "copyChooseVolume"
                    visible: !job.busy && !!dialog.report.remainingSelection && !dialog.movePending
                             && !dialog.portalImport && !dialog.linkMode
                    text: qsTr("Choose another volume for remaining files")
                    symbol: "folder_open"
                }
                // Only the case the mode label does not cover: the sizes were unknown, so the
                // copy proceeds without a space guarantee. Repeating the numbers here would show
                // the same sentence twice, which is what the first frame of this dialog did.
                Label {
                    objectName: "copySpaceWarning"
                    Layout.fillWidth: true
                    visible: dialog.report.phase === 6 && dialog.report.spaceWarningKind
                             === "unknown"
                    textFormat: Text.PlainText
                    color: Theme.error
                    wrapMode: Text.Wrap
                    Accessible.role: Accessible.AlertMessage
                    text: qsTr(
                              "The size of every file could not be determined, so free space is no guarantee. Continue?")
                }
                Label {
                    Layout.fillWidth: true
                    visible: dialog.report.error.length > 0
                    text: dialog.report.spaceWarningKind === "unreadable" ? qsTr(
                                                                                "Copy stopped because free space could not be measured.") :
                                                                            dialog.report.error
                    textFormat: Text.PlainText
                    color: Theme.error
                    wrapMode: Text.Wrap
                    Accessible.role: Accessible.AlertMessage
                }
                Label {
                    Layout.fillWidth: true
                    visible: dialog.report.truncated
                    text: qsTr(
                              "The first 200 results are shown. Totals include every processed item.")
                    color: Theme.mOnSurfaceVariant
                    wrapMode: Text.Wrap
                }
                ListView {
                    id: results
                    objectName: "copyResults"
                    Layout.fillWidth: true
                    Layout.preferredHeight: Theme.scaled(150)
                    visible: dialog.report.rows.length > 0
                    model: dialog.report.rows
                    clip: true
                    spacing: Theme.small
                    ScrollBar.vertical: ScrollBar {
                        policy: ScrollBar.AsNeeded
                    }
                    delegate: Column {
                        id: resultRow
                        required property var modelData
                        width: results.width
                        Label {
                            width: parent.width
                            text: resultRow.modelData.name
                            textFormat: Text.PlainText
                            elide: Text.ElideRight
                            color: Theme.mOnSurface
                        }
                        Label {
                            width: parent.width
                            text: resultRow.modelData.detail
                            textFormat: Text.PlainText
                            wrapMode: Text.Wrap
                            color: resultRow.modelData.status === "error" ? Theme.error :
                                                                            Theme.mOnSurfaceVariant
                        }
                    }
                }
            }
        }
    }
    footer: Item {
        implicitHeight: copyActions.implicitHeight + Theme.scaled(24)
        GridLayout {
            id: copyActions
            columns: dialog.width < 500 ? 1 : 3
            columnSpacing: Theme.small
            rowSpacing: Theme.small
            width: Math.min(implicitWidth, parent.width - Theme.scaled(48))
            anchors.right: parent.right
            anchors.rightMargin: Theme.dialogInset
            anchors.verticalCenter: parent.verticalCenter
            ToolbarButton {
                objectName: "copyRevealPublished"
                Layout.minimumHeight: Theme.touchTargetSize
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                Layout.columnSpan: copyActions.columns
                visible: !job.busy && dialog.publishedBatch !== null
                text: qsTr("Show copied files")
                wrapText: true
                symbol: "folder_open"
                onClicked: {
                    const batch = dialog.publishedBatch;
                    if (batch && !job.busy)
                        dialog.revealPublished(batch.directory, batch.sources);
                }
            }
            ToolbarButton {
                onClicked: dialog.reportRequested()
                objectName: "copyCompletedReport"
                Layout.minimumHeight: Theme.touchTargetSize
                Layout.fillWidth: true
                visible: !job.busy && (dialog.updateFinished || (job.hasReport && !dialog.updateSummaryText))
                text: qsTr("Show report")
                    wrapText: true
            }
            ToolbarButton {
                onClicked: job.requestPause(!job.pauseRequested)
                objectName: "copyPause"
                Layout.fillWidth: true
                visible: job.busy && (dialog.report.phase === 1 || dialog.report.phase === 2)
                text: job.pauseRequested ? qsTr("Resume") : qsTr("Pause")
                enabled: !dialog.cancelling
            }
            ToolbarButton {
                id: minimizeAction
                onClicked: dialog.close()
                objectName: "copyMinimize"
                visible: job.busy
                Layout.fillWidth: true
                text: qsTr("Minimize")
                symbol: "expand_more"
            }
            ToolbarButton {
                id: startButton
                Keys.onReturnPressed: if (dialog.defaultSkip && enabled)
                                          dialog.submit()
                Keys.onEnterPressed: if (dialog.defaultSkip && enabled)
                                         dialog.submit()
                onClicked: dialog.submit()
                objectName: "copyStart"
                visible: !dialog.updateFinished && !dialog.portalImport && !job.busy && !dialog.report.hardlinks
                Layout.fillWidth: true
                text: dialog.report.phase === 6 ? qsTr("Continue") : dialog.defaultSkip
                                                  || dialog.movePending ? qsTr("Skip") :
                                                                          dialog.linkMode ? qsTr(
                                                                                                "Link") : qsTr(
                                                                                                "Copy")
                symbol: dialog.linkMode ? "link" : "content_copy"
                enabled: !!body.item && dialog.choosingTarget && !destination.busy
                         && (!dialog.savedDecisions.length || dialog.conflicts !== null)
                         && body.item.pathField.text.length > 0 && dialog.sourcesJson.length > 2
            }
            ToolbarButton {
                onClicked: {
                    if (job.busy) {
                        dialog.cancelling = true;
                        job.cancel();
                    } else
                        dialog.close();
                }
                objectName: "copyCancel"
                Layout.fillWidth: true
                text: job.busy ? qsTr("Cancel") : qsTr("Close")
                enabled: !job.busy || !dialog.cancelling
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
    DestinationPicker {
        id: copyChooser
        prefix: "copyFolder"
        onChosen: (uri, location) => {
            if (!dialog.opened || !dialog.canBrowse || destination.busy)
                return;
            dialog.choosingShortcut = false;
            dialog.pathEdited = false;
            // Re-selecting the same path must also revalidate saved decisions.
            if (body.item.pathField.text === location)
                body.item.pathField.revalidateDestination();
            else
                body.item.pathField.text = location;
            dialog.pickedUri = uri;
            destination.openDirectory(uri);
        }
    }
    FilenamePastePolicy {
        id: copyTargetNamePaste
        target: body.item?.nameField ?? null
        plainText: true
    }
    Timer {
        onTriggered: if (nameCheck.pending && !copyNames.report) nameCheck.open()
        interval: 150
        running: nameCheck.pending && !copyNames.report
    }
    Dialog {
        id: nameCheck
        property bool pending: false
        property bool automatic: false
        property string target: ""
        function discard(): void {
            pending = false;
            copyNames.inspect("", "");
            close();
        }
        function proceed(): void {
            if (!pending || !dialog.visible || job.busy || !copyNames.ready ||
                    target !== (dialog.frozenTarget ? dialog.frozenUri : body.item.pathField.text)) {
                discard();
                return;
            }
            discard();
            dialog.dispatchCopy(automatic);
        }
        onRejected: discard()
        objectName: "copyNameCheck"
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(dialog.width, Theme.scaled(560))
        padding: Theme.dialogInset
        modal: true
        closePolicy: Popup.CloseOnEscape
        background: Rectangle {
            color: Theme.surfaceContainerHigh
            radius: Theme.radiusDialog
            border.color: Theme.outline
            border.width: 1
        }
        contentItem: ColumnLayout {
            spacing: Theme.spaceM
            NameReview {
                id: copyNames
                onReportChanged: {
                    if (!nameCheck.pending || !report)
                        return;
                    if (report.skip || (!report.failed && !report.uncertain && !report.affected)) {
                        const checked = report;
                        Qt.callLater(function() {
                            if (copyNames.report === checked && nameCheck.pending)
                                nameCheck.proceed();
                        });
                    } else if (!nameCheck.visible) {
                        nameCheck.open();
                    }
                }
                Layout.fillWidth: true
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                ToolbarButton {
                    onClicked: nameCheck.discard()
                    text: qsTr("Cancel")
                    symbol: "close"
                }
                ToolbarButton {
                    onClicked: nameCheck.proceed()
                    objectName: "confirmCopyNames"
                    enabled: copyNames.ready
                    text: qsTr("Continue")
                    symbol: "content_copy"
                }
            }
        }
    }
    CopyJob {
        id: job
        onDirectoryChanged: directory => dialog.directoryChanged(directory)
        onEntriesPublished: (directory, sources) => {
            dialog.publishedBatch = { directory, sources };
            dialog.entriesPublished(directory, sources);
        }
        onBusyChanged: if (busy) {
                           dialog.publishedBatch = null;
                       } else {
                           // Continue must resubmit exactly the policy that triggered the space prompt.
                           if (dialog.report.phase !== 6)
                               dialog.conflictRequest = "";
                           if (dialog.visible)
                               Qt.callLater(dialog.refreshConflicts);
                       }
        objectName: "copyJob"
        conflictExceptions: dialog.conflictRequest || JSON.stringify(dialog.exceptions)
    }
    FolderModel {
        id: destination
        onRefreshApplied: dialog.refreshObservedFolder()
        onLocationChanged: if (body.item && !dialog.pathEdited && !dialog.frozenTarget)
                               body.item.pathField.text = location
        onCreatingDirectoryChanged: {
            if (!creatingDirectory && dialog.visible && dialog.creatingTarget
                    && creationError.length)
                Qt.callLater(() => {
                    if (!destination.creatingDirectory && dialog.visible && dialog.creatingTarget
                            && destination.creationError.length)
                        body.item.nameField.forceActiveFocus();
                });
        }
        onDirectoryCreated: row => {
            if (dialog.visible && dialog.creatingTarget) {
                dialog.creatingTarget = false;
                dialog.pathEdited = false;
                destination.openRow(row);
                body.item.pathField.forceActiveFocus();
            }
        }
        objectName: "copyDestinationModel"
    }
}
