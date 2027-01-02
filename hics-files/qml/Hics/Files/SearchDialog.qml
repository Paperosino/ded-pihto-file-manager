pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native
import Hics.Motion 1.0 as HM

Dialog {
    id: dialog
    required property HM.MotionHost motionStage
    // Motion follows committed UI state. No completion handler can open the
    // popup, submit a query or resurrect a previous snapshot.
    readonly property bool querySurface: visible && !recentMode && !branchMode &&
                                         !loadingDefinition
    readonly property HM.MotionValue filtersMotion: HM.MotionValue {
        target: dialog.querySurface && dialog.opened ? 1 : 0
        profile: HM.MotionProfile.Compact
    }
    readonly property HM.MotionValue hitsMotion: HM.MotionValue {
        target: dialog.querySurface && input.text.trim().length && results.count ? 1 : 0
        profile: HM.MotionProfile.Compact
    }
    // The overlay can still have the previous size on the first resize frame.
    readonly property var hostWindow: parent ? parent.Window.window : null
    readonly property real hostWidth: hostWindow ? hostWindow.width : (parent ? parent.width : 0)
    readonly property real hostHeight: hostWindow ? hostWindow.height : (parent ? parent.height : 0)
    readonly property bool pathColumn: width >= 700
    property var returning: null
    property Item owner
    property string folderUri: ""
    property bool walk: false
    property bool usageVisible: false
    property bool byContent: false
    readonly property bool fullText: !recentMode && !branchMode && (byContent || input.text.trim(
                                                                        ).startsWith("content:"))
    property bool everywhere: false
    readonly property var report: search.snapshot.length ? JSON.parse(search.snapshot) : ({})
    property bool branchMode: false
    property bool recentMode: false
    property bool unavailable: false
    property string resolvingUri: ""
    property var unavailableUris: []
    property var recentIssues: ({})
    function issueText(uri) {
        switch (recentIssues[uri]) {
        case "missing":
            return qsTr("File not found. Check the location or reconnect the drive.")
        case "denied":
            return qsTr("Access denied. Check the file permissions.")
        case "unavailable":
            return qsTr("This file is unavailable.")
        default:
            return "";
        }
    }
    readonly property int unavailableCount: unavailableUris.length
    property string portableUri: ""
    property string portableTitle: ""
    property bool loadingDefinition: false
    property bool systemSleeping: false
    readonly property bool queryPending: search.busy && !recentMode && !branchMode &&
                                         !loadingDefinition && input.text.trim().length > 0
    signal reveal(var item, var hit, var receipt)
    function resumeResults(view, receipt) {
        owner = view;
        recentMode = receipt.recent;
        branchMode = receipt.branch;
        folderUri = receipt.root;
        walk = receipt.walk;
        everywhere = receipt.everywhere;
        byContent = receipt.content;
        portableUri = receipt.portable;
        portableTitle = receipt.title;
        input.text = receipt.filter;
        returning = receipt;
        open();
    }
    function restoreResults() {
        const saved = returning;
        if (!saved || !opened || search.busy || debounce.running)
            return;
        const page = Math.min(saved.page, Math.max(0, (report.pages || 1) - 1));
        if (page !== (report.page || 0)) {
            search.page(page);
            return;
        }
        returning = null;
        results.forceLayout();
        const match = results.model.findIndex(row => row.uri === saved.uri);
        results.currentIndex = match >= 0 ? match : Math.min(saved.index, results.count - 1);
        results.forceLayout();
        results.contentY = results.originY + Math.min(saved.scroll, Math.max(0, results.contentHeight - results.height));
        if (results.currentIndex >= 0)
            results.positionViewAtIndex(results.currentIndex, ListView.Contain);
        focusResults();
    }
    signal placesChanged
    property bool savingHere: false
    property string saveNotice: ""
    readonly property string queryRoot: everywhere && owner ? owner.directoryModel.homeLocation() :
                                                              folderUri

    readonly property string queryText: byContent && !input.text.trim().startsWith("content:")
                                        ? "content:" + input.text : input.text
    function beginSave() {
        saveNotice = "";
        saveName.shown = true;
        saveName.forceActiveFocus(Qt.ShortcutFocusReason);
        saveName.selectAll();
    }
    function dismissSave() {
        if (savingHere) {
            savingHere = false;
            search.cancelSave();
        }
        saveName.shown = false;
        namePaste.invalidateScope();
        input.forceActiveFocus();
    }
    function commitSave() {
        if (!saveAction.enabled || !saveName.text.trim() || saveName.inputMethodComposing
                || namePaste.confirmationBlocked)
            return;
        saveDelay.elapsed = false;
        savingHere = true;
        search.saveToPlaces(queryRoot, queryText, saveName.text.trim());
    }
    function openBranch() {
        debounce.stop();
        usageVisible = false;
        byContent = false;
        everywhere = false;
        walk = true;
        branchMode = true;
        search.branch(folderUri);
        results.forceActiveFocus();
    }
    function showPortable(view, uri) {
        owner = view;
        branchMode = false;
        recentMode = false;
        everywhere = false;
        byContent = false;
        walk = false;
        folderUri = "";
        loadingDefinition = true;
        portableUri = uri;
        portableTitle = "";
        unavailable = false;
        input.clear();
        if (opened)
            search.loadPortable(uri);
        else
            open();
    }
    function showRecent(view) {
        owner = view;
        branchMode = false;
        recentMode = true;
        everywhere = false;
        loadingDefinition = false;
        portableUri = "";
        portableTitle = "";
        folderUri = "";
        unavailableUris = [];
        recentIssues = ({});
        resolvingUri = "";
        byContent = false;
        walk = false;
        unavailable = false;
        input.clear();
        // Start XBEL during entry. Waiting for the transition and then the
        // normal search delay would miss the first progress frame.
        search.recent();
        if (!opened)
            open();
    }
    function showIndexSettings(view) {
        everywhere = false;
        showFor(view, "");
        usageVisible = true;
        search.inspect_usage();
    }
    function showFor(view, query) {
        branchMode = false;
        recentMode = false;
        loadingDefinition = false;
        portableUri = "";
        portableTitle = "";
        owner = view;
        folderUri = view.activeDirectoryModel.canonicalLocation(view.activeLocation);
        byContent = false;
        walk = false;
        input.text = query;
        if (opened)
            restart();
        else
            open();
    }
    function submit() {
        debounce.stop();
        if (branchMode || loadingDefinition || recentMode || !visible || !owner || !input.text.trim(
                    ).length || input.inputMethodComposing)
            return;
        if (queryText.trim() !== "content:")
            search.run(queryRoot, queryText, walk && !fullText);
    }
    function restart() {
        savingHere = false;
        saveNotice = "";
        saveName.shown = false;
        saveName.clear();
        namePaste.invalidateScope();
        unavailable = false;
        if (branchMode || recentMode || loadingDefinition)
            return;
        debounce.stop();
        search.cancel();
        if (visible && input.text.trim().length && !input.inputMethodComposing)
            debounce.restart();
    }
    function changePage(step) {
        const source = step > 0 ? nextPage : previousPage;
        const reverse = step > 0 ? previousPage : nextPage;
        const focused = source.activeFocus;
        search.page(report.page + step);
        // page() publishes synchronously. Keep keyboard navigation on the
        // pager when the control that just fired becomes disabled.
        if (focused && opened && !source.enabled && reverse.enabled)
            reverse.forceActiveFocus(Qt.OtherFocusReason);
    }
    // Match only the displayed fields. Never interpolate a URI into a label.
    readonly property var recentPattern: {
        const term = recentMode ? input.text.trim() : "";
        if (!term)
            return null;
        // XBEL local paths are bounded at 4096 bytes. Do not compile a pasted megabyte.
        if (term.length > 4096)
            return /(?!)/;
        return new RegExp(term.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), "i");
    }
    function markedFolder(folder, match) {
        function plain(value) {
            return value.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
        }
        const end = match.index + match[0].length;
        return plain(folder.slice(0, match.index)) + "<b><u>" + plain(match[0])
                + "</u></b>" + plain(folder.slice(end));
    }
    signal previewResult(var hit)
    signal openResult(var source, var hit)
    property int resultGeneration: 0
    property string resolvingAction: ""
    property var opening: null
    readonly property var selectedHit: results.model[results.currentIndex] || null
    readonly property bool actionsReady: visible && !!owner && !!selectedHit
                                         && !search.busy && !debounce.running
                                         && !input.inputMethodComposing && !loadingDefinition
    function focusResults() {
        if (selectedHit)
            results.forceActiveFocus();
        else
            input.forceActiveFocus();
    }
    function pick(hit, action = "reveal") {
        // QML wraps delegate modelData separately from the original JavaScript row.
        // Resolve by URI, never by the old position in a replaced model.
        if (!actionsReady || !hit || !hit.uri)
            return;
        hit = results.model.find(row => row.uri === hit.uri);
        if (!hit)
            return;
        if (action === "copy") {
            owner.activeDirectoryModel.copyUris([hit.uri], 0);
            return;
        }
        if (recentMode) {
            unavailable = false;
            resolvingAction = action;
            resolvingUri = hit.uri;
            search.resolveRecent(hit.uri);
            return;
        }
        perform(hit, action);
    }
    function perform(hit, action) {
        const view = owner;
        if (action === "preview") {
            previewResult(hit);
        } else if (action === "open") {
            opening = hit;
            close();
        } else {
            const receipt = {uri: hit.uri, index: results.model.findIndex(row => row.uri === hit.uri),
                             scroll: Math.max(0, results.contentY - results.originY), page: report.page || 0,
                             recent: recentMode, branch: branchMode, root: folderUri, walk,
                             everywhere, content: byContent, portable: portableUri,
                             title: portableTitle, filter: input.text};
            close();
            reveal(view, hit, receipt);
        }
    }
    function suspendIdle() {
        systemSleeping = true;
        search.setSystemSleeping(true, !visible);
    }
    function resumeIdle() {
        if (!systemSleeping)
            return;
        systemSleeping = false;
        search.setSystemSleeping(false, !visible);
    }
    onOpened: {
        input.forceActiveFocus();
        input.selectAll();
        if (returning) {
            debounce.stop();
            if (recentMode)
                search.recent();
            else if (branchMode)
                search.branch(folderUri);
            else
                submit();
            Qt.callLater(restoreResults);
        } else if (loadingDefinition)
            search.loadPortable(portableUri);
        else if (!recentMode)
            restart();
    }
    onAboutToHide: {
        returning = null;
        deletion.close();
        savingHere = false;
        saveName.shown = false;
        saveName.clear();
        namePaste.invalidateScope();
        saveNotice = "";
        usageVisible = false;
        debounce.stop();
        search.cancel();
        searchPaste.invalidateScope();
    }
    Component.onCompleted: {
        motionStage.track(filtersMotion);
        motionStage.track(hitsMotion);
        if (!systemSleeping)
            search.idle();
    }
    onClosed: {
        coverageDialog.close();
        builder.close();
        definitions.close();
        branchMode = false;
        recentMode = false;
        everywhere = false;
        byContent = false;
        walk = false;
        loadingDefinition = false;
        portableUri = "";
        portableTitle = "";
        folderUri = "";
        unavailable = false;
        unavailableUris = [];
        recentIssues = ({});
        resolvingUri = "";
        searchPaste.invalidateScope();
        if (owner && owner.visible)
            owner.forceActiveFocus();
        const source = owner;
        const hit = opening;
        owner = null;
        opening = null;
        if (hit)
            openResult(source, hit);
        if (!systemSleeping)
            search.idle();
    }
    objectName: "searchDialog"
    parent: Overlay.overlay
    width: Math.max(0, Math.min(840, hostWidth - Theme.space3XL))
    height: Math.max(0, Math.min(660, hostHeight - Theme.space3XL))
    x: Math.round((hostWidth - width) / 2)
    y: Math.round((hostHeight - height) / 2)
    padding: Theme.padXL
    modal: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    background: Rectangle {
        radius: Theme.radiusLarge
        color: Theme.surfaceContainerHigh
        border.color: Theme.outline
    }
    Dialog {
        id: coverageDialog
        function retry() {
            close();
            if (dialog.fullText) {
                dialog.byContent = false;
                input.text = input.text.trim().replace(/^content:/, "");
            }
            dialog.walk = true;
            dialog.restart();
            dialog.submit();
        }
        onClosed: if (dialog.visible)
                      input.forceActiveFocus()
        objectName: "coverageDialog"
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(dialog.width, Theme.space2XL * 21)
        height: Math.min(dialog.height, Theme.space2XL * 15)
        padding: Theme.spaceM
        modal: true
        focus: true
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
        background: Rectangle {
            radius: Theme.radiusLarge
            color: Theme.surfaceContainerHigh
            border.color: Theme.outline
            border.width: 1
        }
        contentItem: ColumnLayout {
            spacing: Theme.spaceS
            RowLayout {
                Label {
                    Layout.fillWidth: true
                    text: qsTr("Search coverage")
                    color: Theme.onSurface
                    font.pixelSize: Theme.fontNormal
                    wrapMode: Text.Wrap
                }
                ToolbarButton {
                    onClicked: coverageDialog.close()
                    text: qsTr("Close")
                    symbol: "close"
                }
            }
            ScrollView {
                Layout.fillWidth: true
                Layout.fillHeight: true
                contentWidth: availableWidth
                clip: true
                Label {
                    objectName: "coverageExplanation"
                    width: parent.width
                    color: Theme.onSurface
                    textFormat: Text.PlainText
                    wrapMode: Text.WrapAnywhere
                    text: {
                        if (!coverageDialog.visible)
                            return "";
                        const lines = [Format.displayPath(dialog.queryRoot)];
                        lines.push(qsTr("View-only hiding and .hidden do not exclude matches from search."));
                        const report = dialog.report;
                        lines.push(report.content ? qsTr("Indexed document text only. Skipped files are not searched.") :
                                   report.nameOnly ? qsTr("Names only. File contents were not searched.") :
                                   qsTr("Names and metadata only. File contents were not searched."));
                        if (report.indexUnavailable)
                            lines.push(qsTr("Index unavailable. Showing results from a folder scan."));
                        if (report.scanIncomplete)
                            lines.push(incompleteStatus.text);
                        const notes = report.coverage || [];
                        for (const note of notes) {
                            const reason = note.reason === "stale" ? qsTr("Index entry could not be verified") :
                                           note.reason === "excluded" ? qsTr("Excluded by folder settings") : qsTr("Skipped");
                            //: %1 explains a gap, %2 is the accessible portion of a relative directory path.
                            lines.push(Format.pair(qsTr("%1: %2"), reason, Format.displayPath(note.folder)));
                        }
                        if (notes.length >= 32)
                            lines.push(qsTr("Only the first 32 locations are listed."));
                        return lines.join("\n\n");
                    }
                }
            }
            ToolbarButton {
                onClicked: coverageDialog.retry()
                objectName: "repeatCoverageWalk"
                Layout.fillWidth: true
                text: dialog.fullText ? qsTr("Scan file names instead") : qsTr("Repeat folder scan")
                enabled: !search.busy && !dialog.report.rootUnavailable && !dialog.report.excluded
                symbol: "refresh"
                wrapText: true
            }
        }
    }
    Dialog {
        id: builder
        property var tokens: []
        property var initialTokens: []
        readonly property var groups: [
            [qsTr("Type"), [["type:file", qsTr("Files")], ["type:dir", qsTr("Folders")]]],
            [qsTr("Modified"), [["mtime:<last1d", qsTr("Last 24 hours")], ["mtime:<last7d", qsTr("Last 7 days")], ["mtime:<last30d", qsTr("Last 30 days")]]],
            [qsTr("Size"), [["size:0", qsTr("Empty files")], ["size:<1M", qsTr("Under 1 MiB")], ["size:>=1M", qsTr("At least 1 MiB")], ["size:>=1G", qsTr("At least 1 GiB")]]],
            [qsTr("Exclude"), [["-name:.tmp", ".tmp"], ["-name:.bak", ".bak"], ["-name:~", "~"]]],
            [qsTr("Folder tags"), tagOptions()]
        ]
        function tagOptions() {
            const tags = JSON.parse(tagSource.tagSnapshot || "{}").tags || [];
            const names = tags.map(tag => tag.name).filter(name => !/["\\\r\n|()]/.test(name) && !/(^|\s)or(\s|$)/i.test(name));
            for (const token of initialTokens) {
                if (token.startsWith('"tag:') && !names.includes(token.slice(5, -1)))
                    names.unshift(token.slice(5, -1));
            }
            return names.map(name => ['"tag:' + name + '"', name]);
        }
        function parse(text) {
            if (/[|()]/.test(text) || /(^|\s)or(\s|$)/i.test(text))
                return null;
            const parts = text.match(/"tag:[^"\\\r\n]+"|[^\s]+/g) || [];
            if (parts.join(" ") !== text.trim().replace(/ +/g, " ") && parts.join(" ") !== text.trim())
                return null;
            const used = new Set();
            for (const part of parts) {
                if (/^"tag:[^"\\\r\n]+"$/.test(part))
                    continue;
                const group = groups.slice(0, 4).findIndex(g => g[1].some(v => v[0] === part));
                if (group < 0 || (group < 3 && used.has(group)))
                    return null;
                used.add(group);
            }
            return parts;
        }
        function describe(token: string): string {
            for (const group of groups) {
                const option = group[1].find(pair => pair[0] === token);
                if (option)
                    return group[0] + " · " + option[1];
            }
            //: %1 is the tag name retained in the query.
            return token.startsWith('"tag:') ? qsTr("Folder tag · %1").arg(token.slice(5, -1)) : token;
        }
        function toggle(group, value) {
            const current = tokens.includes(value);
            tokens = tokens.filter(token => token !== value && (group >= 3 || !groups[group][1].some(v => v[0] === token)));
            if (!current)
                tokens = tokens.concat([value]);
            input.text = tokens.join(" ");
        }
        onOpened: {
            tokens = parse(input.text) || [];
            initialTokens = tokens;
            tagSource.scanTags(dialog.folderUri, false);
            toText.forceActiveFocus();
        }
        onClosed: {
            tagSource.scanTags("", false);
            if (dialog.visible)
                input.forceActiveFocus();
        }
        objectName: "conditionBuilder"
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(dialog.width, Theme.space2XL * 22)
        height: Math.min(dialog.height, Theme.space2XL * 19)
        padding: Theme.spaceM
        modal: true
        focus: true
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
        background: Rectangle {
            radius: Theme.radiusLarge
            color: Theme.surfaceContainerHigh
            border.color: Theme.outline
            border.width: 1
        }
        contentItem: ColumnLayout {
            spacing: Theme.spaceS
            RowLayout {
                Label {
                    //: %1 is the number of matches for the current search.
                    readonly property string countTemplate: qsTr("Matches: %1")
                    objectName: "conditionCount"
                    Layout.fillWidth: true
                    color: Theme.onSurface
                    text: !input.text.trim() ? qsTr("Conditions") : search.busy || debounce.running ? qsTr("Searching…") : dialog.report.failed || dialog.report.invalidQuery ? qsTr("Search failed") : countTemplate.arg(Format.number(dialog.report.totalRows || results.count))
                }
                ToolbarButton {
                    id: toText
                    onClicked: builder.close()
                    objectName: "conditionsToText"
                    text: qsTr("Edit text")
                }
            }
            ScrollView {
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                contentWidth: availableWidth
                Column {
                    width: parent.width
                    spacing: Theme.spaceM
                    Label {
                        objectName: "conditionPreview"
                        width: parent.width
                        text: input.text
                        visible: text.length > 0
                        textFormat: Text.PlainText
                        color: Theme.onSurface
                        wrapMode: Text.WrapAnywhere
                    }
                    Repeater {
                        model: builder.groups
                        delegate: Column {
                            id: section
                            required property int index
                            required property var modelData
                            width: parent.width
                            Label {
                                text: section.modelData[0]
                                color: Theme.onSurfaceVariant
                            }
                            Flow {
                                width: parent.width
                                spacing: Theme.spaceXS
                                Repeater {
                                    model: section.modelData[1]
                                    delegate: ToolbarButton {
                                        required property var modelData
                                        onClicked: builder.toggle(section.index, modelData[0])
                                        objectName: "condition-" + modelData[0]
                                        width: Math.min(section.width, implicitWidth)
                                        wrapText: true
                                        text: modelData[1]
                                        checked: builder.tokens.includes(modelData[0])
                                    }
                                }
                            }
                            Label {
                                visible: section.index === 4 && !section.modelData[1].length
                                text: qsTr("No tags in this folder")
                                color: Theme.onSurfaceVariant
                            }
                        }
                    }
                }
            }
        }
        PlacesModel { id: tagSource }
    }
    Dialog {
        id: deletion
        onOpened: abandon.forceActiveFocus()
        onAccepted: {
            debounce.stop();
            dialog.usageVisible = false;
            search.clear_catalog();
            input.forceActiveFocus();
        }
        objectName: "indexDeletion"
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(dialog.width, 480)
        padding: Theme.padXL
        modal: true
        focus: true
        closePolicy: Popup.CloseOnEscape
        background: Rectangle {
            radius: Theme.radiusLarge
            color: Theme.surfaceContainerHigh
            border.color: Theme.outline
        }
        contentItem: ColumnLayout {
            spacing: Theme.spaceM
            Label {
                Layout.fillWidth: true
                text: qsTr("Delete index?")
                color: Theme.onSurface
                font.pixelSize: Theme.fontLarge
                wrapMode: Text.Wrap
            }
            Label {
                Layout.fillWidth: true
                text: qsTr("Stored search data for all folders will be deleted. Files and the current query will stay. Indexing pauses until the next indexed search, which rebuilds the index.")
                color: Theme.onSurface
                font.pixelSize: Theme.fontNormal
                wrapMode: Text.Wrap
            }
            Flow {
                Layout.fillWidth: true
                spacing: Theme.spaceS
                ToolbarButton {
                    id: abandon
                    onClicked: deletion.reject()
                    objectName: "cancelIndexDeletion"
                    text: qsTranslate("PropertiesDialog", "Cancel")
                }
                ToolbarButton {
                    onClicked: deletion.accept()
                    objectName: "confirmIndexDeletion"
                    text: qsTr("Delete index")
                    symbol: "delete"
                }
            }
        }
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceM
        RowLayout {
            Layout.fillWidth: true
            MaterialIcon {
                symbol: dialog.recentMode ? "history" : "search"
                color: Theme.primary
            }
            Label {
                textFormat: Text.PlainText
                Layout.minimumWidth: 0
                elide: Text.ElideMiddle
                text: dialog.branchMode ? qsTr("Branch view") : dialog.portableTitle || (
                                              dialog.recentMode ? qsTr("Recent files") : qsTr(
                                                                      "Find files"))
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontExtraLarge
                color: Theme.onSurface
                Layout.fillWidth: true
            }
            ToolbarButton {
                onClicked: {
                    dialog.usageVisible = !dialog.usageVisible;
                    if (dialog.usageVisible)
                        search.inspect_usage();
                }
                objectName: "inspectIndex"
                visible: !dialog.recentMode && !dialog.branchMode
                checked: dialog.usageVisible
                text: qsTr("Index settings")
                symbol: "info"
                compact: true
            }
            ToolbarButton {
                onClicked: dialog.close()
                objectName: "closeSearchDialog"
                text: dialog.queryPending ? qsTranslate("PropertiesDialog", "Cancel") : qsTr(
                                                "Close")
                symbol: "close"
                compact: !dialog.queryPending || dialog.width < 560
            }
        }
        Rectangle {
            visible: dialog.usageVisible
            Layout.fillWidth: true
            implicitHeight: Math.min(dialog.height / 5, usageText.implicitHeight) + clearIndex.height + 3 * Theme.spaceM
            radius: Theme.medium
            color: Theme.surfaceContainer
            ToolbarButton {
                id: clearIndex
                onClicked: deletion.open()
                objectName: "clearCatalog"
                anchors.bottom: parent.bottom
                anchors.left: parent.left
                anchors.margins: Theme.spaceM
                enabled: search.usage.startsWith("[") && JSON.parse(search.usage).length > 0
                text: qsTr("Delete index")
                symbol: "delete"
            }
            ScrollView {
                anchors.top: parent.top
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.bottom: clearIndex.top
                anchors.margins: Theme.spaceM
                clip: true
                contentWidth: availableWidth
                Label {
                    id: usageText
                    objectName: "indexUsage"
                    width: parent.width
                    color: Theme.onSurface
                    font.family: Theme.fontFamily
                    font.pixelSize: Theme.fontNormal
                    textFormat: Text.PlainText
                    wrapMode: Text.WrapAnywhere
                    text: {
                        if (!dialog.usageVisible || !search.usage || search.usage === "pending")
                            return qsTr("Measuring index…");
                        if (search.usage === "error")
                            return qsTr("Index unavailable. Try again after indexing finishes.");
                        const rows = JSON.parse(search.usage);
                        const sizes = rows.map(r => r.root + "  ·  " + Format.dataSizeText(
                                                        r.bytes));
                        const amounts = sizes.length ? sizes.join("\n") : qsTr("No index stored.");
                        return [amounts, qsTr(
                                    "Exclude a folder with .hics-noindex. To disable all indexing, set search.index.enabled = false in config.toml.")].join(
                                    "\n");
                    }
                }
            }
        }
        TextField {
            id: input
            QueryTools { editor: input; scopeFocused: dialog.activeFocus; pastePolicy: searchPaste }
            Keys.onPressed: event => {
                if (dialog.recentMode && !input.inputMethodComposing && !event.modifiers
                        && (event.key === Qt.Key_Down || event.key === Qt.Key_Up)) {
                    event.accepted = true;
                    if (results.count) {
                        const step = event.key === Qt.Key_Down ? 1 : -1;
                        results.currentIndex = Math.max(0, Math.min(results.count - 1,
                                                                    results.currentIndex + step));
                        results.positionViewAtIndex(results.currentIndex, ListView.Contain);
                    }
                    return;
                }
                if (event.key === Qt.Key_S && event.modifiers === Qt.ControlModifier
                        && saveAction.visible && saveAction.enabled) {
                    event.accepted = true;
                    if (!event.isAutoRepeat)
                        dialog.beginSave();
                }
            }
            onTextChanged: dialog.restart()
            onInputMethodComposingChanged: dialog.restart()
            onAccepted: dialog.recentMode ? dialog.pick(results.model[results.currentIndex]) : dialog.submit()
            visible: !dialog.branchMode
            readOnly: dialog.loadingDefinition
            objectName: "searchQuery"
            maximumLength: 1048576
            ContextMenu.menu: TextPasteMenu {
                editor: input
                policy: searchPaste
            }
            Layout.fillWidth: true
            implicitHeight: Theme.rowHeights[4]
            leftPadding: Theme.padXL
            rightPadding: Theme.padXL
            color: Theme.onSurface
            placeholderTextColor: Theme.onSurfaceVariant
            placeholderText: dialog.recentMode ? qsTr("Search by name or folder") :
                             dialog.fullText ? qsTr("Search for words in files") : qsTr(
                                                   "Search by name")
            Accessible.name: placeholderText
            font.family: Theme.fontFamily
            selectByMouse: true
            selectionColor: Theme.primaryContainer
            selectedTextColor: Theme.onPrimaryContainer
            background: Rectangle {
                radius: height / 2
                color: Theme.surfaceContainerLow
                border.width: Theme.focusStrokeWidth
                border.color: input.activeFocus ? Theme.focusRingColor : "transparent"
            }
        }
        TextPasteStatus {
            objectName: "searchPasteStatus"
            policy: searchPaste
        }
        Flow {
            objectName: "searchFilters"
            transform: Translate {
                y: dialog.querySurface ? Theme.spaceXS * (dialog.filtersMotion.value - 1) : 0
            }
            visible: !dialog.recentMode && !dialog.branchMode
            Layout.fillWidth: true
            spacing: Theme.spaceXS
            ToolbarButton {
                onClicked: coverageDialog.open()
                objectName: "showSearchCoverage"
                visible: !search.busy && !debounce.running && input.text.trim().length > 0
                text: qsTr("Search coverage")
                symbol: "info"
            }
            ToolbarButton {
                onClicked: builder.open()
                objectName: "searchConditions"
                text: qsTr("Conditions")
                enabled: !dialog.loadingDefinition && !dialog.fullText && input.text.length <= 4096 && builder.parse(input.text) !== null
                toolTipText: enabled ? text : qsTr("Edit this expression in text mode")
            }
            ToolbarButton {
                onClicked: dialog.openBranch()
                objectName: "branchView"
                text: qsTr("Branch view")
                symbol: "folder"
                visible: !dialog.portableUri && dialog.folderUri.startsWith("file:")
            }
            ToolbarButton {
                onClicked: {
                    dialog.everywhere = false;
                    dialog.restart();
                }
                objectName: "searchSubtree"
                text: qsTr("This folder and subfolders")
                checked: !dialog.everywhere
            }
            ToolbarButton {
                onClicked: {
                    dialog.everywhere = true;
                    dialog.restart();
                }
                objectName: "searchHome"
                text: qsTr("Home folder")
                checked: dialog.everywhere
            }
            ToolbarButton {
                onClicked: {
                    dialog.byContent = !dialog.fullText;
                    if (!dialog.byContent)
                        input.text = input.text.trim().replace(/^content:/, "");
                    dialog.walk = false;
                    input.forceActiveFocus();
                    dialog.restart();
                }
                objectName: "searchContent"
                text: qsTr("File contents")
                checked: dialog.fullText
            }
            ToolbarButton {
                onClicked: {
                    dialog.walk = !dialog.walk;
                    dialog.restart();
                }
                objectName: "searchWalk"
                text: qsTr("Without index")
                enabled: !dialog.fullText
                checked: dialog.walk && !dialog.fullText
            }
            ToolbarButton {
                id: saveAction
                objectName: "saveSearchAction"
                text: qsTr("Save search to Places")
                symbol: "bookmark_add"
                visible: dialog.queryRoot.startsWith("file:") && !dialog.loadingDefinition
                enabled: !search.saving && !search.busy && !debounce.running &&
                         !input.inputMethodComposing && !searchPaste.confirmationBlocked && !
                         !input.text.trim() && dialog.queryText.trim() !== "content:" &&
                         !dialog.report.invalidQuery && !dialog.report.failed
                onClicked: dialog.beginSave()
            }
            ToolbarButton {
                onClicked: definitions.open()
                objectName: "manageSmartFolders"
                text: qsTr("Smart folders")
                symbol: "folder"
                enabled: !search.saving
            }
        }
        RowLayout {
            Layout.fillWidth: true
            visible: saveName.shown
            TextField {
                id: saveName
                property bool shown: false
                objectName: "savedSearchName"
                Layout.fillWidth: true
                implicitHeight: Theme.rowHeights[4]
                leftPadding: Theme.padXL
                rightPadding: Theme.padXL
                color: Theme.onSurface
                placeholderTextColor: Theme.onSurfaceVariant
                font.family: Theme.fontFamily
                selectByMouse: true
                selectionColor: Theme.primaryContainer
                selectedTextColor: Theme.onPrimaryContainer
                background: Rectangle {
                    radius: height / 2
                    color: Theme.surfaceContainerLow
                    border.width: Theme.focusStrokeWidth
                    border.color: saveName.activeFocus ? Theme.focusRingColor : "transparent"
                }
                maximumLength: 256
                readOnly: search.saving
                placeholderText: qsTr("Saved search name")
                Accessible.name: placeholderText
                onAccepted: dialog.commitSave()
                Keys.onEscapePressed: dialog.dismissSave()
                ContextMenu.menu: TextPasteMenu {
                    editor: saveName
                    policy: namePaste
                }
            }
            ToolbarButton {
                objectName: "savedSearchCommit"
                visible: !dialog.savingHere
                text: qsTr("Save")
                enabled: saveAction.enabled && !!saveName.text.trim() &&
                         !saveName.inputMethodComposing && !namePaste.confirmationBlocked
                onClicked: dialog.commitSave()
            }
            ToolbarButton {
                objectName: "cancelSavedSearch"
                visible: dialog.savingHere
                text: qsTranslate("PropertiesDialog", "Cancel")
                symbol: "close"
                onClicked: dialog.dismissSave()
            }
        }
        TextPasteStatus {
            policy: namePaste
        }
        Label {
            objectName: "saveSearchNotice"
            Layout.fillWidth: true
            visible: !!text
            text: dialog.saveNotice
            wrapMode: Text.Wrap
            color: Theme.onSurface
            Accessible.role: Accessible.AlertMessage
        }
        Label {
            Layout.fillWidth: true
            visible: !!dialog.report.cleared || dialog.fullText
            color: Theme.onSurfaceVariant
            wrapMode: Text.Wrap
            text: dialog.report.cleared ? qsTr("Index deleted.") : qsTr(
                                              "Text, PDF and office documents up to 8 MiB. The index stays on this device.")
        }
        Label {
            Layout.fillWidth: true
            visible: dialog.recentMode && (!!dialog.report.corrupt || !
                                           !dialog.report.failed || !!dialog.report.limited || !
                                           !dialog.report.omitted)
            text: qsTr("Some recent entries could not be displayed.")
            color: Theme.error
            font.family: Theme.fontFamily
            wrapMode: Text.Wrap
        }
        Label {
            visible: dialog.branchMode
            Layout.fillWidth: true
            color: Theme.onSurfaceVariant
            textFormat: Text.PlainText
            wrapMode: Text.Wrap
            text: qsTr(
                      "Current folder and subfolders · Depth starts at 1 · Dot names and search exclusions are skipped. View rules and .hidden do not restrict search.")
        }
        RowLayout {
            Layout.fillWidth: true
            visible: !dialog.branchMode && !dialog.recentMode && !dialog.loadingDefinition
            Label {
                objectName: "searchScopeSummary"
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                textFormat: Text.PlainText
                elide: Text.ElideMiddle
                text: Format.displayPath(dialog.queryRoot)
                font.family: Theme.fontFamily
                color: Theme.onSurfaceVariant
            }
            Label {
                objectName: "searchMatchCount"
                visible: !!input.text.trim() && !search.busy && !debounce.running &&
                         !dialog.report.invalidQuery && !dialog.report.failed && !dialog.report.rootUnavailable
                //: %1 is the number of matches across all pages.
                text: qsTr("Matches: %1").arg(Format.number(dialog.report.totalRows ?? results.count))
                color: Theme.onSurface
                font.family: Theme.fontFamily
                font.bold: true
            }
        }
        ListView {
            id: conditionsBar
            readonly property var parts: dialog.visible && !dialog.branchMode && !dialog.recentMode &&
                !dialog.fullText && !dialog.loadingDefinition && !input.inputMethodComposing &&
                input.text.length <= 4096 ? builder.parse(input.text) || [] : []
            objectName: "activeSearchConditions"
            visible: parts.length > 0
            Layout.fillWidth: true
            Layout.preferredHeight: Theme.touchTargetSize + Theme.spaceS
            orientation: ListView.Horizontal
            spacing: Theme.spaceS
            clip: true
            model: parts
            ScrollBar.horizontal: ScrollBar {}
            delegate: ToolbarButton {
                required property int index
                required property string modelData
                onClicked: {
                    const remaining = conditionsBar.parts.slice();
                    remaining.splice(index, 1);
                    input.text = remaining.join(" ");
                    input.forceActiveFocus();
                }
                objectName: "removeSearchCondition-" + index
                text: builder.describe(modelData)
                trailingSymbol: "close"
                tonal: true
                //: %1 is a single active search condition.
                Accessible.name: qsTr("Remove condition %1").arg(text)
                toolTipText: Accessible.name
            }
        }
        Label {
            objectName: "searchFallback"
            Layout.fillWidth: true
            visible: !dialog.recentMode && (dialog.report.indexed === false || !
                                            !dialog.report.cleanupFailed)
            text: dialog.report.cleanupFailed ? qsTr(
                                                    "Indexing is off. The old index could not be deleted.") :
                                                dialog.report.nameOnly === false && !dialog.report.content ? qsTr("Names and metadata only. File contents were not searched.") :
                                                dialog.report.indexUnavailable ? qsTr(
                                                                                     "Index unavailable. Showing results from a folder scan.") :
                                                                                 qsTr("Searching by name without the index. Results may be incomplete.")
            font.family: Theme.fontFamily
            color: Theme.onSurfaceVariant
            wrapMode: Text.Wrap
            Accessible.role: Accessible.AlertMessage
        }
        Label {
            objectName: "searchCoverage"
            Layout.fillWidth: true
            visible: !dialog.recentMode && !!text
            color: dialog.report.providerIncomplete ? Theme.error : Theme.onSurfaceVariant
            font.family: Theme.fontFamily
            wrapMode: Text.Wrap
            text: dialog.report.providerIncomplete ? qsTr(
                                                         "External search incomplete. Local results are available.") :
                                                     dialog.report.indexed ? (dialog.report.content
                                                                              ? qsTr("Indexed document text only. Skipped files are not searched.") :
                                                                                qsTr("Indexed names only. File contents are not searched.")) :
                                                                             ""
        }
        RowLayout {
            visible: !dialog.recentMode && dialog.report.pages > 1
            Layout.fillWidth: true
            ToolbarButton {
                id: previousPage
                onClicked: dialog.changePage(-1)
                objectName: "searchPrevPage"
                text: qsTr("Previous page")
                compact: true
                symbol: "chevron_left"
                enabled: dialog.report.page > 0
            }
            Label {
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                color: Theme.onSurfaceVariant
                text: parent.visible ? Format.number(dialog.report.page + 1) + " / " + Format.number(
                                           dialog.report.pages) : ""
            }
            ToolbarButton {
                id: nextPage
                onClicked: dialog.changePage(1)
                objectName: "searchNextPage"
                text: qsTr("Next page")
                compact: true
                symbol: "chevron_right"
                enabled: dialog.report.page + 1 < dialog.report.pages
            }
        }
        Label {
            objectName: "savedSearchProgress"
            visible: dialog.savingHere && saveDelay.elapsed
            text: qsTranslate("CopyReportDialog", "Saving…")
            color: Theme.onSurfaceVariant
            Accessible.role: Accessible.AlertMessage
            Timer {
                id: saveDelay
                property bool elapsed: false
                interval: 180
                running: dialog.savingHere
                onTriggered: elapsed = true
            }
        }
        // The first frame needs a status before the 200 ms activity timer.
        // Keep the delayed indicator and its timing independent (REQ-SEARCH-062).
        Label {
            objectName: "searchPendingStatus"
            visible: dialog.queryPending && !progress.visible
            text: progress.text
            color: Theme.onSurfaceVariant
            Accessible.role: Accessible.AlertMessage
        }
        Label {
            id: progress
            objectName: "searchActivity"
            visible: false
            text: dialog.recentMode ? qsTr("Loading…") : dialog.walk ? qsTr("Searching folders…") : qsTr(
                                                                           "Searching the index…")
            color: Theme.onSurfaceVariant
        }
        Label {
            id: incompleteStatus
            Layout.fillWidth: true
            visible: !!dialog.report.scanIncomplete || !!dialog.report.rootUnavailable || !
                     !dialog.report.invalidQuery
            objectName: "searchIncomplete"
            text: dialog.report.rootUnavailable ? qsTr("Search folder is missing or disabled.") :
                                                  dialog.report.invalidQuery ? qsTr(
                                                                                   "The query exceeds 4096 bytes.") :
                                                                               dialog.report.excluded
                                                                               ? qsTr("This folder is excluded from search.") :
                                                                                 dialog.report.denied
                                                                                 > 0 && !dialog.report.limited
                                                                                 && dialog.report.errors
                                                                                 === dialog.report.denied
                                                                                 ?
                                                                                     //: The numerus argument counts entries in this operation or view. Use the plural forms of the target language.
                                                                                     qsTr("Search incomplete. Access denied for %Ln items.",
                                                                                          "", Number(
                                                                                              dialog.report.denied)
                                                                                          || 0) :
                                                                                     //: %Ln counts examined entries. Numbered values give search statistics.
                                                                                     dialog.report.limited
                                                                                     ? qsTr("Search limit reached. Checked %Ln entries, found %1, errors: %2.",
                                                                                            "", Number(
                                                                                                dialog.report.visited)
                                                                                            || 0).arg(
                                                                                           Format.number(
                                                                                               dialog.report.totalRows
                                                                                               || results.count)).arg(
                                                                                           Format.number(
                                                                                               dialog.report.errors)) :
                                                                                       //: %Ln counts examined entries. Numbered values give search statistics.
                                                                                       qsTr("Search incomplete. Checked %Ln entries, errors: %1.",
                                                                                            "", Number(
                                                                                                dialog.report.visited)
                                                                                            || 0).arg(
                                                                                           Format.number(
                                                                                               dialog.report.errors))
            color: Theme.error
            wrapMode: Text.Wrap
        }
        Item {
            Layout.fillWidth: true
            Layout.fillHeight: true
            ListView {
                id: results
                transform: Translate {
                    y: dialog.querySurface && results.count
                       ? Theme.spaceXS * (1 - dialog.hitsMotion.value) : 0
                }
                Keys.onSpacePressed: dialog.pick(dialog.selectedHit, "preview")
                Keys.onReturnPressed: dialog.pick(model[currentIndex])
                Keys.onEnterPressed: dialog.pick(model[currentIndex])
                Keys.onUpPressed: event => {
                    if (!event.modifiers && currentIndex === 0 && !dialog.branchMode)
                        input.forceActiveFocus();
                    else
                        event.accepted = false;
                }
                objectName: "searchResults"
                anchors.fill: parent
                clip: true
                spacing: Theme.spaceXS
                activeFocusOnTab: true
                enabled: dialog.visible
                keyNavigationEnabled: true
                model: {
                    const rows = dialog.report.rows || [];
                    const pattern = dialog.recentPattern;
                    return pattern ? rows.filter(row => pattern.test(row.name)
                                                 || pattern.test(row.folder)) : rows;
                }
                onModelChanged: {
                    ++dialog.resultGeneration;
                    if (dialog.recentMode) {
                        currentIndex = model.length ? 0 : -1;
                        positionViewAtBeginning();
                    }
                }
                ScrollBar.vertical: ScrollBar {}
                delegate: ItemDelegate {
                    id: hit
                    required property var modelData
                    required property int index
                    readonly property var folderMatch: dialog.recentPattern
                                                        ? dialog.recentPattern.exec(modelData.folder) : null
                    readonly property string parentText: folderMatch
                                                         ? dialog.markedFolder(modelData.folder, folderMatch)
                                                         : modelData.folder
                    onActiveFocusChanged: if (activeFocus && dialog.recentMode)
                                              results.currentIndex = index
                    readonly property string origin: dialog.recentMode ? qsTr("Recent files") :
                                                                         modelData.provider || (
                                                                             dialog.report.indexed
                                                                             ? qsTr("Index") : qsTr(
                                                                                   "Folder scan"))
                    Keys.onReturnPressed: dialog.pick(hit.modelData)
                    Keys.onEnterPressed: dialog.pick(hit.modelData)
                    property string pressedResult: ""
                    Keys.onSpacePressed: dialog.pick(hit.modelData, "preview")
                    onPressed: pressedResult = modelData.uri
                    onCanceled: pressedResult = ""
                    onClicked: {
                        if (!pressedResult || pressedResult === modelData.uri)
                            dialog.pick(modelData);
                        pressedResult = "";
                    }
                    objectName: "searchResult-" + index
                    width: ListView.view.width
                    height: Math.max(Theme.touchTargetSize, implicitHeight)
                    padding: Theme.padM
                    activeFocusOnTab: true
                    focusPolicy: Qt.StrongFocus
                    //: %1 is the matched name, %2 the parent folder.
                    Accessible.name: dialog.branchMode ? branchPath.text : Format.pair(qsTr(
                                                                                           "%1 — %2"),
                                                                                       modelData.name,
                                                                                       modelData.folder)
                    //: %1 is the result label preceding the reveal action.
                    Accessible.description: dialog.issueText(modelData.uri) ||
                                            qsTr("%1 · Show in folder").arg(origin)
                    Accessible.onPressAction: dialog.pick(hit.modelData)
                    background: Rectangle {
                        radius: hit.down ? Theme.radiusSmall : Theme.radiusMedium
                        color: hit.ListView.isCurrentItem ? Theme.primaryContainer : hit.hovered
                                                            ? Theme.surfaceContainerHighest :
                                                              Theme.surfaceContainer
                        border.color: (results.activeFocus && hit.ListView.isCurrentItem)
                                      || hit.activeFocus ? Theme.focusRingColor : "transparent"
                        border.width: Theme.focusStrokeWidth
                        Behavior on color {
                            enabled: Motion.effectsEnabled
                            ColorAnimation {
                                duration: Motion.hoverDuration
                                easing.type: Easing.BezierSpline
                                easing.bezierCurve: Motion.hoverCurve
                            }
                        }
                    }
                    contentItem: RowLayout {
                        MaterialIcon {
                            symbol: hit.modelData.directory ? "folder" : "draft"
                            color: Theme.primary
                        }
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: Theme.spaceXS
                            TextEdit {
                                id: nameLabel
                                objectName: "searchMatch"
                                Layout.fillWidth: true
                                Layout.minimumWidth: 0
                                readOnly: true
                                enabled: false
                                clip: true
                                color: Theme.onSurface
                                text: hit.modelData.name
                                textFormat: TextEdit.PlainText
                                font.family: Theme.fontFamily
                                Repeater {
                                    model: nameLabel.contentWidth > 0 && nameLabel.length > 0 ? (
                                                                                                    hit.modelData.ranges
                                                                                                    || []) : []
                                    delegate: Rectangle {
                                        required property var modelData
                                        readonly property rect first: nameLabel.positionToRectangle(
                                                                          Math.min(nameLabel.length,
                                                                                   modelData[0]))
                                        readonly property rect last: nameLabel.positionToRectangle(
                                                                         Math.min(nameLabel.length,
                                                                                  modelData[1]))
                                        objectName: "searchHighlight"
                                        x: Math.min(first.x, last.x)
                                        y: first.y
                                        width: Math.abs(last.x - first.x)
                                        height: first.height
                                        radius: Theme.spaceXS
                                        color: Theme.primary
                                        opacity: 0.18
                                    }
                                }
                            }
                            Label {
                                readonly property var parts: hit.modelData.scoreParts
                                objectName: "scoreBreakdown"
                                Layout.fillWidth: true
                                visible: !!hit.modelData.scoreParts
                                text: !parts ? "" : hit.modelData.provider ?
                                                   //: %1 is the provider position.
                                                   qsTr("Provider rank %1").arg(
                                                       hit.modelData.providerRank) :
                                                   //: %1 is the name match, %2 the content score, %3 the recency boost and %4 the total score.
                                                   qsTr("Name %1 · Text %2 · Recency %3 · Total %4").arg(
                                                       parts.nameMatch).arg(
                                                       parts.bm25_content.toFixed(2)).arg(
                                                       parts.boost_recency).arg(parts.total.toFixed(
                                                                                    2))
                                color: Theme.onSurfaceVariant
                                font.family: Theme.fontFamily
                                font.pixelSize: Theme.fontSmall
                                wrapMode: Text.Wrap
                            }
                            Label {
                                Layout.fillWidth: true
                                visible: !!hit.modelData.snippet
                                text: hit.modelData.snippet || ""
                                textFormat: Text.PlainText
                                wrapMode: Text.Wrap
                                maximumLineCount: 2
                                elide: Text.ElideRight
                                color: Theme.onSurface
                                font.family: Theme.fontFamily
                            }
                            Label {
                                id: branchPath
                                objectName: "branchPath"
                                Layout.fillWidth: true
                                Layout.minimumWidth: 0
                                visible: dialog.branchMode
                                //: %1 is the depth relative to the chosen folder, %2 the full path.
                                text: hit.modelData.depth ? qsTr("Depth %1 · %2").arg(Format.number(
                                                                                          hit.modelData.depth)).arg(
                                                                hit.modelData.path) : ""
                                textFormat: Text.PlainText
                                wrapMode: Text.Wrap
                                color: Theme.onSurfaceVariant
                                font.family: Theme.fontFamily
                            }
                            Label {
                                objectName: "stackedParent"
                                visible: !dialog.branchMode && !dialog.pathColumn
                                Layout.fillWidth: true
                                text: hit.parentText
                                color: Theme.onSurfaceVariant
                                textFormat: hit.folderMatch ? Text.StyledText : Text.PlainText
                                wrapMode: hit.folderMatch ? Text.WrapAnywhere : Text.NoWrap
                                elide: hit.folderMatch ? Text.ElideNone : Text.ElideMiddle
                                font.family: Theme.fontFamily
                            }
                        }
                        Label {
                            id: resultFolderLabel
                            objectName: "parentColumn"
                            visible: !dialog.branchMode && dialog.pathColumn
                            Layout.preferredWidth: hit.width * 0.36
                            Layout.minimumWidth: 0
                            text: hit.parentText
                            textFormat: hit.folderMatch ? Text.StyledText : Text.PlainText
                            wrapMode: hit.folderMatch ? Text.WrapAnywhere : Text.NoWrap
                            elide: hit.folderMatch ? Text.ElideNone : Text.ElideMiddle
                            font.family: Theme.fontFamily
                            color: Theme.onSurfaceVariant
                            MetadataTip {
                                limitLines: false
                                visible: resultFolderLabel.visible && (resultFolderLabel.truncated && (parentHover.hovered || hit.activeFocus
                                             || (results.activeFocus && hit.ListView.isCurrentItem)))
                                text: hit.modelData.folder
                            }
                            HoverHandler {
                                id: parentHover
                            }
                        }
                        Label {
                            visible: !dialog.recentMode && dialog.width > 520 && !hit.modelData.directory
                            text: Format.dataSizeText(hit.modelData.size)
                            color: Theme.onSurfaceVariant
                        }
                        RowLayout {
                            id: recentState
                            readonly property string issue: dialog.issueText(hit.modelData.uri)
                            visible: dialog.recentMode
                            spacing: Theme.spaceXS
                            // Reserve the same trailing column before and after a failed click.
                            Layout.preferredWidth: Math.min(hit.width * 0.42, Theme.scaled(230))
                            Layout.minimumWidth: 0
                            Layout.preferredHeight: retryRecent.implicitHeight
                            Label {
                                objectName: "recentState-" + hit.index
                                Layout.fillWidth: true
                                Layout.minimumWidth: 0
                                text: recentState.issue ? qsTr("Unavailable") :
                                      hit.modelData.modified == null ? "" : Qt.formatDate(
                                          new Date(hit.modelData.modified), Qt.DefaultLocaleShortDate)
                                horizontalAlignment: Text.AlignRight
                                elide: Text.ElideRight
                                color: recentState.issue ? Theme.error : Theme.onSurfaceVariant
                                font.family: Theme.fontFamily
                                font.pixelSize: Theme.fontSmall
                                ToolTip.visible: stateHover.hovered && !!recentState.issue
                                ToolTip.text: recentState.issue
                                HoverHandler { id: stateHover }
                            }
                            ToolbarButton {
                                id: retryRecent
                                objectName: "recentRetry-" + hit.index
                                visible: !!recentState.issue
                                enabled: dialog.actionsReady
                                symbol: "refresh"
                                text: qsTr("Retry")
                                compact: recentState.width < Theme.scaled(215)
                                toolTipText: text + " · " + recentState.issue
                                Accessible.name: text + " · " + hit.modelData.name
                                Accessible.description: recentState.issue
                                onClicked: dialog.pick(hit.modelData)
                            }
                        }
                        Label {
                            objectName: "searchOrigin"
                            text: hit.origin
                            visible: !dialog.recentMode
                            font.family: Theme.fontFamily
                            font.pixelSize: Theme.fontSmall
                            leftPadding: Theme.padM
                            rightPadding: Theme.padM
                            topPadding: Theme.spaceXS
                            bottomPadding: Theme.spaceXS
                            color: Theme.onSurfaceVariant
                            background: Rectangle {
                                radius: height / 2
                                color: Theme.surfaceContainerHigh
                            }
                        }
                        MaterialIcon {
                            symbol: "chevron_right"
                            color: Theme.onSurfaceVariant
                        }
                    }
                    DragHandler {
                        property string pressedUri: ""
                        onGrabChanged: (transition, point) => {
                            if (transition === PointerDevice.GrabPassive)
                                pressedUri = hit.modelData.uri;
                        }
                        onActiveChanged: {
                            if (!active || search.busy || !dialog.owner || !pressedUri.length
                                    || pressedUri !== hit.modelData.uri)
                                return;
                            // Closing cancels the query and can recycle this delegate.
                            const source = dialog.owner;
                            const uri = pressedUri;
                            dialog.close();
                            source.offerFileDrag(uri, [uri]);
                        }
                        target: null
                        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
                        acceptedButtons: Qt.LeftButton
                    }
                }
            }
            LoadingSkeleton {
                id: recentLoading
                objectName: "recentLoading"
                anchors.fill: parent
                loading: dialog.recentMode && search.busy && !search.snapshot.length
                label: progress.text
                Accessible.role: Accessible.ProgressBar
            }
            EmptyState {
                onPrimaryRequested: {
                    if (dialog.branchMode) {
                        dialog.openBranch();
                        return;
                    }
                    if (dialog.recentMode) {
                        input.clear();
                        search.recent();
                        return;
                    }
                    if (dialog.fullText) {
                        dialog.byContent = false;
                        input.text = input.text.trim().replace(/^content:/, "");
                        dialog.walk = false;
                    } else
                        dialog.walk = true;
                    dialog.submit();
                }
                objectName: "searchEmptyState"
                anchors.fill: parent
                visible: !!dialog.report.rows && !dialog.report.rootUnavailable &&
                         !dialog.report.invalidQuery && !dialog.report.scanIncomplete &&
                         !results.count && !search.busy && !dialog.report.coverage?.length
                reason: dialog.recentMode ? (input.text.trim() ? qsTr("No matching files.") : qsTr("No recent files.")) :
                                            dialog.report.needsIndex ? qsTr(
                                                                           "Enable indexing in settings to search file contents.") :
                                                                       dialog.report.failed ? qsTr(
                                                                                                  "Search is unavailable.") :
                                                                                              (dialog.walk
                                                                                               || dialog.report.indexed
                                                                                               === false)
                                                                                              ? qsTr("No matching files.") :
                                                                                                qsTr("No matches in the index.")
                primaryText: dialog.branchMode || dialog.recentMode ? qsTr("Try again") :
                                                                      dialog.fullText ? qsTr(
                                                                                            "Search by name") :
                                                                                        dialog.walk
                                                                                        ? qsTr("Try again") :
                                                                                          qsTr("Search without the index")
                primarySymbol: "search"
            }
        }
        Flow {
            visible: !!dialog.selectedHit
            Layout.fillWidth: true
            spacing: Theme.spaceS
            ResultAction {
                objectName: "openSearchResult"
                operation: "open"
                text: qsTr("Open")
                symbol: "open_in_new"
            }
            ResultAction {
                objectName: "revealSearchResult"
                operation: "reveal"
                text: qsTr("Show in folder")
                symbol: "folder"
            }
            ResultAction {
                objectName: "copySearchResult"
                operation: "copy"
                text: dialog.selectedHit && dialog.selectedHit.uri.startsWith("file:///")
                      ? qsTr("Copy path") : qsTr("Copy address")
                symbol: "link"
            }
        }
    }
    component ResultAction: ToolbarButton {
        required property string operation
        property string armedUri: ""
        property int armedGeneration: -1
        onPressed: {
            armedUri = dialog.selectedHit?.uri || "";
            armedGeneration = dialog.resultGeneration;
        }
        onCanceled: armedGeneration = -1
        onClicked: {
            const hit = dialog.selectedHit;
            const valid = armedGeneration < 0 || (armedGeneration === dialog.resultGeneration
                                                   && armedUri === hit?.uri);
            armedGeneration = -1;
            if (valid)
                dialog.pick(hit, operation);
        }
        enabled: dialog.actionsReady
        height: Math.max(implicitHeight, Theme.touchTargetSize)
        compact: dialog.width < 580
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
    FilenamePastePolicy {
        id: namePaste
        target: saveName
        plainText: true
    }
    FilenamePastePolicy {
        id: searchPaste
        target: input
        plainText: true
    }
    SearchModel {
        id: search
        objectName: "indexedSearch"
    }
    Connections {
        function onSaveFinished(success) {
            if (success)
                dialog.placesChanged();
            if (!dialog.savingHere)
                return;
            dialog.savingHere = false;
            dialog.saveNotice = success ? qsTr("Search saved to Places.") : qsTr(
                                              "Could not save this search. Check the name and folder.");
            if (success) {
                saveName.shown = false;
                saveName.clear();
                input.forceActiveFocus();
            }
        }
        function onPortableReady(title, root, query) {
            if (!dialog.visible || !dialog.loadingDefinition)
                return;
            if (!root.length) {
                const view = dialog.owner;
                dialog.close();
                if (view)
                    view.transferProblem(qsTr("Search is unavailable."));
                return;
            }
            dialog.folderUri = root;
            dialog.portableTitle = title;
            input.text = query;
            dialog.loadingDefinition = false;
            dialog.submit();
        }
        function onRecentResolved(result) {
            if (!dialog.visible || !dialog.recentMode)
                return;
            const hit = result ? JSON.parse(result) : {issue: "unavailable"};
            const uri = dialog.resolvingUri;
            const issues = Object.assign({}, dialog.recentIssues);
            if (hit.issue) {
                issues[uri] = hit.issue;
                dialog.recentIssues = issues;
                dialog.unavailable = true;
                if (!dialog.unavailableUris.includes(uri))
                    dialog.unavailableUris = dialog.unavailableUris.concat([uri]);
                return;
            }
            if (hit.uri !== uri || !results.model.some(row => row.uri === uri))
                return;
            delete issues[uri];
            dialog.recentIssues = issues;
            dialog.unavailableUris = dialog.unavailableUris.filter(item => item !== uri);
            dialog.perform(hit, dialog.resolvingAction);
        }
        target: search
    }
    Timer {
        id: debounce
        onTriggered: dialog.submit()
        objectName: "searchDebounce"
        interval: 300
    }
    Connections {
        function onSnapshotChanged() {
            if (dialog.returning)
                Qt.callLater(dialog.restoreResults);
            results.currentIndex = results.count ? 0 : -1;
            results.positionViewAtBeginning();
        }
        target: search
    }
    Timer {
        id: spinnerDelay
        onTriggered: if (search.busy && !recentLoading.loading)
                         progress.visible = true
        objectName: "searchDelay"
        interval: 200
        running: search.busy
    }
    Connections {
        function onBusyChanged() {
            if (dialog.returning && !search.busy)
                Qt.callLater(dialog.restoreResults);
            if (!search.busy)
                progress.visible = false;
        }
        target: search
    }
    SmartFolders {
        id: definitions
        onPublished: dialog.placesChanged()
        backend: search
    }
}
