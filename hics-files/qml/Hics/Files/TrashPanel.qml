pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

// Trash panel: lists the freedesktop trash, restores single entries and empties it.
//
// Safety rules from the spec:
//  * restoring to an occupied original path offers an alternative name instead of
//    renaming silently (REQ-OPS-065);
//  * "empty the trash" is a separate, visually distinct destructive action that always
//    asks for confirmation (REQ-OPS-064) and never shares a row with safe actions.
Dialog {
    id: panel
    readonly property bool confirming: confirmEmpty.visible || purgeDialog.visible
                                       || conflictDialog.visible || reportDialog.visible
    readonly property string accessibleName: qsTr("Trash")
    readonly property string displayedError: trashModel.error === "trash_worker_failed" ? qsTr(
                                                                                              "Trash operation failed. Refresh to check the result.") :
                                                                                          trashModel.error
    readonly property string clearTrashReason: trashModel.busy || trashModel.restoreActive
                                               || trashModel.purgeActive || batchRunning || confirming ? qsTranslate(
                                                                                             "HicsFileManager",
                                                                                             "Wait for the current operation to finish") :
                                                                                         trashModel.count
                                                                                         > 0 ? "" :
                                                                                               qsTr("The trash is empty.")
    property Item returnFocusItem
    property var dispatcher: null

    readonly property var entries: {
        try {
            return JSON.parse(trashModel.entries);
        } catch (error) {
            return [];
        }
    }
    // Compare components once per listing, independently of filter and order.
    readonly property var pathHints: {
        const groups = new Map();
        const hints = new Map();
        for (const entry of entries) {
            const parts = entry.original.split("/");
            const leaf = parts[parts.length - 1];
            if (!groups.has(leaf))
                groups.set(leaf, []);
            groups.get(leaf).push({key: entry.key, parts});
        }
        for (const group of groups.values()) {
            if (group.length < 2)
                continue;
            const first = group[0].parts;
            let prefix = first.length;
            let suffix = first.length;
            for (const item of group) {
                const parts = item.parts;
                let i = 0;
                while (i < prefix && first[i] === parts[i])
                    ++i;
                prefix = i;
                i = 0;
                while (i < suffix && first[first.length - i - 1] === parts[parts.length - i - 1])
                    ++i;
                suffix = i;
            }
            if (prefix === first.length && suffix === first.length)
                continue;
            for (const item of group) {
                const end = item.parts.length - suffix;
                const start = Math.min(prefix, end);
                hints.set(item.key, item.parts.slice(start, end).join("/") || item.parts[end - 1] || "/");
            }
        }
        return hints;
    }
    property bool newestFirst: true
    // DeletionDate is a local wall clock. Do not shift it through a time zone
    // or substitute mtime when the trash record is missing or malformed.
    function deletionKey(value) {
        if (!value || !/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}$/.test(value))
            return "";
        const date = new Date(value + "Z");
        return !isNaN(date.getTime()) && date.toISOString().slice(0, 19) === value ? value : "";
    }
    function volume(scope) {
        if (!scope)
            return qsTr("Home trash · original volume unknown");
        const mount = scope.replace(/\/\.Trash(?:-|\/)\d+$/, "") || "/";
        //: %1 is the original volume mount point.
        return qsTr("Volume: %1").arg(Format.displayPath(mount));
    }
    readonly property var orderedEntries: {
        const direction = newestFirst ? -1 : 1;
        const rows = entries.map(entry => ({ entry, stamp: deletionKey(entry.date) }));
        rows.sort((a, b) => {
            if (a.stamp === b.stamp)
                return 0;
            if (!a.stamp || !b.stamp)
                return a.stamp ? -1 : 1;
            return a.stamp < b.stamp ? -direction : direction;
        });
        return rows.map(row => row.entry);
    }
    readonly property string filterTerm: trashFilter.text.trim().toLocaleLowerCase()
    readonly property var shownEntries: !filterTerm ? orderedEntries :
                                        orderedEntries.filter(entry =>
                                            entry.name.toLocaleLowerCase().includes(filterTerm)
                                            || entry.original.toLocaleLowerCase().includes(filterTerm))
    // Keep the original opaque keys, including entries no longer in the listing.
    // A replacement with the same displayed name is never implicitly selected.
    property var chosen: []
    readonly property var chosenKeys: new Set(chosen.map(entry => entry.key))
    property var queue: []
    property int cursor: 0
    property bool batchRunning: false
    property bool stopping: false
    property bool inFlight: false
    property bool committed: false
    property bool alternative: false
    property var receipts: []
    function toggleEntry(entry) {
        chosen = chosenKeys.has(entry.key) ? chosen.filter(item => item.key !== entry.key)
                                           : chosen.concat([entry]);
    }
    function startBatch() {
        if (!chosen.length || batchRunning || trashModel.busy || confirming)
            return;
        queue = chosen.slice();
        cursor = 0;
        receipts = [];
        stopping = false;
        batchRunning = true;
        advanceBatch();
    }
    function record(status) {
        const entry = queue[cursor++];
        receipts.push({ original: entry.original, status });
    }
    function advanceBatch() {
        if (!batchRunning || inFlight)
            return;
        if (!opened)
            stopping = true;
        while (cursor < queue.length) {
            const next = queue[cursor];
            if (stopping) {
                record(qsTr("Not attempted"));
                continue;
            }
            const current = entries.find(entry => entry.key === next.key);
            if (!current) {
                record(qsTr("Unavailable or changed"));
                continue;
            }
            pendingKey = current.key;
            pendingOriginal = current.original;
            if (current.conflict)
                conflictDialog.open();
            else
                runBatchEntry(false);
            return;
        }
        queue = [];
        batchRunning = false;
        batchReport.model = receipts.slice();
        if (opened)
            reportDialog.open();
    }
    function runBatchEntry(useAlternative) {
        committed = false;
        alternative = useAlternative;
        inFlight = true;
        if (useAlternative)
            trashModel.restoreWithAlternative(pendingKey);
        else
            trashModel.restore(pendingKey, "");
        if (!trashModel.busy)
            Qt.callLater(panel.finishBatchEntry);
    }
    function finishBatchEntry() {
        if (!inFlight || trashModel.busy)
            return;
        inFlight = false;
        if (committed) {
            chosen = chosen.filter(item => item.key !== pendingKey);
            record(alternative ? qsTr("Restored under a new name") : qsTr("Restored"));
        } else if (trashModel.restoreCancelled) {
            stopping = true;
            record(qsTr("Cancelled"));
        } else {
            record(displayedError || qsTr("Unavailable or changed"));
        }
        advanceBatch();
    }
    function stopBatch() {
        stopping = true;
        if (trashModel.restoreActive)
            trashModel.cancelRestore();
    }
    readonly property var problems: {
        try {
            return JSON.parse(trashModel.problems);
        } catch (error) {
            return [];
        }
    }
    // Opaque record key. Display names may collide across mounts and raw byte sequences.
    property string pendingKey: ""
    property string pendingOriginal: ""
    property int removedIndex: -1
    /// Signal payload: the entry name to restore.
    signal openOriginal(string original)

    function findVisualItem(item, name) {
        if (!item)
            return null;
        if (item.objectName === name)
            return item;
        const children = item.children !== undefined ? item.children : item.childItems;
        if (!children)
            return null;
        for (let i = 0; i < children.length; ++i) {
            const found = findVisualItem(children[i], name);
            if (found)
                return found;
        }
        return null;
    }
    function focusRow(index) {
        if (index < 0 || index >= shownEntries.length)
            return false;
        const rowItem = entryList.itemAtIndex(index);
        const restore = rowItem ? findVisualItem(rowItem, "trashRestore-" + index) : null;
        const purge = rowItem ? findVisualItem(rowItem, "trashPurge-" + index) : null;
        for (const target of [restore, purge]) {
            if (target && target.visible && target.enabled) {
                target.forceActiveFocus();
                return true;
            }
        }
        return false;
    }
    function focusPurgeAction() {
        if (!opened || confirming)
            return;
        if (trashModel.purgeActive) {
            if (trashModel.purgeCancelled)
                purgeProgress.forceActiveFocus();
            else
                purgeStop.forceActiveFocus();
        } else {
            closeButton.forceActiveFocus();
        }
    }
    function clearTrash() {
        if (!opened) {
            open();
            return true;
        }
        if (clearTrashReason.length)
            return false;
        confirmEmpty.open();
        return true;
    }
    function focusNeighbourAfterRemoval(index) {
        if (!opened)
            return;
        if (trashModel.purgeActive) {
            focusPurgeAction();
            return;
        }
        const count = shownEntries.length;
        const neighbour = count > 0 ? Math.min(Math.max(0, index), count - 1) : -1;
        if (!focusRow(neighbour))
            closeButton.forceActiveFocus();
    }
    function ensureFocusAfterModelChange() {
        if (!opened)
            return;
        const host = panel.contentItem.Window.window;
        const active = host ? host.activeFocusItem : null;
        if (!active || active === panel.contentItem || active === panel.contentItem.parent) {
            const index = removedIndex >= 0 ? removedIndex : 0;
            removedIndex = -1;
            focusNeighbourAfterRemoval(index);
        }
    }
    signal listingReady(int count, string error)
    property bool awaitingListing: false
    property bool showRestoreProgress: false
    Timer {
        // Leave time for layout and the first frame within the 200 ms deadline.
        interval: 120
        running: panel.opened && trashModel.restoreActive
        onTriggered: {
            panel.showRestoreProgress = true;
            if (!trashModel.restoreStopping)
                restoreStop.forceActiveFocus();
        }
    }
    Shortcut {
        sequence: "Ctrl+F"
        enabled: panel.activeFocus && trashFilter.visible && trashFilter.enabled &&
                 !panel.confirming && !panel.batchRunning && !trashModel.restoreActive &&
                 !trashFilter.inputMethodComposing && !filterPaste.confirmationBlocked
        onActivated: {
            trashFilter.forceActiveFocus();
            trashFilter.selectAll();
        }
    }
    Shortcut {
        sequence: "Escape"
        enabled: panel.opened && trashModel.restoreActive && !panel.confirming
        onActivated: trashModel.cancelRestore()
    }
    Connections {
        target: trashModel
        function onRestored(folder) {
            if (panel.inFlight)
                panel.committed = true;
            else
                panel.chosen = panel.chosen.filter(item => item.key !== panel.pendingKey);
        }
        function onRestoreActiveChanged() {
            panel.showRestoreProgress = false;
        }
        function onBusyChanged() {
            // The restore receipt follows busy=false in the same Qt delivery.
            if (panel.inFlight && !trashModel.busy)
                Qt.callLater(panel.finishBatchEntry);
            if (!trashModel.busy && panel.opened && !panel.confirming && panel.removedIndex >= 0)
                Qt.callLater(panel.ensureFocusAfterModelChange);
            if (!panel.awaitingListing || trashModel.busy || !panel.opened)
                return;
            panel.awaitingListing = false;
            panel.listingReady(trashModel.count, panel.displayedError);
        }
    }
    onAboutToHide: {
        awaitingListing = false;
        if (batchRunning)
            stopBatch();
        filterPaste.invalidateScope();
        trashModel.cancelListing();
    }
    onOpened: {
        trashFilter.clear();
        awaitingListing = true;
        trashModel.refresh();
        closeButton.forceActiveFocus();
    }
    onClosed: if (returnFocusItem)
                  returnFocusItem.forceActiveFocus()
    objectName: "trashPanel"

    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(640, parent ? parent.width - 32 : 640)
    height: Math.min(560, parent ? parent.height - 32 : 560)
    padding: 0
    modal: true
    closePolicy: trashModel.restoreActive || batchRunning ? Popup.NoAutoClose : Popup.CloseOnEscape
    onRejected: {
        if (trashModel.purgeActive && !trashModel.purgeCancelled)
            trashModel.cancelPurge();
    }
    font.family: Theme.fontFamily
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.blobLargeRadius
        border.width: 1
        border.color: Theme.outline
    }

    header: Item {
        implicitHeight: headerRow.implicitHeight + Theme.space2XL
        RowLayout {
            id: headerRow
            anchors.fill: parent
            anchors.leftMargin: Theme.space2XL
            anchors.rightMargin: Theme.spaceXL
            anchors.topMargin: Theme.space2XL
            spacing: Theme.spaceM
            MaterialIcon {
                symbol: "delete"
                color: Theme.primary
                font.pixelSize: Theme.iconStandard
            }
            Label {
                text: qsTr("Trash")
                font.pixelSize: Theme.fontLarge
                color: Theme.mOnSurface
                Layout.fillWidth: true
            }
            Label {
                objectName: "trashPanelCount"
                //: %n is the number of objects in the trash; use the plural form the language needs.
                // The size comes from the `directorysizes` cache (Trash spec §7), so it is
                // cheap to show and does not walk every trashed tree on each refresh.
                // `totalSize` is bound asynchronously; an undefined read must not throw.
                text: (trashModel.totalSize || "").length > 0 && trashModel.totalSize !== "0" ? qsTr(
                                                                                                    "Items: %n · %1",
                                                                                                    "", trashModel.count).arg(
                                                                                                    Format.dataSizeText(
                                                                                                        trashModel.totalSize)) :
                                                                                                //: The numerus argument counts entries in this operation or view. Use the plural forms of the target language.
                                                                                                qsTr("Items: %n",
                                                                                                     "", trashModel.count)
                color: Theme.mOnSurfaceVariant
            }
        }
    }

    contentItem: ColumnLayout {
        spacing: Theme.spaceM
        anchors.leftMargin: Theme.space2XL
        anchors.rightMargin: Theme.space2XL

        CopyableMessage {
            FullTextHint {}
            Layout.fillWidth: true
            objectName: "trashPanelError"
            Layout.leftMargin: Theme.space2XL
            Layout.rightMargin: Theme.space2XL
            Layout.topMargin: Theme.spaceM
            textFormat: Text.PlainText
            visible: trashModel.error.length > 0
            text: panel.displayedError
            color: Theme.error
            wrapMode: Text.WrapAnywhere
            maximumLineCount: 3
            elide: Text.ElideRight
        }
        Label {
            Layout.fillWidth: true
            Layout.leftMargin: Theme.space2XL
            Layout.rightMargin: Theme.space2XL
            visible: panel.problems.length > 0
            //: %n is the number of unreadable records; the list below is shown without restore.
            text: qsTr("%n records could not be read: they are listed below without restore.", "",
                       panel.problems.length)
            color: Theme.mOnSurfaceVariant
            wrapMode: Text.Wrap
        }

        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: Theme.space2XL
            Layout.rightMargin: Theme.space2XL
            visible: trashModel.purgeActive || (!trashModel.busy && trashModel.purgeCancelled
                                                && trashModel.purgeTotal > trashModel.purgeDone)
            Label {
                id: purgeProgress
                objectName: "trashPurgeProgress"
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
                color: Theme.mOnSurface
                //: %1 is the number of confirmed deletions and %2 the number originally requested.
                readonly property string summary: (trashModel.purgeCancelled ?
                                                       //: %1 is the number of confirmed deletions and %2 the number originally requested.
                                                       (trashModel.purgeActive ? qsTr(
                                                                                     "Stopping… Deleted %1 of %2") :
                                                                                 //: %1 is the number of confirmed deletions and %2 the number originally requested.
                                                                                 qsTr("Stopped. Deleted %1 of %2")) :
                                                       //: %1 is the number of confirmed deletions and %2 the number originally requested.
                                                       qsTr("Deleted %1 of %2")).arg(
                                                      trashModel.purgeDone).arg(
                                                      trashModel.purgeTotal)
                readonly property string notice: qsTr(
                                                     "Cancellation stops before the next item. The current item may still be deleted.")
                text: trashModel.purgeActive ? [summary, notice].join("\n") : summary
                Accessible.role: Accessible.StaticText
                Accessible.name: text
            }
            ToolbarButton {
                id: purgeStop
                objectName: "trashPurgeStop"
                visible: trashModel.purgeActive
                enabled: !trashModel.purgeCancelled
                text: qsTr("Cancel")
                onClicked: trashModel.cancelPurge()
            }
        }

        Rectangle {
            Layout.fillWidth: true
            Layout.leftMargin: Theme.space2XL
            Layout.rightMargin: Theme.space2XL
            implicitHeight: restoreRow.implicitHeight + 2 * Theme.spaceS
            radius: Theme.blobLargeRadius
            color: Theme.primaryContainer
            visible: (trashModel.restoreActive && (panel.showRestoreProgress
                                                   || trashModel.restoreStopping)) || (
                         !trashModel.busy && trashModel.restoreCancelled)
            RowLayout {
                id: restoreRow
                anchors.fill: parent
                anchors.leftMargin: Theme.spaceL
                anchors.rightMargin: Theme.spaceS
                spacing: Theme.spaceM
                BusyIndicator {
                    visible: trashModel.restoreActive && !Motion.reduced
                    running: visible
                    Layout.preferredWidth: Theme.iconStandard
                    Layout.preferredHeight: Theme.iconStandard
                    Accessible.ignored: true
                }
                Label {
                    objectName: "trashRestoreProgress"
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    textFormat: Text.PlainText
                    wrapMode: Text.Wrap
                    color: Theme.onPrimaryContainer
                    text: !trashModel.restoreActive ? qsTr("Restore cancelled.") :
                                                      trashModel.restoreStopping ? qsTr(
                                                                                       "Stopping… The item may still be restored.") :
                                                                                   qsTr("Restoring from Trash…")
                    Accessible.role: Accessible.StaticText
                    Accessible.name: text
                }
                ToolbarButton {
                    id: restoreStop
                    objectName: "trashRestoreStop"
                    visible: trashModel.restoreActive
                    enabled: !trashModel.restoreStopping
                    text: qsTr("Cancel")
                    onClicked: panel.batchRunning ? panel.stopBatch() : trashModel.cancelRestore()
                }
            }
        }

        Label {
            objectName: "trashListingStatus"
            Layout.fillWidth: true
            visible: trashModel.busy && !trashModel.purgeActive && !trashModel.restoreActive
            text: qsTranslate("SearchDialog", "Loading…")
            color: Theme.mOnSurfaceVariant
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            Accessible.role: Accessible.StaticText
        }

        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: Theme.spaceL
            Layout.rightMargin: Theme.spaceL
            Layout.topMargin: Theme.spaceS
            spacing: Theme.spaceS
            TextField {
                id: trashFilter
                objectName: "trashFilter"
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                Layout.preferredHeight: Theme.touchTargetSize
                leftPadding: Theme.spaceM
                rightPadding: Theme.spaceM
                color: Theme.onSurface
                selectionColor: Theme.primaryContainer
                selectedTextColor: Theme.onPrimaryContainer
                placeholderTextColor: Theme.onSurfaceVariant
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontNormal
                placeholderText: qsTr("Filter by name or original folder")
                Accessible.name: placeholderText
                ContextMenu.menu: TextPasteMenu {
                    editor: trashFilter
                    policy: filterPaste
                }
                background: Rectangle {
                    color: Theme.surfaceContainerLow
                    radius: Theme.radiusMedium
                    border.color: trashFilter.activeFocus ? Theme.focusRingColor : Theme.outline
                    border.width: trashFilter.activeFocus ? Theme.focusStrokeWidth : 1
                }
                FilenamePastePolicy {
                    id: filterPaste
                    target: trashFilter
                    plainText: true
                }
            }
            ToolbarButton {
                onClicked: {
                    filterPaste.invalidateScope();
                    trashFilter.clear();
                    trashFilter.forceActiveFocus();
                }
                visible: trashFilter.text.length > 0
                objectName: "trashFilterReset"
                compact: true
                text: qsTr("Clear filter")
                symbol: "close"
            }
            ToolbarButton {
                onClicked: panel.newestFirst = !panel.newestFirst
                objectName: "trashDateOrder"
                compact: panel.width < 520
                text: panel.newestFirst ? qsTr("Newest first") : qsTr("Oldest first")
                symbol: panel.newestFirst ? "arrow_downward" : "arrow_upward"
            }
        }
        TextPasteStatus {
            policy: filterPaste
        }
        RowLayout {
            visible: panel.chosen.length > 0 || panel.batchRunning
            Layout.fillWidth: true
            Layout.leftMargin: Theme.spaceL
            Layout.rightMargin: Theme.spaceL
            ToolbarButton {
                onClicked: panel.batchRunning ? panel.stopBatch() : panel.startBatch()
                objectName: "restoreChosen"
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                enabled: panel.batchRunning ? !panel.stopping : !trashModel.busy
                wrapText: true
                //: %1 is the total number of selected records across filters.
                readonly property string restoreLabel: qsTr("Restore selected (%1)").arg(
                                               Format.number(panel.chosen.length))
                text: panel.batchRunning ? qsTr("Stop restoring") : restoreLabel
                symbol: panel.batchRunning ? "stop" : "undo"
            }
            ToolbarButton {
                onClicked: panel.chosen = []
                objectName: "clearTrashSelection"
                visible: !panel.batchRunning
                enabled: !trashModel.busy && !panel.batchRunning
                compact: true
                symbol: "close"
                text: qsTr("Clear selection")
            }
        }
        ScrollView {
            id: listScroll
            objectName: "trashPanelScroll"
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            ScrollBar.vertical.policy: ScrollBar.AsNeeded

            ListView {
                id: entryList
                objectName: "trashPanelList"
                model: panel.shownEntries
                spacing: Theme.spaceXS
                boundsBehavior: Flickable.StopAtBounds

                delegate: Rectangle {
                    id: row
                    required property int index
                    required property var modelData
                    width: entryList.width
                    height: Math.max(Theme.touchTargetSize, details.implicitHeight + Theme.spaceM * 2)
                    radius: Theme.radiusMedium
                    color: rowHover.hovered ? Theme.surfaceContainer : "transparent"

                    HoverHandler {
                        id: rowHover
                    }

                    RowLayout {
                        id: details
                        anchors.fill: parent
                        anchors.leftMargin: Theme.spaceL
                        anchors.rightMargin: Theme.spaceS
                        spacing: Theme.spaceM
                        ToolbarButton {
                            onClicked: panel.toggleEntry(row.modelData)
                            objectName: "trashChoose-" + row.index
                            enabled: !panel.batchRunning && !trashModel.busy
                            checked: panel.chosenKeys.has(row.modelData.key)
                            Accessible.role: Accessible.CheckBox
                            Accessible.checked: checked
                            compact: true
                            symbol: checked ? "check_box" : "check_box_outline_blank"
                            //: %1 is the original path of the item in the trash.
                            text: qsTr("Select %1").arg(Format.displayPath(row.modelData.original))
                        }
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: Theme.rowGap
                            Label {
                                text: row.modelData.name
                                // The name comes from the filesystem and may contain markup
                                // characters; it is data, not formatted text (VIS-032).
                                textFormat: Text.PlainText
                                color: Theme.mOnSurface
                                elide: Text.ElideMiddle
                                FullTextHint {}
                                Layout.fillWidth: true
                                font.family: Theme.fontFamily
                            }
                            Label {
                                objectName: "trashHint-" + row.index
                                visible: text.length > 0
                                text: Format.displayPath(panel.pathHints.get(row.modelData.key) || "")
                                color: Theme.primary
                                font.bold: true
                                font.pixelSize: Theme.fontSmall
                                wrapMode: Text.Wrap
                                Layout.fillWidth: true
                                textFormat: Text.PlainText
                            }
                            Label {
                                objectName: "trashPath-" + row.index
                                text: Format.displayPath(row.modelData.original)
                                color: Theme.mOnSurfaceVariant
                                wrapMode: Text.Wrap
                                Layout.fillWidth: true
                                font.pixelSize: Theme.fontSmall
                                textFormat: Text.PlainText
                            }
                            Label {
                                readonly property string stamp: panel.deletionKey(row.modelData.date)
                                objectName: "trashDate-" + row.index
                                //: %1 is the local deletion date and time from the trash record.
                                text: stamp ? qsTr("Deleted %1").arg(stamp.replace("T", " ")) :
                                              qsTr("Deletion date unknown")
                                color: Theme.mOnSurfaceVariant
                                font.pixelSize: Theme.fontSmall
                                textFormat: Text.PlainText
                                Layout.fillWidth: true
                                wrapMode: Text.Wrap
                            }
                            Label {
                                objectName: "trashVolume-" + row.index
                                text: panel.volume(row.modelData.scope)
                                color: Theme.mOnSurfaceVariant
                                elide: Text.ElideMiddle
                                FullTextHint {}
                                Layout.fillWidth: true
                                font.pixelSize: Theme.fontSmall
                                textFormat: Text.PlainText
                            }
                            Label {
                                visible: row.modelData.conflict === true
                                text: qsTr(
                                          "The original path is taken — restoring will offer a new name")
                                color: Theme.tertiary
                                wrapMode: Text.Wrap
                                Layout.fillWidth: true
                                font.pixelSize: Theme.fontSmall
                            }
                        }
                        ToolbarButton {
                            onClicked: Format.copyPlainPath(row.modelData.original)
                            objectName: "trashCopyPath-" + row.index
                            symbol: "content_copy"
                            text: qsTranslate("StorageDialog", "Copy path")
                            Accessible.description: Format.displayPath(row.modelData.original)
                            compact: true
                        }
                        ToolbarButton {
                            onClicked: {
                                // Preserve the exact trash record across confirmation.
                                panel.pendingKey = row.modelData.key;
                                panel.pendingOriginal = row.modelData.original;
                                panel.removedIndex = row.index;
                                if (row.modelData.conflict === true) {
                                    conflictDialog.open();
                                } else {
                                    trashModel.restore(panel.pendingKey, "");
                                    // REQ-A11Y-017: if this row disappears, move focus to its neighbour.
                                    Qt.callLater(() => {
                                        if (panel.opened)
                                            panel.focusNeighbourAfterRemoval(row.index);
                                    });
                                }
                            }
                            objectName: "trashRestore-" + row.index
                            text: qsTr("Restore")
                            symbol: "undo"
                            compact: row.width < 480
                            enabled: !trashModel.busy && !panel.batchRunning
                        }
                        ToolbarButton {
                            onClicked: {
                                panel.pendingKey = row.modelData.key;
                                panel.pendingOriginal = row.modelData.original;
                                panel.removedIndex = row.index;
                                purgeDialog.open();
                            }
                            objectName: "trashPurge-" + row.index
                            // Permanent removal is never a single click (REQ-OPS-062):
                            // it opens the confirmation with this object named.
                            text: qsTr("Delete forever…")
                            symbol: "delete_forever"
                            contentColor: Theme.error
                            compact: true
                            enabled: !trashModel.busy && !panel.batchRunning
                        }
                    }
                }
            }
        }

        Label {
            Layout.fillWidth: true
            visible: !panel.shownEntries.length && !trashModel.busy && !trashModel.error.length &&
                     !panel.problems.length
            text: panel.entries.length ? qsTr("No matching items in the trash.") : qsTr("The trash is empty.")
            color: Theme.mOnSurfaceVariant
            horizontalAlignment: Text.AlignHCenter
        }
        ToolbarButton {
            onClicked: trashModel.refresh()
            objectName: "trashReload"
            Layout.alignment: Qt.AlignHCenter
            visible: panel.entries.length === 0 && !trashModel.busy
            text: qsTr("Refresh")
            symbol: "refresh"
            contentColor: Theme.primary
        }
    }

    // Destructive action separated from the safe ones and confirmed explicitly.
    footer: Item {
        implicitHeight: Theme.scaled(88)
        RowLayout {
            anchors.fill: parent
            anchors.margins: Theme.space2XL
            anchors.topMargin: Theme.spaceM
            spacing: Theme.spaceM
            Label {
                Layout.fillWidth: true
                text: trashModel.location()
                color: Theme.mOnSurfaceVariant
                elide: Text.ElideMiddle
                FullTextHint {}
                font.pixelSize: Theme.fontSmall
            }
            ToolbarButton {
                // Emptying the trash is destructive and needs the confirmation dialog;
                // arming the confirmation keeps the keyboard and pointer routes on one path.
                id: emptyButton
                onClicked: {
                    if (panel.dispatcher)
                        panel.dispatcher.dispatch("clearTrash");
                    else
                        panel.clearTrash();
                }
                objectName: "trashEmptyButton"
                text: qsTr("Empty the trash…")
                symbol: "delete_forever"
                contentColor: Theme.error
                enabled: trashModel.count > 0 && !trashModel.busy && !panel.batchRunning
            }
            ToolbarButton {
                id: closeButton
                enabled: !trashModel.purgeActive && !trashModel.restoreActive && !panel.batchRunning
                onClicked: panel.close()
                objectName: "trashPanelClose"
                Layout.leftMargin: Theme.spaceM
                text: qsTr("Close")
            }
        }
    }
    Connections {
        function onPurgeActiveChanged() {
            Qt.callLater(panel.focusPurgeAction);
        }
        function onPurgeCancelledChanged() {
            if (trashModel.purgeActive)
                Qt.callLater(panel.focusPurgeAction);
        }
        function onBusyChanged() {
            if (!trashModel.busy && trashModel.purgeCancelled && trashModel.purgeTotal > 0) {
                Qt.callLater(() => {
                    if (!panel.confirming && !trashModel.busy) {
                        panel.focusNeighbourAfterRemoval(panel.removedIndex);
                        panel.removedIndex = -1;
                    }
                });
            }
        }
        function onEntriesChanged() {
            Qt.callLater(panel.ensureFocusAfterModelChange);
        }
        target: trashModel
    }

    // Second step of emptying: the button above only arms the action.
    Dialog {
        id: confirmEmpty
        onOpened: emptyCancel.forceActiveFocus()
        onClosed: Qt.callLater(() => {
            if (!panel.opened || panel.confirming)
                return;
            if (emptyButton.enabled && !trashModel.purgeActive)
                emptyButton.forceActiveFocus();
            else
                panel.focusPurgeAction();
        })
        closePolicy: Popup.CloseOnEscape
        objectName: "trashEmptyConfirm"
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        width: Math.min(420, parent ? parent.width - 32 : 420)
        padding: Theme.space2XL
        standardButtons: Dialog.NoButton
        background: Rectangle {
            color: Theme.surfaceContainerHighest
            radius: Theme.blobLargeRadius
        }
        contentItem: ColumnLayout {
            spacing: Theme.spaceM
            Label {
                Layout.fillWidth: true
                objectName: "trashEmptyScope"
                text: panel.filterTerm ? qsTr("Empty the entire trash, including items hidden by the filter? This cannot be undone.") :
                                         qsTr("Delete every object in the trash permanently? They cannot be restored.")
                color: Theme.mOnSurface
                wrapMode: Text.Wrap
                font.family: Theme.fontFamily
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                spacing: Theme.spaceS
                ToolbarButton {
                    id: emptyCancel
                    onClicked: confirmEmpty.close()
                    objectName: "trashEmptyCancel"
                    text: qsTr("Cancel")
                }
                ToolbarButton {
                    onClicked: {
                        confirmEmpty.close();
                        trashModel.emptyAll();
                        Qt.callLater(() => {
                            if (panel.opened)
                                panel.focusNeighbourAfterRemoval(0);
                        });
                    }
                    objectName: "trashEmptyConfirmButton"
                    destructive: true
                    contentColor: Theme.error
                    symbol: "delete_forever"
                    text: qsTr("Clear")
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
    }

    // Permanent removal of a single trashed object.
    Dialog {
        id: purgeDialog
        onOpened: purgeCancel.forceActiveFocus()
        onClosed: Qt.callLater(() => {
            if (!panel.opened || panel.confirming)
                return;
            if (!trashModel.purgeActive && !panel.entries.length)
                closeButton.forceActiveFocus();
            else
                panel.focusNeighbourAfterRemoval(panel.removedIndex);
        })
        closePolicy: Popup.CloseOnEscape
        objectName: "trashPurgeConfirm"
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        width: Math.min(460, parent ? parent.width - 32 : 460)
        padding: Theme.space2XL
        standardButtons: Dialog.NoButton
        background: Rectangle {
            color: Theme.surfaceContainerHighest
            radius: Theme.blobLargeRadius
        }
        contentItem: ColumnLayout {
            spacing: Theme.spaceM
            Label {
                Layout.fillWidth: true
                //: %1 is a displayed file or folder name.
                text: qsTr("Delete \"%1\" permanently? It cannot be restored.").arg(
                          Format.displayPath(panel.pendingOriginal))
                color: Theme.mOnSurface
                wrapMode: Text.WrapAnywhere
                maximumLineCount: 6
                elide: Text.ElideRight
                font.family: Theme.fontFamily
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                spacing: Theme.spaceS
                ToolbarButton {
                    id: purgeCancel
                    onClicked: purgeDialog.close()
                    objectName: "trashPurgeCancel"
                    text: qsTr("Cancel")
                }
                ToolbarButton {
                    onClicked: {
                        purgeDialog.close();
                        trashModel.purge(panel.pendingKey);
                        Qt.callLater(() => {
                            if (panel.opened)
                                panel.focusNeighbourAfterRemoval(panel.removedIndex);
                        });
                    }
                    objectName: "trashPurgeConfirmButton"
                    destructive: true
                    text: qsTr("Delete forever")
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
    }

    Dialog {
        id: reportDialog
        onOpened: reportClose.forceActiveFocus()
        onClosed: if (panel.opened)
                      closeButton.forceActiveFocus()
        objectName: "trashBatchReport"
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        width: Math.min(panel.width, 520)
        height: Math.min(panel.height, 400)
        padding: Theme.spaceXL
        closePolicy: Popup.CloseOnEscape
        background: Rectangle {
            color: Theme.surfaceContainerHighest
            radius: Theme.blobLargeRadius
        }
        contentItem: ColumnLayout {
            spacing: Theme.spaceM
            Label {
                text: qsTr("Restore results")
                color: Theme.onSurface
                font.pixelSize: Theme.fontLarge
            }
            ListView {
                id: batchReport
                objectName: "trashBatchResults"
                Layout.fillWidth: true
                Layout.fillHeight: true
                activeFocusOnTab: true
                clip: true
                spacing: Theme.spaceM
                ScrollBar.vertical: ScrollBar {}
                delegate: Label {
                    required property int index
                    required property var modelData
                    objectName: "trashReceipt-" + index
                    width: batchReport.width - Theme.spaceL
                    text: Format.displayPath(modelData.original) + "\n" + modelData.status
                    textFormat: Text.PlainText
                    color: Theme.onSurface
                    wrapMode: Text.WrapAnywhere
                }
            }
            ToolbarButton {
                id: reportClose
                onClicked: reportDialog.close()
                objectName: "trashReportClose"
                Layout.alignment: Qt.AlignRight
                text: qsTr("Close")
            }
        }
    }

    // Occupied original path: offer an alternative name, never rename silently.
    Dialog {
        id: conflictDialog
        property bool useAlternative: false
        onOpened: conflictCancel.forceActiveFocus()
        onAboutToShow: useAlternative = false
        onClosed: {
            if (panel.batchRunning) {
                if (useAlternative && !panel.stopping)
                    panel.runBatchEntry(true);
                else {
                    panel.stopping = true;
                    panel.record(qsTr("Cancelled"));
                    panel.advanceBatch();
                }
            } else if (panel.opened) {
                closeButton.forceActiveFocus();
            }
        }
        objectName: "trashRestoreConflict"
        closePolicy: Popup.CloseOnEscape
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        width: Math.min(480, parent ? parent.width - 32 : 480)
        padding: Theme.space2XL
        standardButtons: Dialog.NoButton
        background: Rectangle {
            color: Theme.surfaceContainerHighest
            radius: Theme.blobLargeRadius
        }
        contentItem: ColumnLayout {
            spacing: Theme.spaceM
            Label {
                Layout.fillWidth: true
                //: %1 is a displayed file or folder name.
                text: qsTr("\"%1\" already exists. Restore under a different name?").arg(
                          Format.displayPath(panel.pendingOriginal))
                color: Theme.mOnSurface
                wrapMode: Text.WrapAnywhere
                font.family: Theme.fontFamily
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                spacing: Theme.spaceS
                ToolbarButton {
                    id: conflictCancel
                    objectName: "trashConflictCancel"
                    onClicked: conflictDialog.close()
                    text: qsTr("Cancel")
                }
                ToolbarButton {
                    onClicked: {
                        conflictDialog.useAlternative = true;
                        conflictDialog.close();
                        if (panel.batchRunning)
                            return;
                        trashModel.restoreWithAlternative(panel.pendingKey);
                        Qt.callLater(() => {
                            if (panel.opened)
                                closeButton.forceActiveFocus();
                        });
                    }
                    objectName: "trashRestoreAlternative"
                    text: qsTr("Under a new name")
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
