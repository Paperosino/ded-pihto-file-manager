pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

ApplicationWindow {
    id: window
    property var storageDialogRef: storageDialog
    // Compatibility counter for the primary pane. FileView owns frame delivery.
    property int thumbnailBatchRevision: 0
    property real inputIntentRevision: 0
    function observeUserInput() {
        ++inputIntentRevision;
    }
    /// Whether a second panel is open (REQ-VIEW-060).
    property bool vimMode: false
    function toggleVim() {
        activeFileView.clearTypeAhead();
        vimMode = !vimMode;
        activeFileView.focusContent();
    }
    function vimFilter() {
        filterBar.open();
    }
    property bool splitOpen: false
    property var tabLocations: []
    property int activeTab: 0
    property bool tabSessionReady: false
    property var startupTabView: null
    function persistTabs() {
        if (!tabSessionReady || previewReturnTab >= 0 || primaryFolder.busy
                || primaryFolder.error.length || !primaryFolder.location.length)
            return;
        // restoreDirectory publishes its location asynchronously. Consume once,
        // after folder defaults, before the first successful session write.
        const initial = startupTabView;
        startupTabView = null;
        if (initial && activeTab === initial.index && primaryFolder.canonicalLocation(
                    primaryFolder.location) === initial.uri) {
            view.appliedLocation = primaryFolder.location;
            view.mode = initial.mode;
            view.zoomLevel = initial.zoom;
        }
        const views = tabLocations.map((_, i) => {
            if (i === activeTab)
                return [view.mode, view.zoomLevel];
            const layout = jumpLists[i]?.layout;
            return layout ? [layout.mode, layout.zoom] : null;
        });
        primaryFolder.rememberTabs(JSON.stringify([activeTab, tabLocations, views]));
    }
    Connections {
        target: view
        function onModeChanged() {
            Qt.callLater(window.persistTabs);
        }
        function onZoomLevelChanged() {
            Qt.callLater(window.persistTabs);
        }
    }
    onTabLocationsChanged: Qt.callLater(persistTabs)
    onActiveTabChanged: Qt.callLater(persistTabs)
    // A folder opens in the background. A file has a temporary preview tab
    // whose lifetime follows the existing safe viewer, never an external launch.
    property int previewReturnTab: -1
    function middleTab(uri, directory) {
        if (!uri || window.anyModalOpen || primaryFolder.busy)
            return;
        if (directory) {
            tabLocations = tabLocations.concat([uri]);
            return;
        }
        previewReturnTab = activeTab;
        tabLocations = tabLocations.concat([uri]);
        activeTab = tabLocations.length - 1;
        quickView.showFor(primaryFolder.folderLabel(uri), uri, false);
    }
    function finishPreviewTab() {
        if (previewReturnTab < 0)
            return;
        activeTab = previewReturnTab;
        previewReturnTab = -1;
        tabLocations = tabLocations.slice(0, -1);
        activeFileView.forceActiveFocus();
    }
    function openNewTab(uri) {
        if (!uri || !uri.length || folder.busy)
            return;
        trail(tabLocations.length);
        activateLocation(tabLocations.concat([uri]), jumpLists.slice(), tabLocations.length, 0);
    }
    function switchTab(index) {
        if (primaryFolder.busy || previewReturnTab >= 0 || index < 0 || index >= tabLocations.length
                || index === activeTab)
            return;
        trail(tabLocations.length - 1);
        activateLocation(tabLocations, jumpLists, index, 0);
    }
    function openSelectedInNewTab() {
        if (window.anyModalOpen || folder.busy || folder.creatingDirectory)
            return;
        const source = activeFileView;
        const model = source.activeDirectoryModel;
        if (!model || model.busy || model.refreshing)
            return;
        const row = source.currentIndex;
        const uri = source.treeActive ? source.treeCurrentUri : (row >= 0 && model.isDirectoryRow(
                                                                     row) ? model.rowUri(row) :
                                                                            source.activeLocation);
        if (uri.length)
            openNewTab(uri);
    }
    property bool placesVisible: true
    readonly property var placesKeys: ["F9", "F10", "Ctrl+Alt+P"]
    readonly property var refreshKeys: ["F5", "Ctrl+R"]
    // REQ-KBD-040: a non-F-key alternative exists for every F-key action.
    readonly property var fullscreenKeys: ["F11", "Ctrl+Shift+F11", "Ctrl+Shift+U"]
    readonly property bool narrowPlaces: width < 700
    // Logical key codes shared with FileView (REQ-KBD-005); the view reads them from
    // the window so the palette registry and direct handlers own the same action code.
    readonly property int contextMenuKey: Qt.Key_Menu
    readonly property int contextMenuKeyAlt: Qt.Key_F10
    readonly property int typeAheadPreviousKey: Qt.Key_G
    readonly property int typeAheadNextKey: Qt.Key_F3
    function openSortMenu() {
        sortMenu.popup();
    }
    function addBookmarkHere() {
        if (window.narrowPlaces) {
            placesDrawer.open();
            narrowPlacesSidebar.addCurrent();
        } else {
            window.placesVisible = true;
            widePlaces.addCurrent();
        }
    }
    // Per-tab cursor trails are parallel to locations. Identical paths are distinct tabs.
    property var jumpLists: []
    property int nextTabKey: 0
    property bool changingLocationTabs: false
    function activateLocation(locations, logs, index, duplicate) {
        const previous = trail(activeTab);
        const next = logs[index];
        if (previous !== next && view.newFolderEditing)
            return;
        if (previous !== next) {
            view.cancelBand();
            view.rememberDirectory();
            previous.layout = {
                mode: view.mode,
                zoom: view.zoomLevel,
                widths: view.columnWidths.slice(),
                details: view.detailMask,
                propertyId: view.propertyId,
                history: view.returnHistory.slice()
            };
        }
        const layout = duplicate ? logs.find(entry => entry.key === duplicate)?.layout :
                                   next.layout;


        changingLocationTabs = true;
        const accepted = primaryFolder.activateLocationTab(locations[index], JSON.stringify(
                                                               [previous.key, next.key, duplicate,
                                                                logs.map(entry => entry.key)]));
        changingLocationTabs = false;
        if (!accepted)
            return;
        jumpLists = logs;
        activeTab = index;
        tabLocations = locations;
        if (previous !== next) {
            view.returnHistory = layout?.history ? layout.history.slice() : [];
            view.pendingReturn = null;
            view.representationCursorUri = "";
            if (layout) {
                view.appliedLocation = primaryFolder.location;
                view.mode = layout.mode;
                view.zoomLevel = layout.zoom;
                if (layout.widths) {
                    view.columnWidths = layout.widths.slice();
                    view.detailMask = layout.details;
                    view.propertyId = layout.propertyId || "";
                } else
                    view.reloadColumnWidths();
                const saved = view.returnHistory.find(item => item.key
                                                              === primaryFolder.canonicalLocation(
                                                                  primaryFolder.location));
                if (saved)
                    view.pendingReturn = {
                        receipt: saved,
                        input: view.externalInputRevision
                    };
            } else {
                view.appliedLocation = "";
                view.reloadColumnWidths();
            }
        }
        view.forceActiveFocus();
    }
    function trail(index) {
        while (jumpLists.length <= index)
            jumpLists.push({
                               key: ++nextTabKey,
                               items: [],
                               at: -1
                           });
        return jumpLists[index];
    }
    function rememberJump(uri) {
        if (!uri || previewReturnTab >= 0 || primaryFolder.busy || primaryFolder.refreshing)
            return;
        const log = trail(activeTab);
        if (log.items[log.at] === uri)
            return;
        log.items.splice(log.at + 1);
        log.items.push(uri);
        if (log.items.length > 128)
            log.items.shift();
        log.at = log.items.length - 1;
    }
    function revisit(delta) {
        const log = trail(activeTab);
        if (!log.items[log.at + delta] || primaryFolder.busy || secondaryActive)
            return;
        const uri = log.items[log.at + delta];
        const parent = primaryFolder.parentLocation(uri);
        if (!parent || (parent !== primaryFolder.canonicalLocation(primaryFolder.location) && !view.navigateTo(
                            parent)))
            return;
        log.at += delta;
        view.representationLeadAtStage = primaryFolder.selectionLeadUri;
        view.representationCursorUri = uri;
        Qt.callLater(view.restoreRepresentationCursor);
    }
    readonly property bool closingWindow: tabLocations.length === 1 && !splitOpen
                                          && previewReturnTab < 0
    readonly property bool canCloseTab: !folder.creatingDirectory && (closingWindow || !folder.busy)
    function arrangeTabs(operation, index, to = -1) {
        if (operation === "close" && index === 0 && closingWindow && canCloseTab) {
            window.close();
            return;
        }
        if (primaryFolder.busy || previewReturnTab >= 0 || index < 0 || index
                >= tabLocations.length)

            return;
        trail(tabLocations.length - 1);
        const entries = tabLocations.map((uri, i) => ({
            uri,
            log: jumpLists[i],
            current: i === activeTab
        }));
        const previous = entries[activeTab];
        if (operation === "close") {
            if (entries.length === 1) {
                if (splitOpen)
                    toggleSplit();
                return;
            }
            entries.splice(index, 1);
        } else if (operation === "left")
            entries.splice(0, index);
        else if (operation === "right")
            entries.splice(index + 1);
        else if (operation === "duplicate") {
            const source = entries[index];
            previous.current = false;
            entries.splice(index + 1, 0, {
                               uri: source.uri,
                               current: true,
                               log: {
                                   key: ++nextTabKey,
                                   items: source.log.items.slice(),
                                   at: source.log.at
                               }
                           });
        } else if (operation === "move" && to >= 0 && to < entries.length && index !== to)
            entries.splice(to, 0, entries.splice(index, 1)[0]);
        else
            return;
        const current = entries.findIndex(entry => entry.current);
        const next = current >= 0 ? current : operation === "left" ? 0 : Math.min(index,
                                                                                  entries.length
                                                                                  - 1);
        activateLocation(entries.map(entry => entry.uri), entries.map(entry => entry.log), next,
                         operation === "duplicate" ? entries[index].log.key : 0);
    }
    function closeTab() {
        arrangeTabs("close", activeTab);
    }
    HicsMenu {
        id: tabMenu
        objectName: "locationTabMenu"
        property int row: -1
        HicsMenuItem {
            objectName: "duplicateLocationTab"
            text: qsTr("Duplicate tab")
            onTriggered: window.arrangeTabs("duplicate", tabMenu.row)
        }
        HicsMenuItem {
            text: qsTr("Close tabs to the left")
            enabled: tabMenu.row > 0
            onTriggered: window.arrangeTabs("left", tabMenu.row)
        }
        HicsMenuItem {
            text: qsTr("Close tabs to the right")
            enabled: tabMenu.row + 1 < window.tabLocations.length
            onTriggered: window.arrangeTabs("right", tabMenu.row)
        }
        HicsMenuItem {
            text: qsTr("Move tab left")
            enabled: tabMenu.row > 0
            onTriggered: window.arrangeTabs("move", tabMenu.row, tabMenu.row - 1)
        }
        HicsMenuItem {
            text: qsTr("Move tab right")
            enabled: tabMenu.row + 1 < window.tabLocations.length
            onTriggered: window.arrangeTabs("move", tabMenu.row, tabMenu.row + 1)
        }
        HicsMenuItem {
            text: qsTr("Close")
            onTriggered: window.arrangeTabs("close", tabMenu.row)
        }
    }
    function nextTab() {
        if (tabLocations.length > 1)
            switchTab((activeTab + 1) % tabLocations.length);
    }
    function previousTab() {
        if (tabLocations.length > 1)
            switchTab((activeTab + tabLocations.length - 1) % tabLocations.length);
    }
    function togglePlaces() {
        if (otherModalOpen || activeFileView.newFolderEditing)
            return;
        if (narrowPlaces) {
            if (placesDrawer.opened)
                placesDrawer.close();
            else
                placesDrawer.open();
        } else {
            placesVisible = !placesVisible;
            if (placesVisible)
                widePlaces.focusSidebar();
            else
                activeFileView.forceActiveFocus(Qt.ShortcutFocusReason);
        }
    }
    function navigatePlace(uri) {
        if (activeFileView.navigateTo(uri)) {
            if (placesDrawer.visible) {
                placesDrawer.close();
                activeFileView.forceActiveFocus(Qt.ShortcutFocusReason);
            }
        }
    }
    function openPlaceInNewTab(uri) {
        if (!uri || !uri.length || folder.busy)
            return;
        if (placesDrawer.visible)
            placesDrawer.close();
        openNewTab(uri);
    }
    onNarrowPlacesChanged: if (!narrowPlaces)
                               placesDrawer.close()
    property bool sleepPausedCopy: false
    property int sleepCheckpointPending: 0
    readonly property bool sleepCopyReady: !copyDialog.reportJob.busy
                                           || copyDialog.report.pauseStatus === "paused"
    function startSleepCheckpoint() {
        if (!sleepCheckpointPending)
            return;
        const cycle = sleepCheckpointPending;
        sleepCheckpointPending = 0;
        sleepCopyLimit.stop();
        primaryFolder.checkpointJournal(cycle);
    }
    onSleepCopyReadyChanged: if (sleepCopyReady)
                                 startSleepCheckpoint()
    // Even a non-interruptible backend must get a best-effort checkpoint.
    Timer {
        id: sleepCopyLimit
        interval: 1200
        onTriggered: window.startSleepCheckpoint()
    }
    Connections {
        target: sleepMonitor
        function onSuspending(cycle) {
            if (searchDialog.systemSleeping)
                return;
            searchDialog.suspendIdle();
            primaryFolder.setThumbnailPaused(true);
            const job = copyDialog.reportJob;
            window.sleepPausedCopy = job.busy && !job.pauseRequested && [1, 2].includes(
                        copyDialog.report.phase);
            if (window.sleepPausedCopy)
                job.requestPause(true);
            window.sleepCheckpointPending = cycle;
            if (window.sleepCopyReady)
                window.startSleepCheckpoint();
            else
                sleepCopyLimit.restart();
        }
        function onResumed() {
            window.sleepCheckpointPending = 0;
            sleepCopyLimit.stop();
            searchDialog.resumeIdle();
            primaryFolder.setThumbnailPaused(false);
            const job = copyDialog.reportJob;
            if (window.sleepPausedCopy && job.busy && job.pauseRequested)
                job.requestPause(false);
            window.sleepPausedCopy = false;
            primaryFolder.refresh();
            primaryFolder.refreshVolumeSpace();
            placesModel.refresh();
            storageDialog.revalidateMounts();
        }
    }
    PlacesModel {
        id: placesModel
        objectName: "placesModel"
        readonly property string tagFolder: ready && (collapsed & 8) && (widePlaces.visible
                                                                         || placesDrawer.visible)
                                            ? widePlaces.currentUri : ""
        readonly property bool tagHidden: !!window.activeFolder?.showHidden
        function refreshTags() {
            scanTags(tagFolder, tagHidden);
        }
        onTagFolderChanged: Qt.callLater(refreshTags)
        onTagHiddenChanged: if (tagFolder.length)
                                Qt.callLater(refreshTags)
    }
    Drawer {
        id: placesDrawer
        objectName: "placesDrawer"
        edge: window.mirrored ? Qt.RightEdge : Qt.LeftEdge
        width: Math.min(Theme.space2XL * 10, window.width - Theme.space3XL)
        height: window.height
        modal: true
        interactive: window.narrowPlaces && !window.activeFileView.newFolderEditing &&
                     !narrowPlacesSidebar.bookmarkPointerDown && !narrowPlacesSidebar.reorderActive
        closePolicy: narrowPlacesSidebar.reorderActive ? Popup.NoAutoClose : Popup.CloseOnEscape
                                                         | Popup.CloseOnPressOutside
        onOpened: narrowPlacesSidebar.focusSidebar()
        onAboutToHide: narrowPlacesSidebar.cancelPaste()
        background: Rectangle {
            color: Theme.surfaceContainerLow
            radius: Theme.radiusLarge
        }
        enter: Transition {
            NumberAnimation {
                property: "position"
                from: 0
                to: 1
                duration: Motion.inspectorDuration
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Motion.inspectorCurve
            }
        }
        exit: Transition {
            NumberAnimation {
                property: "position"
                to: 0
                duration: Motion.inspectorDuration
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Motion.inspectorCurve
            }
        }
        PlacesSidebar {
            id: narrowPlacesSidebar
            onTagHit: hit => {
                if (hit.parentUri !== currentUri)
                    return;
                placesDrawer.close();
                searchDialog.reveal(window.activeFileView, hit);
            }
            onStorageRequested: {
                placesDrawer.close();
                storageDialog.showFor(window.activeFileView);
            }
            onRecentRequested: {
                placesDrawer.close();
                searchDialog.showRecent(window.activeFileView);
            }
            objectName: "narrowPlacesSidebar"
            // Scope the shortcut to the popup. A focused delegate may be recycled
            // during model changes, so key bubbling alone cannot own dismissal.
            Shortcut {
                sequences: window.placesKeys
                autoRepeat: false
                enabled: placesDrawer.visible && !window.otherModalOpen &&
                         !window.activeFileView.newFolderEditing &&
                         !narrowPlacesSidebar.reorderActive
                onActivated: placesDrawer.close()
            }
            anchors.fill: parent
            places: placesModel
            currentUri: window.activeFolder.canonicalLocation(window.activeFileView.activeLocation)
            currentLocation: window.activeFileView.activeLocation
            returnFocusItem: window.activeFileView
            onNavigateRequested: uri => window.navigatePlace(uri)
            onNewTabRequested: uri => window.openPlaceInNewTab(uri)
        }
    }
    property bool secondaryCreated: false
    property int splitFocusGeneration: 0
    readonly property var activeFileView: secondaryActive && secondaryLoader.item
                                          ? secondaryLoader.item.fileView : view
    readonly property var activeFolder: activeFileView.activeDirectoryModel
    readonly property var otherFileView: splitOpen && secondaryLoader.item ? secondaryActive ? view :
                                                                                               secondaryLoader.item.fileView :
                                                                                               null
    readonly property var folder: activeFolder
    /// Whether the second panel owns the keyboard.
    property bool secondaryActive: false
    readonly property var selectionStatusView: activeFileView
    readonly property var selectionStatusModel: selectionStatusView.activeDirectoryModel
    /// The folder the second panel opens on.
    property string secondaryLocation: ""
    property bool restoringSplit: false
    /// Any modal anywhere in the window, for the panels' popup suppression.
    property bool pickerOpen: false
    readonly property bool unrelatedModalOpen: trashPanel.visible || nonTrashModalOpen
    readonly property bool nonTrashModalOpen: propertyChooser.visible || tarDialog.visible
                                              || keyEditor.visible || desktop.visible || pickerOpen
                                              || commandPalette.visible || patternDialog.visible
                                              || undoConflict.visible || properties.visible
                                              || appChooser.visible || riskDialog.visible
                                              || recoveryDialog.visible || searchDialog.visible
                                              || storageDialog.visible || permanentDelete.visible
                                              || moveDialog.visible || quickView.visible
                                              || widePlaces.editorOpen
                                              || narrowPlacesSidebar.editorOpen
    readonly property bool otherModalOpen: unrelatedModalOpen || copyDialog.visible
                                           || copyReport.visible || batchRenameDialog.visible
    readonly property bool anyModalOpen: otherModalOpen || placesDrawer.visible
    readonly property bool fontsReady: Theme.bodyFont.status === FontLoader.Ready
                                       && Theme.symbolFont.status === FontLoader.Ready
    readonly property int motionDuration: Theme.effectsDuration
    // Restore only the client area. Position and monitor selection are up to the compositor.
    readonly property var savedWindow: JSON.parse(hicsPreferences.windowGeometry())
    property bool geometryReady: false
    property int normalWidth: 1100
    property int normalHeight: 760
    property bool normalMaximized: false
    minimumWidth: 640
    minimumHeight: 480
    width: 1100
    height: 760
    function trackGeometry() {
        if (!geometryReady)
            return;
        if (visibility === Window.Windowed) {
            normalWidth = width;
            normalHeight = height;
            normalMaximized = false;
        } else if (visibility === Window.Maximized) {
            normalMaximized = true;
        }
    }
    function persistGeometry() {
        trackGeometry();
        if (geometryReady && (savedWindow || normalMaximized || normalWidth !== 1100
                              || normalHeight !== 760))
            hicsPreferences.rememberGeometry(normalWidth, normalHeight, normalMaximized);
    }
    onWidthChanged: if (geometryReady)
                        Qt.callLater(trackGeometry)
    onHeightChanged: if (geometryReady)
                         Qt.callLater(trackGeometry)
    Connections {
        target: Qt.application
        function onAboutToQuit() {
            window.persistGeometry();
        }
    }
    title: qsTr("Ded Pikhto — Files")
    // REQ-I18N-024: the whole layout mirrors for a right-to-left UI. Icons, numbers,
    // paths and shortcuts explicitly opt out where the spec says so (§4.6); everything
    // else inherits the mirrored order.
    LayoutMirroring.enabled: Qt.application.layoutDirection === Qt.RightToLeft
    LayoutMirroring.childrenInherit: true
    readonly property bool mirrored: LayoutMirroring.enabled
    readonly property QtObject themeTokens: Theme
    color: themeTokens.surface
    background: Rectangle {
        color: window.themeTokens.surface
    }
    font.family: Theme.fontFamily
    // REQ-A11Y-025/026/027/028: what a screen reader hears, and when. The window keeps
    // one announcement channel; a message is spoken only when it changes, so a copy of
    // 1200 files produces a start, a few milestones and a completion instead of 1200
    // announcements. Every string is produced here with `qsTr()`; Rust only supplies the
    // numbers.
    property string announcement: ""
    property bool announcementAssertive: false
    /// The bridge element that speaks (declared below, resolved at call time).
    property Item announceBridgeItem: null
    function announce(message, assertive) {
        if (!message || !message.length)
            return;
        // Rebinding the same text would not change `announcement`, so clear it first.
        if (announcement === message)
            announcement = "";
        announcementAssertive = assertive === true;
        announcement = message;
        extension.announce(message, assertive === true);
    }
    // A folder transition supersedes cursor speech. Defer until busy has
    // settled so streamed inserts never announce intermediate counts.
    property string lastSpokenFolder: ""
    readonly property string speechLocation: activeFileView?.activeLocation ?? ""
    readonly property int speechIndex: activeFileView?.readyTreeItem?.currentIndex ?? activeFileView
                                       ?.readyColumnsItem?.currentIndex ?? activeFileView
                                       ?.currentIndex ?? -1
    function speakFolder() {
        if (!speechLocation || !folder || folder.busy || folder.error.length || speechLocation === lastSpokenFolder
                || window.anyModalOpen)
            return;
        lastSpokenFolder = speechLocation;
        cursorSpeech.stop();
        if (extension.navigationSpeechEnabled()) {
            //: %2 identifies the folder and %1 includes the visible count and sort key.
            window.announce(Format.pair(qsTr("%2. %1"), activeFileView.accessibilityDescription,
                                        activeFileView.accessibilityName), false);
        }
    }
    onSpeechLocationChanged: Qt.callLater(window.speakFolder)
    Connections {
        target: window.folder
        function onBusyChanged() {
            if (window.folder.busy)
                cursorSpeech.stop();
            else
                Qt.callLater(window.speakFolder);
        }
    }
    onSpeechIndexChanged: {
        if (speechIndex < 0 || !folder || folder.busy || anyModalOpen ||
                !activeFileView.activeFocus || !extension.navigationSpeechEnabled())
            return;
        cursorSpeech.owner = activeFileView;
        cursorSpeech.location = speechLocation;
        cursorSpeech.index = speechIndex;
        cursorSpeech.restart();
    }
    Timer {
        id: cursorSpeech
        property FileView owner
        property string location
        property int index
        interval: 120
        onTriggered: {
            if (!owner || owner !== window.activeFileView || !owner.activeFocus || window.anyModalOpen
                    || index !== window.speechIndex || location !== window.speechLocation ||
                    !window.folder || window.folder.busy || owner.newFolderEditing
                    || owner.contextMenuShowing || !extension.navigationSpeechEnabled())
                return;
            const tree = owner.readyTreeItem;
            let row;
            if (tree) {
                const child = tree.rows[index];
                if (!child)
                    return;
                row = {
                    name: child.name,
                    directory: child.directory,
                    bytes: child.bytes,
                    modified: child.modified,
                    selected: tree.selectedUris.includes(child.uri)
                };
            } else {
                row = window.folder.speechRow(index);
            }
            if (!row?.name)
                return;
            const kind = row.type || (row.directory ? qsTr("Folder") : qsTr("File"));
            const size = row.directory ? qsTr("Folder size not calculated") : (row.bytes ? Format.dataSizeText(
                                                                                               row.bytes) :
                                                                                           qsTr("Size unavailable"));
            const date = row.modified ? Format.relativeTimeText(row.modified) : qsTr(
                                            "Date unavailable");
            const state = row.selected ? qsTr("Selected") : qsTr("Not selected");
            //: %7 name, %1 type, %2 size, %3 date, %4 position, %5 total, %6 selection.
            const description = qsTr("%7. %1. %2. %3. %4 of %5. %6").arg(kind).arg(size).arg(date).arg(
                      Format.number(index + 1)).arg(Format.number(owner.entryCount)).arg(state).arg(
                      Format.displayName(row.name));
            window.announce(description, false);
        }
    }
    /// The milestone already spoken for the current paste job: "" (nothing), "start",
    /// "25", "50", "75" or "done" (REQ-A11Y-025).
    property string announcedPasteStage: ""
    /// `a11y.verbose_progress` (spec 21 §3.6, REQ-A11Y-028): off by default, so the
    /// intermediate percentages stay silent for someone who does not want them.
    property bool verboseProgress: false
    property string lastProgressAnnouncement: ""
    /// The percentage milestone a completed count has crossed: only the top one, so a
    /// poll that skips from 10 % to 80 % speaks once, not twice.
    function progressMilestone(processed, total) {
        if (!(total > 0) || !(processed > 0))
            return "";
        const percent = Math.floor(processed * 100 / total);
        return percent >= 75 ? "75" : percent >= 50 ? "50" : percent >= 25 ? "25" : "";
    }
    /// The message for one milestone, or "" when this milestone must stay silent.
    /// Pure apart from `qsTr`, so the probe can drive it with its own numbers.
    function progressMessage(stage, processed, total, failed, error) {
        const count = Number(total) || 0;
        if (stage === "start") {
            //: "The copy job started; %n is the number of entries."
            return count > 0 ? qsTr("Copying %n entries started", "", count) : qsTr(
                                   "Copying started");
        }
        if (stage === "done") {
            const failures = Number(failed) || 0;
            if (failures > 0 || (error && error.length))
                //: "The copy job finished with errors; %n is the number of entries processed."
                return qsTr("Copying finished with errors, %n entries processed", "", Number(
                                processed) || 0);
            //: "The copy job finished; %n is the number of entries it processed."
            return qsTr("Copying finished, %n entries", "", Number(processed) || 0);
        }
        // REQ-A11Y-028: the percentages exist only when the user asked for them.
        if (!verboseProgress)
            return "";
        //: "An intermediate copy milestone; %1 is 25, 50 or 75; %n is the number processed."
        return qsTr("Copying %1, %n entries processed", "", Number(processed) || 0).arg(
                    //: %1 is a percentage without the percent sign.
                    qsTr("%1%").arg(stage));
    }
    function announceProgress(stage, processed, total, failed, error) {
        if (stage === announcedPasteStage)
            return;
        if (stage !== "start" && stage !== "done" && announcedPasteStage !== "start")
            return;
        const message = progressMessage(stage, processed, total, failed, error);
        announcedPasteStage = stage;
        if (!message.length || message === lastProgressAnnouncement)
            return;
        lastProgressAnnouncement = message;
        // A failure at the end must interrupt (REQ-A11Y-026), the rest waits its turn.
        const assertive = stage === "done" && ((Number(failed) || 0) > 0 || (error && error.length)
                                               > 0);
        announce(message, assertive);
    }
    // A background copy keeps publishing when its dialog closes. Only numeric
    // progress and translated labels leave the process, never file paths.
    function publishDesktopProgress() {
        const copying = copyDialog.reportJob.busy;
        const report = copying ? copyDialog.report : pasteReport;
        const active = copying || pasteJob.busy;
        const total = Number(report.total || 0);
        let fraction = 0;
        if (total > 0 && report.phase === 2) {
            fraction = copying ? copyDialog.fraction : Number(report.processed || 0) / total;
        }
        desktopProgress.update(active, fraction, window.title, qsTr("File operations"));
    }
    Connections {
        target: copyDialog.reportJob
        property string spoken: ""
        function onBusyChanged() {
            Qt.callLater(window.publishDesktopProgress);
            const report = copyDialog.report;
            if (copyDialog.reportJob.busy) {
                desktopProgress.invalidateCompletion();
                window.pendingMoveNotice = null;
                window.completionTarget = null;
                window.confirmNotificationUndo = false;
                spoken = "start";
                window.announce(window.progressMessage("start", 0, report.total, 0, ""), false);
            } else if (spoken.length) {
                window.sleepPausedCopy = false;
                spoken = "";
                const completed = report.phase === 3;
                const message = completed ? window.progressMessage("done", report.processed,
                                                                   report.total, report.failed,
                                                                   report.error) :
                                            copyDialog.phaseText;
                window.announce(message, report.phase === 5 || report.failed > 0);
            }
        }
        function onSnapshotChanged() {
            Qt.callLater(window.publishDesktopProgress);
            if (!window.verboseProgress || !spoken.length || !copyDialog.reportJob.busy)
                return;
            const report = copyDialog.report;
            const stage = window.progressMilestone(report.processed, report.total);
            if (report.phase === 2 && stage.length && stage !== spoken) {
                spoken = stage;
                window.announce(window.progressMessage(stage, report.processed, report.total, 0, ""),
                                false);
            }
        }
    }
    /// Advance the announcement to the state of the real paste job (REQ-A11Y-025). The
    /// job reports its snapshot on every file; the milestone only moves at a boundary, so
    /// a long copy cannot produce one message per file (REQ-A11Y-027).
    function publishProgress() {
        const report = pasteReport || ({
                                           processed: 0,
                                           total: 0,
                                           failed: 0,
                                           error: ""
                                       });
        const busy = pasteJob.busy;
        if (busy) {
            if (announcedPasteStage === "" || announcedPasteStage === "done")
                announceProgress("start", report.processed || 0, report.total || 0, report.failed
                                 || 0, "");
            else {
                const stage = progressMilestone(report.processed || 0, report.total || 0);
                if (stage.length)
                    announceProgress(stage, report.processed || 0, report.total || 0, report.failed
                                     || 0, "");
            }
            return;
        }
        if (announcedPasteStage !== "" && announcedPasteStage !== "done")
            announceProgress("done", report.processed || 0, report.total || 0, report.failed || 0,
                             report.error || "");
    }
    Connections {
        target: pasteJob
        function onSnapshotChanged() {
            window.publishProgress();
            Qt.callLater(window.publishDesktopProgress);
        }
        function onBusyChanged() {
            window.publishProgress();
            Qt.callLater(window.publishDesktopProgress);
            if (!pasteJob.busy)
                batchRenameModel.restoreUndo();
        }
    }
    /// An error is Assertive and is spoken even when the same text was already spoken as
    /// progress (REQ-A11Y-026): it interrupts instead of queueing behind it.
    function announceError(message) {
        if (!message || !message.length)
            return;
        announcement = "";
        lastProgressAnnouncement = "";
        announce(message, true);
    }
    Connections {
        target: folder
        function onErrorChanged() {
            window.announceError(folder.error);
        }
    }
    Connections {
        target: folder
        function onClipboardErrorChanged() {
            window.announceError(folder.clipboardError);
        }
    }
    Connections {
        target: activation
        function onPreparationErrorChanged() {
            window.announceError(activation.preparationError);
        }
        function onPortalErrorChanged() {
            window.announceError(activation.portalError);
        }
    }
    /// Every modal is spoken by its own name as it opens (REQ-A11Y-016, spec 21 §3.2):
    /// a dialog at Polite, a conflict at Assertive. The focus move belongs to the dialog.
    function announceOpened(name, assertive) {
        if (name && name.length)
            announce(name, assertive === true);
    }
    Connections {
        target: properties
        function onOpened() {
            window.announceOpened(properties.accessibleName, false);
        }
    }
    Connections {
        target: properties.annotationDialog
        function onOpened() {
            window.announceOpened(properties.annotationDialog.accessibleName, false);
        }
    }
    Connections {
        target: properties.aclDialog
        function onOpened() {
            window.announceOpened(properties.aclDialog.accessibleName, false);
        }
    }
    Connections {
        target: riskDialog
        function onOpened() {
            window.announceOpened(riskDialog.accessibleName, true);
        }
    }
    Connections {
        target: permanentDelete
        function onOpened() {
            window.announceOpened(permanentDelete.accessibleName, false);
        }
    }
    Connections {
        target: recoveryDialog
        function onOpened() {
            window.announceOpened(recoveryDialog.accessibleName, false);
        }
    }
    Connections {
        target: copyDialog
        function onOpened() {
            window.announceOpened(copyDialog.accessibleName, false);
        }
    }
    Connections {
        target: copyReport
        function onOpened() {
            window.announceOpened(copyReport.accessibleName, false);
        }
    }
    Connections {
        target: moveDialog
        function onOpened() {
            window.announceOpened(moveDialog.accessibleName, false);
        }
    }
    Connections {
        target: trashPanel
        function onOpened() {
            window.announceOpened(trashPanel.accessibleName, false);
        }
    }
    Connections {
        target: quickView
        function onOpened() {
            window.announceOpened(quickView.accessibleName, false);
        }
    }
    /// The one live region of the window. `announce()` hands it the text; the element is
    /// also the native recorder the application installs as `window.extension`, which
    /// publishes each message to assistive technology and keeps what it published.
    AnnounceBridge {
        id: announceBridge
        objectName: "announceBridge"
        visible: false
        width: 0
        height: 0
    }
    /// Drives the real milestone rules with numbers a tiny fixture cannot produce: a
    /// 1200-entry job reporting every entry, then a job that fails at the end.
    Item {
        id: a11yProgress
        objectName: "a11yProgress"
        visible: false
        property bool finished: false
        signal stepChanged
        function a11yRun() {
            finished = false;
            const total = 1200;
            window.announcedPasteStage = "";
            // A job starts: exactly one start message.
            window.announceProgress("start", 0, total, 0, "");
            for (let processed = 1; processed <= total; ++processed) {
                const stage = window.progressMilestone(processed, total);
                if (stage.length)
                    window.announceProgress(stage, processed, total, 0, "");
            }
            window.announceProgress("done", total, total, 0, "");
            // A second job that fails: its completion is Assertive and says so (REQ-A11Y-026).
            window.announcedPasteStage = "";
            window.announceProgress("start", 0, 2, 0, "");
            window.announceProgress("done", 1, 2, 1, qsTr("The destination is full."));
            stepChanged();
            finished = true;
        }
    }
    /// The window's error channel, as a dialog failure would use it: the text is
    /// translated here and announced Assertive, and reported back for the probe.
    Item {
        id: a11yFailure
        objectName: "a11yFailure"
        visible: false
        property bool finished: false
        property string spoken: ""
        signal stepChanged
        function a11yRun() {
            finished = false;
            spoken = qsTr("The selected entry could not be deleted permanently.");
            window.announceError(spoken);
            stepChanged();
            finished = true;
        }
    }
    property bool pendingCopyReport: false
    property string pendingReportDirectory: ""
    property var pendingReportView: null
    // Replace the route and its payload together. A late action must never
    // operate on the next receipt in the shared undo stack.
    function refreshPublishedFolder(directory) {
        primaryFolder.refreshDirectory(directory);
        if (view.activeDirectoryModel !== primaryFolder)
            view.activeDirectoryModel.refreshDirectory(directory);
        if (secondaryLoader.item)
            secondaryLoader.item.fileView.activeDirectoryModel.refreshDirectory(directory);
    }
    property var completionTarget: null
    property var pendingMoveNotice: null
    function moveCommitted(directory, receipt) {
        // The journal lookup is asynchronous. Never offer one last-file undo
        // as if it could reverse a whole multi-file transfer.
        pendingMoveNotice = {
            folder: directory,
            receipt: receipt,
            moved: true
        };
        if (!receipt)
            publishMoveNotice();
    }
    function publishMoveNotice() {
        const route = pendingMoveNotice;
        if (!route)
            return;
        pendingMoveNotice = null;
        const reversible = route.receipt.length > 0 && batchRenameModel.moveUndo
              && batchRenameModel.canUndo && batchRenameModel.undoReceipt() === route.receipt;
        window.completionTarget = route;
        desktopProgress.complete(window.title, qsTr("File operations"), qsTr("Open folder"),
                                 qsTranslate("ExtractionPanel", "Undo"), reversible);
    }
    property bool confirmNotificationUndo: false
    Connections {
        target: batchUndoBar
        function onCompletionNotice() {
            const folder = batchRenameDialog.sourceFolder;
            window.pendingMoveNotice = null;
            window.completionTarget = {
                folder: folder,
                receipt: batchRenameModel.undoReceipt()
            };
            desktopProgress.complete(window.title, qsTr("File operations"), qsTr("Open folder"),
                                     qsTranslate("ExtractionPanel", "Undo"),
                                     batchRenameModel.canUndo);
        }
    }
    Connections {
        target: desktopProgress
        function onCompletionAction(undo) {
            const job = copyDialog.reportJob;
            const route = window.completionTarget;
            window.completionTarget = null;
            if (!route || (!route.folder && !route.extractionOp && !route.review) || job.busy
                    || batchRenameModel.busy || window.nonTrashModalOpen || placesDrawer.visible
                    || window.activeFileView.contextMenuShowing)
                return;
            if (route.review) {
                if (undo || window.otherModalOpen || pasteJob.busy || !trashErrorBanner.visible
                        || trashErrorBanner.reviewOp !== route.review)
                    return;
                activation.presentDesktopRequest(window, "");
                recoveryDialog.openReview(route.review);
                return;
            }
            if (route.tar) {
                if (undo || window.otherModalOpen || tarDialog.running || pasteJob.busy)
                    return;
                activation.presentDesktopRequest(window, "");
                window.activeFileView.navigateTo(route.folder);
                return;
            }
            if (route.archive) {
                if (window.otherModalOpen || pasteJob.busy || extraction.running)
                    return;
                if (undo)
                    extraction.undo(route.extractionOp);
                else if (route.folder && extraction.report.folder === route.folder) {
                    activation.presentDesktopRequest(window, "");
                    window.activeFileView.navigateTo(route.folder);
                }
                return;
            }
            if (route.restored) {
                if (undo || trashModel.busy || trashPanel.confirming || copyDialog.visible
                        || copyReport.visible || batchRenameDialog.visible || pasteJob.busy)
                    return;
                if (trashPanel.visible)
                    trashPanel.close();
                activation.presentDesktopRequest(window, "");
                window.activeFileView.navigateTo(route.folder);
                return;
            }
            if (trashPanel.visible)
                return;
            const target = route.folder;
            const rename = route.receipt !== undefined;
            if (route.moved) {
                if (copyDialog.visible || copyReport.visible || batchRenameDialog.visible
                        || pasteJob.busy)
                    return;
                if (undo) {
                    if (route.receipt && batchRenameModel.moveUndo && batchRenameModel.undoReceipt(
                                ) === route.receipt)
                        batchUndoBar.undo();
                } else
                    window.activeFileView.navigateTo(target);
                return;
            }
            if (rename) {
                if (copyDialog.visible || copyReport.visible || !route.receipt
                        || batchRenameModel.undoReceipt() !== route.receipt || (
                            batchRenameDialog.visible && batchRenameDialog.report.outcome
                            !== "applied"))
                    return;
            } else if (batchRenameDialog.visible)
                return;
            activation.presentDesktopRequest(window, "");
            if (rename) {
                if (batchRenameDialog.visible)
                    batchRenameDialog.close();
                if (undo) {
                    if (batchRenameModel.canUndo && batchRenameModel.undoReceipt()
                            === route.receipt)
                        batchRenameModel.undo();
                } else
                    window.activeFileView.navigateTo(target);
                return;
            }
            if (undo) {
                if (!job.canUndo)
                    return;
                if (copyReport.visible) {
                    copyReport.showResults = false;
                    copyReport.undoArmed = true;
                } else {
                    window.confirmNotificationUndo = true;
                    if (copyDialog.visible) {
                        window.pendingCopyReport = true;
                        copyDialog.close();
                    } else
                        copyReport.open();
                }
            } else {
                if (copyDialog.visible)
                    copyDialog.close();
                if (copyReport.visible)
                    copyReport.close();
                Qt.callLater(() => window.activeFileView.navigateTo(target));
            }
        }
    }
    function openPendingCopyReport() {
        if (pendingCopyReport) {
            pendingCopyReport = false;
            Qt.callLater(() => copyReport.open());
        }
    }
    function openPendingReportDirectory() {
        if (pendingReportDirectory.length) {
            const uri = pendingReportDirectory;
            pendingReportDirectory = "";
            const owner = pendingReportView;
            pendingReportView = null;
            Qt.callLater(() => {
                if (owner)
                    owner.navigateTo(uri);
            });
        }
    }
    RecoveryDialog {
        id: recoveryDialog
        pathResolver: primaryFolder
        onSourceRestored: operationId => {
            if (operationId.length && trashErrorBanner.reviewOp === operationId)
                trashErrorBanner.visible = false;
        }
        onAboutToShow: {
            returnFocusItem = window.activeFileView;
            trashErrorBanner.retireReviewNotice();
        }
        returnFocusItem: window.activeFileView
        hasCopyReport: copyDialog.reportJob.hasReport
        restoringCopyReport: copyDialog.reportJob.restoringReport
        canLoadCopyReport: !copyDialog.reportJob.busy && !copyDialog.reportJob.savingReport
        copyReportLoadStatus: copyDialog.reportJob.reportStatus
        copyReportLoadError: copyDialog.reportJob.reportError
        onLoadCopyReportRequested: copyDialog.reportJob.loadSavedReport()
        onCopyReportRequested: {
            window.pendingCopyReport = true;
            recoveryDialog.close();
        }
        onShowDirectory: directory => {
            window.pendingReportDirectory = directory;
            window.pendingReportView = returnFocusItem;
            recoveryDialog.close();
        }
        onClosed: {
            window.openPendingReportDirectory();
            window.openPendingCopyReport();
        }
    }
    CopyReportDialog {
        id: copyReport
        onOpened: {
            if (window.confirmNotificationUndo && copyJob.canUndo)
                undoArmed = true;
            window.confirmNotificationUndo = false;
        }
        onAboutToShow: returnFocusItem = window.activeFileView
        copyJob: copyDialog.reportJob
        returnFocusItem: window.activeFileView
        onShowDirectory: directory => {
            window.pendingReportDirectory = directory;
            window.pendingReportView = returnFocusItem;
            copyReport.close();
        }
        onClosed: window.openPendingReportDirectory()
    }
    PropertyColumnDialog {
        id: propertyChooser
        objectName: "propertyChooser"
        pane: window.activeFileView
        onOpened: window.announceOpened(accessibleName, false)
    }
    PropertiesDialog {
        id: properties
        returnFocusItem: window.activeFileView
    }
    TrashModel {
        id: trashModel
        objectName: "trashModel"
        onRestored: folder => {
            window.completionTarget = {
                folder: folder,
                restored: true
            };
            desktopProgress.complete(window.title, qsTr("Restored from trash"), qsTr("Open folder"),
                                     "", false);
        }
        onBusyChanged: if (!busy)
                           batchRenameModel.restoreUndo()
    }
    QuickView {
        id: quickView
        onOpenRequested: (uri, name) => window.activateUri(
                                            window.activeFileView.activeDirectoryModel, uri, name,
                                            false, true)
        onClosed: window.finishPreviewTab()
        onAboutToShow: returnFocusItem = window.activeFileView
        returnFocusItem: window.activeFileView
    }
    MoveDialog {
        id: moveDialog
        property var ownerModel: null
        returnFocusItem: window.activeFileView
        onMoveRequested: (directory, sources) => {
            if (ownerModel)
                ownerModel.moveSourcesTo(sources, directory);
            else
                trashErrorBanner.show(qsTr(
                                          "The selection could not be captured. Select the files again."));
        }
    }
    TrashPanel {
        id: trashPanel
        onAboutToShow: returnFocusItem = window.activeFileView
        returnFocusItem: window.activeFileView
        onOpenOriginal: original => {
            if (returnFocusItem)
                returnFocusItem.navigateTo(original);
        }
    }
    Dialog {
        id: tarDialog
        objectName: "tarDialog"
        property var owner: null
        property string sources: ""
        property string filename: ""
        property bool running: false
        property string notice: ""
        function dismissNotice() {
            notice = "";
            if (window.completionTarget?.tar) {
                window.completionTarget = null;
                desktopProgress.invalidateCompletion();
            }
        }
        function prepare() {
            if (running || !window.folder)
                return;
            dismissNotice();
            const snapshot = window.activeFileView.selectionSourcesJson();
            const names = JSON.parse(window.folder.sourceNamesJson(snapshot) || "[]");
            if (!names.length) {
                notice = qsTr("Select local files in one folder.");
                return;
            }
            owner = window.folder;
            sources = snapshot;
            filename = names[0] + ".tar";
            open();
        }
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(520, parent ? parent.width - Theme.space2XL : 520)
        modal: true
        focus: true
        padding: Theme.space2XL
        onOpened: tarCancel.forceActiveFocus()
        onClosed: window.activeFileView.forceActiveFocus()
        onAccepted: {
            running = !!owner && owner.createTar(sources);
            notice = running ? qsTr("Creating TAR…") : qsTr("Select local files in one folder.");
        }
        background: Rectangle {
            radius: Theme.blobLargeRadius
            color: Theme.surfaceContainerHigh
        }
        contentItem: ColumnLayout {
            objectName: "tarOptions"
            spacing: Theme.spaceM
            Label {
                Layout.fillWidth: true
                text: qsTr("Create TAR archive")
                color: Theme.mOnSurface
                font.pixelSize: Theme.fontLarge
                wrapMode: Text.Wrap
            }
            Label {
                Layout.fillWidth: true
                text: tarDialog.filename
                textFormat: Text.PlainText
                color: Theme.primary
                wrapMode: Text.WrapAnywhere
                maximumLineCount: 2
                elide: Text.ElideMiddle
            }
            Label {
                Layout.fillWidth: true
                text: qsTr("Regular files and empty folders only. Existing files are kept.")
                wrapMode: Text.Wrap
                color: Theme.onSurfaceVariant
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                ToolbarButton {
                    id: tarCancel
                    objectName: "tarCancel"
                    text: qsTr("Cancel")
                    onClicked: tarDialog.reject()
                }
                ToolbarButton {
                    objectName: "tarConfirm"
                    text: qsTr("Create")
                    symbol: "check"
                    onClicked: tarDialog.accept()
                }
            }
        }
        Connections {
            target: tarDialog.owner
            function onTarFinished(status, folder) {
                tarDialog.running = false;
                tarDialog.notice = status === 0 ? qsTr("TAR archive created.") : status === 2 ? qsTr(
                                                                                                    "Archive or temporary file already exists.") :
                                                                                                status
                                                                                                === 3 ? qsTr(
                                                                                                            "Archive creation cancelled.") :
                                                                                                        qsTr("Could not confirm archive creation. Check the selection and destination.");
                if (status === 0 && folder) {
                    window.refreshPublishedFolder(folder);
                    window.completionTarget = {
                        tar: true,
                        folder: folder
                    };
                    desktopProgress.complete(window.title, tarDialog.notice, qsTr("Open folder"), "",
                                             false);
                }
            }
        }
    }
    PermanentDeleteDialog {
        id: permanentDelete
        property var ownerModel: null
        property bool treeSources: false
        returnFocusItem: window.activeFileView
        onConfirmed: sources => {
            if (ownerModel) {
                if (treeSources)
                    ownerModel.deleteTreeSourcesPermanently(sources);
                else
                    ownerModel.deleteSourcesPermanently(sources);
            } else
                trashErrorBanner.show(qsTr(
                                          "The selection could not be captured. Select the files again."));
        }
    }
    CopyDialog {
        id: copyDialog
        onMoveDecision: proceed => pasteJob.resolveMove(proceed)
        returnFocusItem: window.activeFileView
        onEntriesPublished: (directory, sources) => {
            window.activeFileView.stagePublished(directory, sources);
            if (report.phase === 3 && !report.failed) {
                window.pendingMoveNotice = null;
                window.completionTarget = {
                    folder: directory
                };
                desktopProgress.complete(window.title, creatingLinks ? qsTr(
                                                                           "Link creation complete") :
                                                                       qsTr("Copy complete"), qsTr(
                                             "Open folder"), qsTranslate("ExtractionPanel", "Undo"),
                                         reportJob.canUndo);
            }
        }
        onDirectoryChanged: directory => window.refreshPublishedFolder(directory)
        onReportRequested: {
            window.pendingCopyReport = true;
            copyDialog.close();
        }
        onClosed: window.openPendingCopyReport()
    }
    property var draggingUris: null
    property string dragSnapshot: ""
    function offerDownload(url) {
        if (window.anyModalOpen)
            return;
        downloadOffer.webUrl = url;
        window.announceOpened(qsTr("Download in browser"), false);
    }
    property var dropReceiver: null
    function inspectDrop(receiver, uri) {
        dropReceiver = receiver;
        pasteJob.inspectDrop(uri, receiver ? receiver.offered : "", dragSnapshot);
    }
    function importPortal(key, uri, snapshot) {
        if (!dropSlotFree || dropQueue.length)
            return false;
        if (placesDrawer.visible)
            placesDrawer.close();
        copyDialog.returnFocusItem = activeFileView;
        return copyDialog.startPortal(key, uri, snapshot);
    }
    function commitDrop(owner, sources, uri, row, identity, mode, capture, observed) {
        if (placesDrawer.visible)
            placesDrawer.close();
        if (dropQueue.length >= 8 || !capture)
            return;
        const request = ++dropSerial;
        lastDropGate = ({
                            explicit: true,
                            sourceBytes: sources.length,
                            destination: uri,
                            mode
                        });
        dropQueue = dropQueue.concat([
                                         {
                                             request,
                                             uri,
                                             mode,
                                             capture,
                                             frozen: null
                                         }
                                     ]);
        if (observed) {
            dropQueue[dropQueue.length - 1].frozen = observed;
            Qt.callLater(drainDrops);
        } else
            pasteJob.freezeDrop(request, sources);
    }
    property int dropSerial: 0
    property var dropQueue: []
    readonly property bool dropSlotFree: pasteJobsIdle && !pasteJob.prepared && !pasteView &&
                                         !anyModalOpen
    onDropSlotFreeChanged: if (dropSlotFree)
                               Qt.callLater(drainDrops)
    function drainDrops() {
        if (!dropSlotFree || !dropQueue.length)
            return;
        const head = dropQueue[0];
        if (head.frozen === null)
            return;
        dropQueue = dropQueue.slice(1);
        if (!head.frozen) {
            trashErrorBanner.show(qsTr("The destination is unavailable."));
            Qt.callLater(drainDrops);
            return;
        }
        if (head.mode === "trash") {
            if (head.model && !head.model.busy && !head.model.trashing)
                head.model.trashTreeSources(head.frozen);
            else
                trashErrorBanner.show(qsTr("The destination is unavailable."));
            Qt.callLater(drainDrops);
            return;
        }
        pasteCutReceipt = "";
        pasteMode = head.mode;
        copyDialog.returnFocusItem = activeFileView;
        pasteJob.beginDrop(head.uri, head.capture, head.frozen, head.mode === "move");
    }
    property var pendingTransfer: null
    property var lastDropGate: ({})
    function beginTransfer(owner, sources, destination, row, identity) {

        // A drop already carries its validated URI snapshot; it must not wait for the
        // clipboard reader, which may concurrently be reading an unrelated clipboard.
        const explicit = typeof sources === "string" && sources.length > 2;
        lastDropGate = ({
                            explicit: explicit,
                            canPasteFiles: canPasteFiles,
                            transferJobsIdle: transferJobsIdle,
                            pasteBusy: pasteJob.busy,
                            clipboardBusy: fileClipboardReader.busy,
                            modal: window.anyModalOpen,
                            prepared: pasteJob.prepared,
                            sourceBytes: typeof sources === "string" ? sources.length : 0,
                            destination: destination
                        });
        if (!(explicit ? (transferJobsIdle && !window.otherModalOpen) : canPasteFiles) || !owner ||
                !destination || owner.newFolderEditing)
            return;
        // Drop data is already complete. Cancel a previously prepared clipboard paste,
        // whose target belongs to the old location, before beginning this destination.
        if (explicit && pasteJob.prepared)
            pasteJob.cancel();
        pasteMode = "";
        pasteCutReceipt = "";
        pasteView = owner;
        pasteLocation = owner.activeLocation;
        copyDialog.returnFocusItem = owner;
        trashErrorBanner.visible = false;
        owner.closeContextMenus();
        pendingTransfer = {
            sources,
            destination,
            row,
            identity,
            model: owner.activeDirectoryModel
        };
        pasteJob.begin(destination);
    }
    property string pasteCutReceipt: ""
    property var pasteView: null
    property string pasteLocation: ""
    readonly property bool transferJobsIdle: !pasteJob.busy && !copyDialog.reportJob.busy
    readonly property bool pasteJobsIdle: transferJobsIdle && !fileClipboardReader.busy
    readonly property bool canPasteFiles: pasteJobsIdle && !window.anyModalOpen
    readonly property var pasteReport: pasteJob.snapshot.length ? JSON.parse(pasteJob.snapshot) : ({
                                                                                                       processed:
                                                                                                       0,
                                                                                                       total: 0,
                                                                                                       error: "",
                                                                                                       rows: []
                                                                                                   })
    function cancelPasteRead() {
        if (!pasteView)
            return;
        pasteView = null;
        pendingTransfer = null;
        fileClipboardReader.cancel();
        pasteJob.cancel();
    }
    property string pasteMode: ""
    function pasteFiles(sourceView, mode) {
        if (!pasteJob.busy)
            pendingTransfer = null;
        if (!canPasteFiles || !sourceView || sourceView.newFolderEditing)
            return;
        const model = sourceView.activeDirectoryModel;
        if (!model || model.busy || model.trashing)
            return;
        sourceView.closeContextMenus();
        pasteCutReceipt = "";
        pasteMode = mode || "";
        pasteView = sourceView;
        copyDialog.returnFocusItem = sourceView;
        pasteLocation = sourceView.activeLocation;
        trashErrorBanner.visible = false;
        pasteJob.begin(model.canonicalLocation(pasteLocation));
    }
    PasteJob {
        id: pasteJob
        objectName: "pasteJob"
        onDropFrozen: (request, frozen) => {
            const item = window.dropQueue.find(entry => entry.request === request);
            if (item) {
                item.frozen = frozen;
                Qt.callLater(window.drainDrops);
            }
        }
        onDropChecked: (uri, capture, readOnly, sources, same) => {
            if (window.dropReceiver)
                window.dropReceiver.checked(uri, capture, readOnly, sources, same);
        }
        onPreparedForRead: {
            if (!window.pasteView || window.pasteView.activeLocation !== window.pasteLocation) {
                window.cancelPasteRead();
                return;
            }
            if (window.pendingTransfer) {
                const request = window.pendingTransfer;
                const model = request.model;
                if (!model || model !== window.pasteView.activeDirectoryModel || model.busy || (
                            request.row >= 0 && (model.rowIdentity(request.row)
                                                 !== request.identity || model.rowUri(request.row)
                                                 !== request.destination))) {
                    window.cancelPasteRead();
                    trashErrorBanner.show(qsTr("The destination is unavailable."));
                    return;
                }
                window.pendingTransfer = null;
                if (request.sources) {
                    window.pasteView = null;
                    pasteJob.accept(request.sources, window.pasteMode === "move");
                    return;
                }
            }
            if (!fileClipboardReader.read() && window.pasteView) {
                // A synchronous failed() already cleared pasteView and showed the
                // specific reason (for example no Wayland display or missing focus);
                // only an unannounced refusal such as a busy channel needs this fallback.
                window.cancelPasteRead();
                trashErrorBanner.show(qsTr("Could not read the clipboard. Try again."));
            }
        }
        onSnapshotChanged: {
            if (window.pendingTransfer && snapshot.length && window.pasteReport.error) {
                window.pendingTransfer = null;
                window.pasteView = null;
            }
        }
        onMoveCommitted: (directory, receipt) => window.moveCommitted(directory, receipt)
        onCutCompleted: {
            fileClipboardReader.consumeCutReceipt(window.pasteCutReceipt);
            window.pasteCutReceipt = "";
        }
        onMoveConflicts: (sources, target) => {
            if (copyDialog.visible || copyDialog.reportJob.busy)
                pasteJob.resolveMove(false);
            else
                copyDialog.confirmMove(sources, target);
        }
        onCopyReady: (sources, target, targetSnapshot) => {
            if (!copyDialog.startPaste(sources, target, targetSnapshot, window.pasteMode
                                       === "link"))
                trashErrorBanner.show(qsTr("Another copy operation is already running."));
        }
        onEntriesPublished: (directory, sources) => window.activeFileView.stagePublished(directory,
                                                                                         sources)
        onDirectoryChanged: directory => window.refreshPublishedFolder(directory)
    }
    Connections {
        target: fileClipboardReader
        function onPortalReady(key) {
            if (!window.pasteView)
                return;
            if (window.pasteView.activeLocation !== window.pasteLocation || window.pasteView
                    !== window.activeFileView || window.anyModalOpen) {
                window.cancelPasteRead();
                return;
            }
            if (window.pasteMode && window.pasteMode !== "copy") {
                window.cancelPasteRead();
                trashErrorBanner.show(qsTr("External documents can only be copied."));
                return;
            }
            const capture = pasteJob.takePortalTarget();
            window.pasteCutReceipt = "";
            window.pasteView = null;
            const target = capture ? JSON.parse(capture)[0].uri : "";
            if (!target || !copyDialog.startPortal(key, target, capture))
                trashErrorBanner.show(qsTr("The destination is unavailable."));
        }
        function onReady(uris, cut) {
            if (!window.pasteView)
                return;
            if (window.pasteView.activeLocation !== window.pasteLocation) {
                window.cancelPasteRead();
                return;
            }
            const moving = window.pasteMode ? window.pasteMode === "move" : cut;
            window.pasteCutReceipt = moving && cut ? fileClipboardReader.lastReadReceipt : "";
            window.pasteView = null;
            pasteJob.accept(JSON.stringify(uris), moving);
        }
        function onFailed(error) {
            if (!window.pasteView)
                return;
            window.cancelPasteRead();
            trashErrorBanner.show(error);
        }
    }
    Connections {
        target: window.pasteView
        function onActiveLocationChanged() {
            window.cancelPasteRead();
        }
        function onModeChanged() {
            window.cancelPasteRead();
        }
        function onDisposing() {
            window.cancelPasteRead();
        }
        function onActiveDirectoryModelChanged() {
            window.cancelPasteRead();
        }
    }
    onClosing: {
        persistGeometry();
        fileClipboardReader.cancel();
        pasteJob.cancel();
    }
    function touchDirectoryWatchers() {
        if (view)
            view.touchDirectoryWatchers();
        if (secondaryLoader.item)
            secondaryLoader.item.fileView.touchDirectoryWatchers();
        if (copyDialog && copyDialog.visible)
            copyDialog.touchDirectoryWatchers();
    }
    function syncWatchActivity() {
        const state = !window.visible || window.visibility === Window.Minimized ? 2 : window.active
                                                                                  ? 0 : 1;
        if (view) {
            const primaryState = splitOpen || !secondaryActive ? state : 2;
            view.directoryModel.setWatchActivity(primaryState);
            view.setWatchActivity(primaryState);
        }
        if (secondaryLoader.item) {
            const secondaryState = splitOpen || secondaryActive ? state : 2;
            secondaryLoader.item.fileView.directoryModel.setWatchActivity(secondaryState);
            secondaryLoader.item.fileView.setWatchActivity(secondaryState);
        }
        if (copyDialog)
            copyDialog.setWatchActivity(state);
    }
    onSplitOpenChanged: {
        ++splitFocusGeneration;
        if (splitOpen && !secondaryCreated) {
            if (!secondaryLocation.length)
                secondaryLocation = activeFileView.activeLocation;
            secondaryCreated = true;
        }
        syncWatchActivity();
        saveSplit();
    }
    onSecondaryActiveChanged: syncWatchActivity()
    function saveSplit() {
        if (!splitOpen) {
            folder.rememberSplit("");
            return;
        }
        if (restoringSplit || !secondaryLoader.item)
            return;
        const secondary = secondaryLoader.item.fileView;
        const model = secondary.activeDirectoryModel;
        if (!model || model.busy || model.error.length || !secondary.activeLocation.length)
            return;
        const location = model.canonicalLocation(secondary.activeLocation);
        if (location.length && location === model.canonicalLocation(model.location))
            folder.rememberSplit(location);
    }
    onActiveChanged: syncWatchActivity()
    onVisibilityChanged: {
        syncWatchActivity();
        if (geometryReady)
            Qt.callLater(trackGeometry);
    }
    Component.onCompleted: {
        Format.observeDragWindow(window);
        if (savedWindow) {
            const available = Format.availableSize(window);
            normalWidth = Math.max(minimumWidth, Math.min(savedWindow.width, available.width > 0
                                                          ? available.width : 1100));
            normalHeight = Math.max(minimumHeight, Math.min(savedWindow.height, available.height
                                                            > 0 ? available.height : 760));
            width = normalWidth;
            height = normalHeight;
            normalMaximized = savedWindow.maximized;
        }
        if (normalMaximized)
            showMaximized();
        else
            show();
        geometryReady = true;
    }
    property bool initialFramePresented: false
    Connections {
        target: window
        enabled: !window.initialFramePresented
        function onFrameSwapped() {
            if (window.initialFramePresented)
                return;
            window.initialFramePresented = true;
            // Defer observers and journal access until the swap signal has
            // finished dispatching, including on the single-threaded renderer.
            Qt.callLater(window.startObservers);
            window.startInitialViews();
        }
    }
    function startObservers() {
        primaryFolder.afterFirstFrame();
        placesModel.initialize();
        batchRenameModel.restoreUndo();
    }
    function startInitialViews() {
        const saved = !primaryFolder.busy && !primaryFolder.location.length ? JSON.parse(
                                                                                  primaryFolder.savedTabs(
                                                                                      ) || "null") :
                                                                              null;
        if (saved) {
            tabLocations = saved[1];
            activeTab = saved[0];
            if (saved[2])
                saved[2].forEach((item, index) => {
                    if (item)
                        trail(index).layout = {
                            mode: item[0],
                            zoom: item[1]
                        };
                });
        }
        primaryFolder.startInitialListing();
        const initial = saved && jumpLists[activeTab]?.layout;
        if (initial)
            startupTabView = {
                index: activeTab,
                uri: saved[1][activeTab],
                mode: initial.mode,
                zoom: initial.zoom
            };
        secondaryLocation = primaryFolder.splitFolder();
        if (secondaryLocation.length) {
            restoringSplit = true;
            splitOpen = true;
        }
        syncWatchActivity();
        if (!saved)
            tabLocations = [primaryFolder.location];
        tabSessionReady = true;
    }
    function operationCounts(total, processed, failed) {
        //: %Ln counts processed entries, %1 skipped entries, %2 failures.
        return qsTr("Processed: %Ln · Not processed: %1 · Failed: %2", "", Number(processed)
                    || 0).arg(Format.number(Math.max(0, total - processed))).arg(Format.number(
                                                                                     failed));

    }
    function showMutationResult(source) {
        if (source.trashing || source.trashTotal < 1)
            return;
        if (source.trashDone > 0)
            batchRenameModel.restoreUndo();
        mutationSummary.text = operationCounts(source.trashTotal, source.trashProcessed,
                                               source.trashProcessed - source.trashDone);
        mutationLifetime.restart();
    }
    Connections {
        target: primaryFolder
        function onMoveCommitted(directory, receipt) {
            window.moveCommitted(directory, receipt);
        }
        function onTrashingChanged() {
            window.showMutationResult(target);
        }
        function onTrashErrorChanged() {
            if (target.trashError.length)
                trashErrorBanner.show(target.trashError, target.reviewOp);
        }
    }
    Connections {
        target: view.activeDirectoryModel !== primaryFolder ? view.activeDirectoryModel : null
        function onMoveCommitted(directory, receipt) {
            window.moveCommitted(directory, receipt);
        }
        function onTrashingChanged() {
            window.showMutationResult(target);
        }
        function onTrashErrorChanged() {
            if (target.trashError.length)
                trashErrorBanner.show(target.trashError, target.reviewOp);
        }
    }
    function showPermanentDelete() {
        showPermanentDeleteFor(activeFileView);
    }
    function showPermanentDeleteFor(sourceView) {
        const folder = sourceView.activeDirectoryModel;
        if (folder.busy || folder.trashing)
            return;
        const sources = sourceView.selectionSourcesJson();
        const namesJson = folder.sourceNamesJson(sources);
        if (!sources.length || sources === "[]" || !namesJson.length) {
            trashErrorBanner.show(qsTr(
                                      "The selection could not be captured. Select the files again."));
            return;
        }
        permanentDelete.ownerModel = folder;
        permanentDelete.treeSources = sourceView.treeActive;
        permanentDelete.returnFocusItem = sourceView;
        permanentDelete.sourcesJson = sources;
        permanentDelete.names = JSON.parse(namesJson);
        permanentDelete.otherLinks = folder.selectionHasOtherLinks(sourceView.treeActive);
        permanentDelete.open();
    }
    function showMoveDialog() {
        showMoveDialogFor(activeFileView);
    }
    function showMoveDialogFor(sourceView) {
        const folder = sourceView.activeDirectoryModel;
        if (!folder.busy && !folder.trashing) {
            const sources = sourceView.selectionSourcesJson();
            if (!sources.length || sources === "[]") {
                trashErrorBanner.show(qsTr(
                                          "The selection could not be captured. Select the files again."));
                return;
            }
            moveDialog.ownerModel = folder;
            moveDialog.returnFocusItem = sourceView;
            moveDialog.sourcesJson = sources;
            moveDialog.startDirectory = folder.canonicalLocation(folder.location);
            moveDialog.open();
        }
    }
    function showCopyDialog() {
        showCopyDialogFor(activeFileView);
    }
    function showCopyDialogFor(sourceView) {
        const folder = sourceView.activeDirectoryModel;
        copyDialog.returnFocusItem = sourceView;
        if (!folder.busy && sourceView.selectionCount > 0) {
            const sources = sourceView.selectionSourcesJson();
            if (sources.length && sources !== "[]")
                copyDialog.showFor(sources, folder.location);
            else
                trashErrorBanner.show(qsTr(
                                          "The selected objects could not be identified. Refresh the folder and try again."));
        }
    }
    function showProperties() {
        properties.returnFocusItem = activeFileView;
        if (activeFileView.treeActive) {
            if (activeFileView.treeCurrentUri.length)
                properties.showFor(activeFileView.treeCurrentUri, activeFileView.treeCurrentName);
            return;
        }
        const uri = folder.rowUri(activeFileView.currentIndex);
        if (uri.length && !folder.busy)
            properties.showFor(uri, folder.rowName(activeFileView.currentIndex));
    }
    readonly property bool focusNavigationAllowed: !activeFileView.newFolderEditing &&
                                                   !window.anyModalOpen && !selectionMenu.visible
                                                   && !viewMenu.chainOpen && !sortMenu.chainOpen &&
                                                   !openMenu.visible &&
                                                   !activeFileView.contextMenuVisible &&
                                                   !activeFileView.typeAheadComposing &&
                                                   !address.inputMethodComposing
    function focusAddress() {
        address.forceActiveFocus(Qt.ShortcutFocusReason);
        address.selectAll();
    }
    function cancelAddressEdit() {
        addressPaste.invalidateScope();
        address.text = Qt.binding(() => folder.location);
        activeFileView.forceActiveFocus(Qt.ShortcutFocusReason);
    }
    function cycleFocus(reverse) {
        const places = widePlaces.navigationItem;
        const regions = [view, splitOpen && secondaryLoader.item ? secondaryLoader.item.fileView :
                                                                   null, widePlaces.visible
                         && places.count > 0 ? places : null, address, filterBar.visible
                         ? filterBar.navigationItem : null].filter(item => item && item.visible
                                                                           && item.enabled);
        if (!regions.length)
            return;
        let index = regions.findIndex(item => item.activeFocus);
        if (index < 0)
            index = reverse ? 0 : -1;
        const next = regions[(index + (reverse ? -1 : 1) + regions.length) % regions.length];
        if (next === address)
            focusAddress();
        else
            next.forceActiveFocus(reverse ? Qt.BacktabFocusReason : Qt.TabFocusReason);
    }
    Connections {
        target: view.activeDirectoryModel
        property string cursorIdentity: ""
        function onSortAboutToApply() {
            cursorIdentity = target.rowIdentity(view.currentIndex);
        }
        function onSortApplied() {
            view.currentIndex = target.rowForIdentity(cursorIdentity);
        }
    }
    function toggleSplit() {
        if (!splitOpen) {
            const previousFocus = window.activeFocusItem;
            const firstOpen = !secondaryCreated;
            splitOpen = true;
            const generation = splitFocusGeneration;
            Qt.callLater(() => {
                // A retained pane does not gain focus over a newer menu/dialog/field.
                if (splitOpen && generation === splitFocusGeneration && secondaryLoader.item
                        && window.focusNavigationAllowed && window.activeFocusItem
                        === previousFocus) {
                    const target = firstOpen ? secondaryLoader.item.fileView : activeFileView;
                    target.forceActiveFocus();
                }
            });
        } else {
            // Keep the actual FileView and projection graph, not a copy of its URI.
            splitOpen = false;
            if (window.focusNavigationAllowed)
                activeFileView.forceActiveFocus();
        }
    }
    property bool spatialMode: shellBridge.spatialStartup()
    function openInNewWindow() {
        if (window.anyModalOpen || folder.busy || folder.creatingDirectory)
            return;
        const source = activeFileView;
        const model = source.activeDirectoryModel;
        if (!model || model.busy || model.refreshing)
            return;
        const row = source.currentIndex;
        const uri = source.treeActive ? source.treeCurrentUri : (row >= 0 && model.isDirectoryRow(
                                                                     row) ? model.rowUri(row) :
                                                                            source.activeLocation);
        if (uri.length)
            shellBridge.openNewWindow(uri);
    }
    function openInOtherPane() {
        if (window.anyModalOpen || folder.busy || folder.creatingDirectory)
            return;
        const source = activeFileView;
        const model = source.activeDirectoryModel;
        if (!model || model.busy || model.refreshing)
            return;
        const row = source.currentIndex;
        const uri = source.treeActive ? source.treeCurrentUri : model.rowUri(row);
        if (!uri.length)
            return;
        const location = source.treeActive || model.isDirectoryRow(row) ? uri :
                                                                          source.activeLocation;
        const open = () => {
            const target = window.otherFileView;
            if (target)
                target.navigateTo(location);
        };
        if (!splitOpen) {
            toggleSplit();
            Qt.callLater(open);
        } else
            open();
    }
    /// Freeze visible sources before opening the existing copy destination picker.
    function sendToOtherPanel() {
        if (!splitOpen || !secondaryLoader.item || window.anyModalOpen)
            return;
        const sourceView = activeFileView;
        const target = otherFileView.activeDirectoryModel;
        if (sourceView.activeDirectoryModel.busy || target.busy || !target.location.length)
            return;
        const sources = sourceView.selectionSourcesJson();
        if (sources.length && sources !== "[]") {
            copyDialog.returnFocusItem = sourceView;
            copyDialog.showFor(sources, target.canonicalLocation(target.location));
        } else if (sourceView.selectionCount > 0) {
            trashErrorBanner.show(qsTr(
                                      "The selected objects could not be identified. Refresh the folder and try again."));
        }
    }
    function toggleHidden() {
        activeFileView.currentIndex = folder.toggleHidden(activeFileView.currentIndex);
        activeFileView.forceActiveFocus();
    }
    property var activationDirectoryModel: null
    property var activationView: null
    function chooseExternal(directory) {
        if (activation.portalBusy || activation.preparing || folder.busy)
            return;
        activation.cancel();
        activationView = activeFileView;
        activationDirectoryModel = activeFileView.activeDirectoryModel;
        activation.chooseExternal(directory, directory ? qsTr("Choose external folder…") : qsTr(
                                                             "Choose external file…"));
    }
    function activateUri(model, uri, name, ask, preferred = false) {
        if (!model || model.busy || !uri.length)
            return;
        activationDirectoryModel = model;
        activationView = view.activeDirectoryModel === model ? view : secondaryLoader.item
                                                               && secondaryLoader.item.fileView.activeDirectoryModel
                                                               === model
                                                               ? secondaryLoader.item.fileView :
                                                                 null;
        riskDialog.returnFocusItem = activationView;
        if (preferred)
            activation.openPreferred(uri, name);
        else
            activation.open(uri, name, ask);
    }
    Connections {
        target: window.activationView
        function onActiveLocationChanged() {
            activation.cancel();
        }
        function onModeChanged() {
            activation.cancel();
        }
        function onDisposing() {
            activation.cancel();
            window.activationDirectoryModel = null;
            window.activationView = null;
        }
    }
    DesktopRouter {
        id: desktop
        objectName: "desktopRouter"
        host: window
        pane: view
        folder: primaryFolder
        details: properties
        banner: trashErrorBanner
        launcher: activation
    }
    FileActivation {
        id: activation
        onExternalSelected: (uri, name, directory) => {
            if (activationView !== activeFileView || activationDirectoryModel
                    !== activeFileView.activeDirectoryModel)
                return;
            if (directory) {
                if (activeFileView.columnsActive)
                    activeFileView.navigateTo(uri);
                else
                    activeFileView.activeDirectoryModel.openDirectory(uri);
            } else
                activation.openExternal(uri, name);
        }
        onPortalUnavailable: fallbackApplication()
        onPortalFinished: response => {
            if (response === 0)
                portalAccepted();
        }
        Component.onCompleted: listenDesktop()
        onDesktopRequested: payload => desktop.acceptRequest(JSON.parse(payload))
        objectName: "fileActivation"
        onApplicationsChanged: {
            if (applications.length)
                appChooser.open();
            else
                appChooser.close();
        }
        onDirectoryResolved: uri => {
            if (window.activationDirectoryModel) {
                if (window.spatialMode) {
                    if (!shellBridge.openSpatialFolder(uri))
                        window.announceError(qsTr("Could not open a new window."));
                } else if (window.activationView && window.activationView.columnsActive)
                    window.activationView.navigateTo(uri);
                else
                    window.activationDirectoryModel.openDirectory(uri);
            }
        }
    }
    Connections {
        target: activation
        function onNeedsChoiceChanged() {
            if (activation.needsChoice)
                riskDialog.open();
            else
                riskDialog.close();
        }
    }
    ApplicationChooser {
        id: appChooser
        launcher: activation
        returnFocusItem: window.activationView
        onOpened: window.announceOpened(title, false)
    }
    RiskDialog {
        id: riskDialog
        fileName: activation.displayName
        onChoose: activation.confirmChoice()
        onDismiss: activation.cancel()
        returnFocusItem: window.activeFileView
    }
    function activateRow(row, ask) {
        activateRowFor(row, ask, activeFileView);
    }
    property bool preparingMember: false
    function activateRowFor(row, ask, sourceView) {
        if (preparingMember)
            return;
        const folder = sourceView.activeDirectoryModel;
        if (sourceView.treeActive) {
            window.activateUri(folder, sourceView.treeCurrentUri, sourceView.treeCurrentName, ask);
            return;
        }
        const uri = folder.rowUri(row);
        if (uri.startsWith("archive://")) {
            if (folder.isDirectoryRow(row))
                sourceView.navigateTo(uri);
            else {
                const name = folder.rowName(row);
                const location = folder.location;
                preparingMember = true;
                Format.prepareExternalMember(uri, local => {
                    window.preparingMember = false;
                    if (!folder || !sourceView || window.activeFileView !== sourceView
                            || sourceView.activeDirectoryModel !== folder || folder.location
                            !== location || folder.busy || window.otherModalOpen || folder.rowUri(
                                row) !== uri)
                        return;
                    if (!local.length)
                        window.announceError(qsTr("Unpack this file before opening it."));
                    else
                        window.activateUri(folder, local, name, true);
                });
            }
            return;
        }
        if (!ask && !folder.isDirectoryRow(row) && /\.hicsquery$/i.test(folder.rowName(row))) {
            searchDialog.showPortable(sourceView, uri);
            return;
        }
        if (!ask && !folder.isDirectoryRow(row) && folder.archiveCandidate(folder.rowName(row))) {
            folder.openPickerArchive(uri, true);
            return;
        }
        window.activateUri(folder, uri, folder.rowName(row), ask);
    }
    // Scene-graph smoke surface for the SDF membrane (HICS_FM_SMOKE_BLOB).
    Loader {
        id: blobFixtureLoader
        active: typeof hicsBlobProbe !== "undefined" && hicsBlobProbe
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.margins: Theme.spaceL
        sourceComponent: BlobMembraneFixture {
            shaderPath: typeof hicsBlobShaders !== "undefined" ? hicsBlobShaders : true
        }
    }
    Connections {
        target: primaryFolder
        function onLocationChanged() {
            if (window.changingLocationTabs)
                return;
            if (window.tabLocations.length === 0)
                window.tabLocations = [primaryFolder.location];
            else if (window.activeTab >= 0 && window.activeTab < window.tabLocations.length
                     && window.tabLocations[window.activeTab] !== primaryFolder.location && (
                         !primaryFolder.canonicalLocation(primaryFolder.location).length
                         || primaryFolder.canonicalLocation(window.tabLocations[window.activeTab])
                         !== primaryFolder.canonicalLocation(primaryFolder.location))) {
                const next = window.tabLocations.slice();
                next[window.activeTab] = primaryFolder.location;
                window.tabLocations = next;
            }
        }
    }
    Connections {
        target: window.selectionStatusModel
        function onLocationChanged() {
            target.refreshVolumeSpace();
        }
        function onBusyChanged() {
            if (!target.busy)
                target.refreshVolumeSpace();
        }
    }
    onSelectionStatusModelChanged: Qt.callLater(() => {
        if (window.selectionStatusModel)
            window.selectionStatusModel.refreshVolumeSpace();
    })
    FolderModel {
        id: primaryFolder
        onThumbnailsBatchChanged: window.thumbnailBatchRevision += 1
        objectName: "folderModel"
        onJournalCheckpointed: (success, cycle, drained) => {
            if (!drained && searchDialog.systemSleeping)
                console.warn("Background workers did not drain before sleep");
            sleepMonitor.checkpointReady(cycle);
            if (!success)
                trashErrorBanner.show(qsTr("Could not save the operation journal before sleep."));
        }
        onBusyChanged: if (!busy && !error.length) {
                           rememberPrimary();
                           Qt.callLater(window.persistTabs);
                           if (window.orthodoxLayout && !window.secondaryCreated)
                               Qt.callLater(window.ensureOrthodoxLayout);
                           refreshVolumeSpace();
                       }
        function startInitialListing() {
            if (busy || location.length)
                return;
            const restored = primaryFolderUri();
            if (restored.length)
                restoreDirectory(restored);
            else if (homeLocation().length)
                goHome();
            else
                openDirectory(rootLocation());
        }
    }
    header: Rectangle {
        enabled: !activeFileView.newFolderEditing
        height: Math.max(Theme.scaled(window.width < 1400 ? 120 : 72), headerGrid.implicitHeight
                         + Theme.medium * 2)
        color: Theme.surfaceContainer
        GridLayout {
            id: headerGrid
            // REQ-UI layout: the action row needs about 780 px for twelve buttons, so two
            // columns only fit once the window leaves room for navigation plus actions.
            // Below that the rows stack; at 1100 px a two-column grid pushed the actions
            // toolbar sixty pixels past the window edge.
            columns: window.width < 1400 ? 1 : 2
            rowSpacing: Theme.small
            columnSpacing: Theme.small
            anchors.fill: parent
            anchors.margins: Theme.medium
            RowLayout {
                objectName: "navigationToolbar"
                Layout.fillWidth: true
                spacing: Theme.small
                ToolbarButton {
                    objectName: "placesButton"
                    text: qsTr("Places")
                    symbol: "folder_special"
                    compact: true
                    checked: window.narrowPlaces ? placesDrawer.visible : window.placesVisible
                    onClicked: registry.dispatch("places")
                }
                ToolbarButton {
                    objectName: "backButton"
                    text: qsTr("Back")
                    symbol: "arrow_back"
                    compact: true
                    enabled: activeFileView.canNavigateBack
                    onClicked: activeFileView.navigateBack()
                }
                ToolbarButton {
                    objectName: "forwardButton"
                    text: qsTr("Forward")
                    symbol: "arrow_forward"
                    compact: true
                    enabled: activeFileView.canNavigateForward
                    onClicked: activeFileView.navigateForward()
                }
                ToolbarButton {
                    objectName: "homeButton"
                    text: qsTr("Home")
                    symbol: "home"
                    compact: true
                    onClicked: activeFileView.navigateHome()
                }
                ToolbarButton {
                    objectName: "upButton"
                    text: qsTr("Up")
                    symbol: "arrow_upward"
                    compact: true
                    onClicked: activeFileView.navigateUp()
                }
                Item {
                    id: pathBar
                    Layout.minimumWidth: Theme.scaled(140)
                    Layout.fillWidth: true
                    implicitHeight: Math.max(address.implicitHeight, editPath.implicitHeight)
                    LayoutMirroring.enabled: false
                    LayoutMirroring.childrenInherit: false
                    readonly property bool editing: address.activeFocus || address.text
                                                    !== folder.location
                    readonly property string location: activeFileView.activeLocation
                    FilenamePastePolicy {
                        id: addressPaste
                        target: address
                        plainText: true
                    }
                    TextField {
                        id: address
                        objectName: "addressField"
                        ContextMenu.menu: TextPasteMenu {
                            editor: address
                            policy: addressPaste
                        }
                        // REQ-I18N-026: a path keeps its left-to-right segment order even in
                        // a mirrored layout, and its text is isolated so a right-to-left
                        // segment cannot reorder the whole string.
                        LayoutMirroring.enabled: false
                        LayoutMirroring.childrenInherit: false
                        horizontalAlignment: TextInput.AlignLeft
                        // REQ-I18N-026: isolate the path so its segments stay in LTR order.
                        anchors.fill: parent
                        opacity: pathBar.editing ? 1 : 0
                        // Middle-button PRIMARY paste must focus and enter editing from
                        // the crumb state; left clicks stay on the overlay MouseArea.
                        activeFocusOnPress: true
                        text: folder.location
                        onActiveFocusChanged: if (!activeFocus && addressPaste)
                                                  addressPaste.invalidateScope()
                        color: Theme.mOnSurface
                        selectionColor: Theme.primaryContainer
                        selectedTextColor: Theme.mOnPrimaryContainer
                        selectByMouse: true
                        onAccepted: {
                            const uri = text.trim();
                            if (new RegExp("^(sftp|smb|davs|dav|ftps?|nfs|s3|mtp|gphoto2|afc|"
                                           + "obex|google-drive|onedrive|owncloud|nextcloud)://",
                                           "i").test(uri)) {
                                window.cancelAddressEdit();
                                storageDialog.showAddress(activeFileView, uri);
                            } else if (activeFileView.navigateTo(text)) {
                                window.cancelAddressEdit();
                            }
                        }
                        Keys.onEscapePressed: event => {
                            window.cancelAddressEdit();
                            event.accepted = true;
                        }
                        background: Rectangle {
                            color: Theme.surfaceContainerHigh
                            radius: Theme.medium
                            border.color: address.activeFocus ? Theme.focusRingColor : Theme.outline
                            border.width: address.activeFocus ? Theme.focusStrokeWidth : 1
                        }
                        Accessible.name: qsTr("Folder path")
                    }
                    Rectangle {
                        anchors.fill: parent
                        visible: !pathBar.editing
                        radius: Theme.radiusLarge
                        color: Theme.surfaceContainerHigh
                        MouseArea {
                            anchors.fill: parent
                            onClicked: window.focusAddress()
                        }
                        ListView {
                            id: crumbs
                            objectName: "addressCrumbs"
                            anchors.left: parent.left
                            anchors.right: editPath.left
                            height: parent.height
                            clip: true
                            orientation: ListView.Horizontal
                            layoutDirection: Qt.RightToLeft
                            boundsBehavior: Flickable.StopAtBounds
                            model: JSON.parse(primaryFolder.crumbLabels(pathBar.location))
                            onModelChanged: positionViewAtBeginning()
                            WheelHandler {
                                target: null
                                onWheel: event => {
                                    const dy = event.pixelDelta.y || event.angleDelta.y / 2;
                                    if (!dy || crumbs.contentWidth <= crumbs.width)
                                        return;
                                    crumbs.contentX = Math.max(crumbs.originX, Math.min(
                                                                   crumbs.originX
                                                                   + crumbs.contentWidth
                                                                   - crumbs.width, crumbs.contentX
                                                                   - dy));
                                    event.accepted = true;
                                }
                            }
                            delegate: Row {
                                id: segment
                                required property int index
                                required property string modelData
                                height: crumbs.height
                                ToolbarButton {
                                    objectName: "crumb-" + segment.index
                                    FileDrop {
                                        objectName: "crumbDrop-" + segment.index
                                        anchors.fill: parent
                                        host: window
                                        ownerView: window.activeFileView
                                        folderUri: segment.index ? primaryFolder.ancestorLocation(
                                                                       pathBar.location,
                                                                       segment.index) :
                                                                   primaryFolder.canonicalLocation(
                                                                       pathBar.location)
                                    }
                                    height: segment.height
                                    width: Math.min(implicitWidth, Math.max(Theme.touchTargetSize,
                                                                            Theme.scaled(40),
                                                                            crumbs.width * 0.6))
                                    text: segment.modelData
                                    checked: segment.index === 0
                                    focusPolicy: Qt.NoFocus
                                    contentItem: Text {
                                        text: segment.modelData
                                        textFormat: Text.PlainText
                                        color: parent.contentColor
                                        font.family: Theme.fontFamily
                                        font.underline: parent.hovered
                                        elide: Text.ElideMiddle
                                        verticalAlignment: Text.AlignVCenter
                                        horizontalAlignment: Text.AlignHCenter
                                    }
                                    onClicked: {
                                        if (segment.index === 0) {
                                            window.focusAddress();
                                            return;
                                        }
                                        const target = primaryFolder.ancestorLocation(
                                                  pathBar.location, segment.index);
                                        if (target.length && activeFileView.navigateTo(target))
                                            activeFileView.forceActiveFocus(Qt.MouseFocusReason);
                                    }
                                }
                                MaterialIcon {
                                    visible: segment.index > 0
                                    anchors.verticalCenter: parent.verticalCenter
                                    symbol: "chevron_right"
                                    color: Theme.mOnSurfaceVariant
                                }
                            }
                        }
                        ToolbarButton {
                            id: editPath
                            objectName: "editAddressButton"
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            focusPolicy: Qt.NoFocus
                            compact: true
                            text: qsTr("Folder path")
                            symbol: "edit"
                            onClicked: window.focusAddress()
                        }
                    }
                }
                ToolbarButton {
                    objectName: "cancelAddressButton"
                    text: qsTr("Discard path input")
                    symbol: "close"
                    compact: true
                    visible: address.text !== folder.location
                    onClicked: window.cancelAddressEdit()
                    Keys.onEscapePressed: event => {
                        window.cancelAddressEdit();
                        event.accepted = true;
                    }
                }
            }
            Flow {
                objectName: "actionToolbar"
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                Layout.alignment: Qt.AlignRight
                Layout.preferredWidth: fullRowWidth
                readonly property real fullRowWidth: {
                    let total = 0;
                    let visibleItems = 0;
                    for (const item of children) {
                        if (!item.visible)
                            continue;
                        total += item.implicitWidth;
                        ++visibleItems;
                    }
                    return total + Math.max(0, visibleItems - 1) * spacing;
                }
                spacing: Theme.small
                ToolbarButton {
                    objectName: "selectionButton"
                    text: qsTr("Selection")
                    symbol: "select_all"
                    compact: true
                    onClicked: selectionMenu.popup()
                    HicsMenu {
                        id: selectionMenu
                        property string pendingPanel: ""
                        function showPanel(panel) {
                            if (panel === "createTar" || panel === "crashReports")
                                registry.dispatch(panel);
                            else if (panel === "keyboardEdit")
                                keyEditor.open();
                            else
                                commandPalette.showFor(window.activeFileView, panel === "help");
                        }
                        function launch(panel) {
                            if (visible) {
                                pendingPanel = panel;
                                close();
                            } else
                                Qt.callLater(() => showPanel(panel));
                        }
                        onClosed: {
                            const panel = pendingPanel;
                            pendingPanel = "";
                            if (panel)
                                Qt.callLater(() => showPanel(panel));
                        }
                        HicsMenuItem {
                            objectName: "commandPaletteAction"
                            text: qsTr("Command palette…")
                            onTriggered: selectionMenu.launch("commands")
                        }
                        HicsMenuItem {
                            objectName: "shortcutHelpAction"
                            text: qsTr("Keyboard shortcuts")
                            onTriggered: selectionMenu.launch("help")
                        }
                        HicsMenuItem {
                            objectName: "editShortcutAction"
                            text: qsTr("Edit shortcuts")
                            onTriggered: selectionMenu.launch("keyboardEdit")
                        }
                        HicsMenuItem {
                            objectName: "showCrashReportsAction"
                            text: qsTr("Show crash reports")
                            onTriggered: selectionMenu.launch("crashReports")
                        }
                        objectName: "selectionMenu"
                        palette.window: Theme.surfaceContainerHigh
                        palette.windowText: Theme.mOnSurface
                        palette.text: Theme.mOnSurface
                        palette.buttonText: Theme.mOnSurface
                        palette.highlight: Theme.primaryContainer
                        palette.highlightedText: Theme.mOnSurface
                        // Chrome and M03 transitions come from HicsMenu (blob membrane).
                        HicsMenuItem {
                            objectName: "selectAllAction"
                            text: qsTr("Select all")
                            onTriggered: registry.dispatch("all")
                        }
                        HicsMenuItem {
                            objectName: "selectPatternAction"
                            text: qsTr("Select by pattern…")
                            enabled: activeFileView.entryCount > 0 && !folder.busy
                            onTriggered: registry.dispatch("pattern")
                        }
                        HicsMenuItem {
                            objectName: "invertSelectionAction"
                            text: qsTr("Invert selection")
                            enabled: folder.count > 0 && !folder.busy
                            onTriggered: registry.dispatch("invert")
                        }
                        HicsMenuItem {
                            objectName: "createTarAction"
                            text: qsTr("Create TAR archive…")
                            symbol: "folder_zip"
                            enabled: !tarDialog.running && !extraction.running && !!window.folder
                                     && !window.folder.volumeReadOnly && !window.folder.busy
                                     && window.activeFileView.selectionCount > 0
                            onTriggered: selectionMenu.launch("createTar")
                        }
                        HicsMenuItem {
                            objectName: "extractHereAction"
                            text: qsTr("Extract beside archive")
                            symbol: "folder_zip"
                            enabled: extraction.available && !tarDialog.running &&
                                     !window.folder.busy && !window.folder.volumeReadOnly
                                     && window.activeFileView.selectionCount === 1
                            onTriggered: registry.dispatch("extractHere")
                        }
                        HicsMenuItem {
                            objectName: "extractTemporaryAction"
                            text: extraction.temporaryTitle
                            symbol: "folder_zip"
                            enabled: extraction.available && !tarDialog.running &&
                                     !window.folder.busy && window.activeFileView.selectionCount
                                     === 1
                            onTriggered: registry.dispatch("extractTemporary")
                        }
                        HicsMenuItem {
                            objectName: "deselectAction"
                            text: qsTr("Deselect")
                            enabled: activeFileView.retainedSelectionCount > 0
                            onTriggered: registry.dispatch("clear")
                        }
                    }
                }
                ToolbarButton {
                    // The view switch is the only way to reach the modes by mouse, so it is
                    // named: a probe has to find the control the user presses, not call
                    // `setMode` behind their back.
                    id: viewButton
                    objectName: "viewButton"
                    text: activeFileView.iconsActive ? qsTr("Icons") : activeFileView.columnsActive
                                                       ? qsTr("Columns") :
                                                         activeFileView.galleryActive ? qsTr(
                                                                                            "Gallery") :
                                                                                        activeFileView.treeActive
                                                                                        ? qsTr("Tree") :
                                                                                          qsTr("List")
                    //: %1 names the display mode.
                    Accessible.name: qsTr("View: %1").arg(text)
                    toolTipText: Accessible.name
                    trailingSymbol: "expand_more"
                    symbol: activeFileView.iconsActive ? "grid_view" : activeFileView.columnsActive
                                                         ? "view_column" :
                                                           activeFileView.galleryActive
                                                           ? "gallery_thumbnail" :
                                                             activeFileView.treeActive
                                                             ? "account_tree" : "view_list"
                    compact: window.width < Theme.space4XL * 20
                    checked: viewMenu.chainOpen
                    contentColor: checked ? Theme.onPrimaryContainer : Theme.onSurface
                    onClicked: viewMenu.open()
                    HicsMenu {
                        id: viewMenu
                        objectName: "viewMenu"
                        // Toolbar menus open below their owner, not at the cursor
                        // position used by the context-menu popup() overload.
                        parent: viewButton
                        x: 0
                        y: viewButton.height + Theme.spaceXS
                        // Qt keeps the menu in the viewport and reports its effective
                        // x/y; grow from the corresponding corner after clamping.
                        transformOrigin: y < 0 ? (x < 0 ? Item.BottomRight : Item.BottomLeft) : (x
                                                                                                 < 0 ? Item.TopRight :
                                                                                                       Item.TopLeft)
                        property bool modeFocusRequested: false
                        property FileView chosenModeView: null
                        function chooseMode(value) {
                            modeFocusRequested = true;
                            chosenModeView = window.activeFileView;
                            chosenModeView.setMode(value);
                        }
                        onAboutToShow: {
                            modeFocusRequested = false;
                            chosenModeView = null;
                        }
                        onClosed: {
                            if (!modeFocusRequested)
                                return;
                            modeFocusRequested = false;
                            const owner = chosenModeView;
                            chosenModeView = null;
                            // Native exit restores the anchor's focus after the action.
                            // Restore the chosen view after cleanup, without stealing a
                            // subsequent field/dialog interaction or a reopened menu.
                            Qt.callLater(() => {
                                if (owner && owner === window.activeFileView && !viewMenu.chainOpen
                                        && !window.anyModalOpen && !owner.newFolderEditing &&
                                        !owner.renamingEntry && (!window.activeFocusItem
                                                                 || viewButton.activeFocus
                                                                 || owner.activeFocus))
                                    owner.focusContent();
                            });
                        }
                        // Keep every command reachable in short windows; the native
                        // Menu ListView clips, scrolls and reveals its current item.
                        height: Math.min(implicitHeight, Overlay.overlay ? Math.max(0,
                                                                                    Overlay.overlay.height
                                                                                    - Theme.spaceL) :
                                                                           implicitHeight)
                        palette.window: Theme.surfaceContainerHigh
                        palette.windowText: Theme.mOnSurface
                        palette.text: Theme.mOnSurface
                        palette.highlight: Theme.primaryContainer
                        palette.highlightedText: Theme.mOnSurface
                        font.family: Theme.fontFamily
                        // Chrome and M03 transitions come from HicsMenu (blob membrane).
                        HicsMenuItem {
                            text: qsTr("Icons")
                            symbol: "grid_view"
                            choice: true
                            firstChoice: true
                            objectName: "viewMode-icons"
                            checkable: true
                            checked: activeFileView.iconsActive
                            onTriggered: viewMenu.chooseMode("icons")
                        }
                        HicsMenuItem {
                            text: qsTr("List")
                            symbol: "view_list"
                            choice: true
                            objectName: "viewMode-list"
                            searchKeywords: qsTr("Details table")
                            checkable: true
                            checked: activeFileView.mode === "list"
                            onTriggered: viewMenu.chooseMode("list")
                        }
                        HicsMenuItem {
                            text: qsTr("Columns")
                            symbol: "view_column"
                            choice: true
                            objectName: "viewMode-columns"
                            checkable: true
                            checked: activeFileView.columnsActive
                            onTriggered: viewMenu.chooseMode("columns")
                        }
                        HicsMenuItem {
                            text: qsTr("Gallery")
                            symbol: "gallery_thumbnail"
                            choice: true
                            objectName: "viewMode-gallery"
                            checkable: true
                            checked: activeFileView.galleryActive
                            onTriggered: viewMenu.chooseMode("gallery")
                        }
                        HicsMenuItem {
                            text: qsTr("Tree")
                            symbol: "account_tree"
                            choice: true
                            lastChoice: true
                            objectName: "viewMode-tree"
                            checkable: true
                            checked: activeFileView.treeActive
                            onTriggered: viewMenu.chooseMode("tree")
                        }
                        HicsMenu {
                            objectName: "archiveEncodingMenu"
                            title: qsTr("Archive filename encoding")
                            enabled: !!window.selectionStatusModel?.location.startsWith(
                                         "archive://") && !window.selectionStatusModel.busy
                            EncodingItem {
                                code: 0
                                text: qsTr("Automatic")
                                firstChoice: true
                            }
                            EncodingItem {
                                code: 1
                                text: qsTr("CP866")
                            }
                            EncodingItem {
                                code: 2
                                text: qsTr("Windows-1251")
                            }
                            EncodingItem {
                                code: 3
                                text: qsTr("UTF-8")
                            }
                            EncodingItem {
                                code: 4
                                text: qsTr("CP437")
                            }
                            EncodingItem {
                                code: 5
                                text: qsTr("CP1252")
                                lastChoice: true
                            }
                        }
                        HicsMenu {
                            objectName: "sizeUnitsMenu"
                            title: qsTr("File size units")
                            UnitChoice {
                                unitName: "si"
                                firstChoice: true
                                text: qsTr("Decimal (SI)")
                            }
                            UnitChoice {
                                unitName: "iec"
                                text: qsTr("Binary (IEC)")
                            }
                            UnitChoice {
                                unitName: "bytes"
                                lastChoice: true
                                text: qsTr("Exact bytes")
                            }
                        }
                        HicsMenu {
                            id: viewOptionsMenu
                            HicsMenuItem {
                                objectName: "fullscreenAction"
                                text: window.visibility === Window.FullScreen ? qsTr(
                                                                                    "Exit full screen") :
                                                                                qsTr("Full screen")
                                symbol: "fullscreen"
                                onTriggered: registry.dispatch("fullscreen")
                            }
                            objectName: "viewOptionsMenu"
                            title: qsTr("View options")
                            HicsMenuItem {
                                objectName: "spatialModeAction"
                                text: qsTr("Open folders in separate windows")
                                symbol: "open_in_new"
                                checkable: true
                                checked: window.spatialMode
                                onTriggered: registry.dispatch("spatialMode")
                            }
                            HicsMenuItem {
                                objectName: "defaultViewAction"
                                text: qsTr("Use this view by default")
                                symbol: "view_list"
                                onTriggered: activeFileView.activeDirectoryModel.rememberMode(
                                                 activeFileView.mode, true)
                            }
                            HicsMenuItem {
                                objectName: "folderViewAction"
                                text: qsTr("Remember view for this folder")
                                symbol: "folder"
                                onTriggered: activeFileView.activeDirectoryModel.rememberMode(
                                                 activeFileView.mode, false)
                            }
                            HicsMenuItem {
                                objectName: "zoomInAction"
                                text: qsTr("Increase icon size")
                                symbol: "zoom_in"
                                enabled: activeFileView.zoomLevel < Theme.iconSizes.length - 1
                                onTriggered: activeFileView.changeZoom(1)
                            }
                            HicsMenuItem {
                                text: qsTr("Decrease icon size")
                                symbol: "zoom_out"
                                enabled: activeFileView.zoomLevel > 0
                                onTriggered: activeFileView.changeZoom(-1)
                            }
                            HicsMenuItem {
                                text: qsTr("Default icon size")
                                symbol: "restart_alt"
                                enabled: activeFileView.zoomLevel !== Theme.defaultZoom
                                onTriggered: activeFileView.resetZoom()
                            }
                            MenuSeparator {}
                            HicsMenuItem {
                                objectName: "showHiddenAction"
                                text: qsTr("Show hidden files")
                                symbol: "visibility"
                                enabled: !folder.sorting && !folder.refreshing
                                checkable: true
                                checked: folder.showHidden
                                onTriggered: registry.dispatch("hidden")
                            }
                            HicsMenuItem {
                                objectName: "propertyColumnAction"
                                text: qsTr("Property column…")
                                symbol: "view_column"
                                enabled: activeFileView.mode === "list"
                                onTriggered: Qt.callLater(() => propertyChooser.open())
                            }
                            HicsMenuItem {
                                objectName: "ownerColumnAction"
                                text: qsTr("Owner column")
                                symbol: "person"
                                enabled: activeFileView.mode === "list"
                                checkable: true
                                checked: activeFileView.showOwners
                                onTriggered: activeFileView.toggleDetailColumn(1)
                            }
                            HicsMenuItem {
                                objectName: "targetColumnAction"
                                text: qsTr("Link target column")
                                symbol: "link"
                                enabled: activeFileView.mode === "list"
                                checkable: true
                                checked: activeFileView.showTargets
                                onTriggered: activeFileView.toggleDetailColumn(2)
                            }
                            MenuSeparator {}
                            HicsMenu {
                                title: qsTr("Selection scrolling")
                                Repeater {
                                    model: [400, 800, 1200, 1600, 2000]
                                    delegate: MenuOption {
                                        required property int modelData
                                        //: %1 is a pixel measurement. Keep the unit separate.
                                        text: qsTr("%1 px/s").arg(modelData)
                                        checkable: true
                                        checked: hicsPreferences.scrollLimit === modelData
                                        enabled: hicsPreferences.ready && !hicsPreferences.busy
                                        onTriggered: {
                                            hicsPreferences.requestScrollLimit(modelData);
                                            checked = Qt.binding(() => hicsPreferences.scrollLimit
                                                                       === modelData);
                                        }
                                    }
                                }
                            }
                            HicsMenu {
                                title: qsTr("Open folders on drag")
                                Repeater {
                                    model: [600, 700, 800, 900]
                                    delegate: MenuOption {
                                        required property int modelData
                                        //: %1 is a delay in milliseconds. Keep the unit separate.
                                        text: qsTr("%1 ms").arg(modelData)
                                        checkable: true
                                        checked: hicsPreferences.dragOpenFolderMs === modelData
                                        enabled: hicsPreferences.ready && !hicsPreferences.busy
                                        onTriggered: {
                                            hicsPreferences.requestDragOpenFolderMs(modelData);
                                            checked = Qt.binding(()
                                                                 => hicsPreferences.dragOpenFolderMs
                                                                    === modelData);
                                        }
                                    }
                                }
                            }
                            HicsMenuItem {
                                objectName: "singleClickOpenAction"
                                text: qsTr("Open files and folders with one click")
                                symbol: "touch_app"
                                checkable: true
                                checked: hicsPreferences.singleClickOpen
                                enabled: hicsPreferences.ready && !hicsPreferences.busy
                                onTriggered: {
                                    hicsPreferences.requestSingleClickOpen(
                                                !hicsPreferences.singleClickOpen);
                                    // MenuItem toggles optimistically; only a successful write commits policy.
                                    checked = Qt.binding(() => hicsPreferences.singleClickOpen);
                                }
                            }
                            HicsMenuItem {
                                objectName: "hoverPreviewAction"
                                text: qsTr("Preview cached thumbnails on hover")
                                symbol: "visibility"
                                checkable: true
                                checked: hicsPreferences.hoverPreview
                                enabled: hicsPreferences.ready && !hicsPreferences.busy
                                onTriggered: {
                                    hicsPreferences.requestHoverPreview(
                                                !hicsPreferences.hoverPreview);
                                    // MenuItem toggles optimistically; only a successful write commits policy.
                                    checked = Qt.binding(() => hicsPreferences.hoverPreview);
                                }
                            }
                            HicsMenuItem {
                                objectName: "renameSelectBasenameOnlyAction"
                                text: qsTr("Select only the name when renaming files")
                                symbol: "edit"
                                checkable: true
                                checked: hicsPreferences.renameSelectBasenameOnly
                                enabled: hicsPreferences.ready && !hicsPreferences.busy
                                onTriggered: {
                                    hicsPreferences.requestRenameSelectBasenameOnly(
                                                !hicsPreferences.renameSelectBasenameOnly);
                                    checked = Qt.binding(()
                                                         => hicsPreferences.renameSelectBasenameOnly);
                                }
                            }
                            HicsMenu {
                                objectName: "accessibilityMenu"
                                title: qsTr("Accessibility")
                                enabled: hicsPreferences.ready && !hicsPreferences.busy
                                HicsMenu {
                                    objectName: "colorSchemeMenu"
                                    title: qsTr("Color scheme")
                                    Repeater {
                                        model: [qsTr("System"), qsTr("Light"), qsTr("Dark")]
                                        delegate: MenuOption {
                                            required property int index
                                            required property string modelData
                                            objectName: "colorScheme" + index
                                            text: modelData
                                            checkable: true
                                            checked: Theme.themeMode === index
                                            onTriggered: {
                                                hicsPreferences.requestThemeMode(index);
                                                checked = Qt.binding(() => Theme.themeMode
                                                                           === index);
                                            }
                                        }
                                    }
                                }
                                HicsMenuItem {
                                    objectName: "compactRowsAction"
                                    text: qsTr("Compact rows")
                                    checkable: true
                                    checked: Theme.compactRows
                                    onTriggered: {
                                        hicsPreferences.requestCompactRows(!Theme.compactRows);
                                        checked = Qt.binding(() => Theme.compactRows);
                                    }
                                }
                                HicsMenuItem {
                                    objectName: "reduceMotionAction"
                                    text: qsTr("Reduce motion")
                                    symbol: "restart_alt"
                                    checkable: true
                                    checked: hicsPreferences.reduceMotion
                                    enabled: hicsPreferences.ready && !hicsPreferences.busy
                                    onTriggered: {
                                        hicsPreferences.requestReduceMotion(
                                                    !hicsPreferences.reduceMotion);
                                        checked = Qt.binding(() => hicsPreferences.reduceMotion);
                                    }
                                }
                                HicsMenuItem {
                                    objectName: "highContrastAction"
                                    text: qsTr("High contrast")
                                    symbol: "visibility"
                                    checkable: true
                                    checked: hicsPreferences.highContrast
                                    enabled: hicsPreferences.ready && !hicsPreferences.busy
                                    onTriggered: {
                                        hicsPreferences.requestHighContrast(
                                                    !hicsPreferences.highContrast);
                                        checked = Qt.binding(() => hicsPreferences.highContrast);
                                    }
                                }
                                HicsMenu {
                                    objectName: "uiScaleMenu"
                                    title: qsTr("UI scale")
                                    enabled: hicsPreferences.ready && !hicsPreferences.busy
                                    Repeater {
                                        model: [100, 125, 150, 175, 200]
                                        delegate: MenuOption {
                                            required property int modelData
                                            objectName: "uiScale-" + modelData
                                            //: %1 is a percentage without the percent sign.
                                            text: qsTr("%1%").arg(modelData)
                                            checkable: true
                                            checked: hicsPreferences.uiScale === modelData
                                            enabled: hicsPreferences.ready && !hicsPreferences.busy
                                            onTriggered: {
                                                hicsPreferences.requestUiScale(modelData);
                                                checked = Qt.binding(() => hicsPreferences.uiScale
                                                                           === modelData);
                                            }
                                        }
                                    }
                                }
                            }
                            HicsMenuItem {
                                objectName: "vimModeAction"
                                text: window.vimMode ? qsTr("Disable Vim mode") : qsTr(
                                                           "Enable Vim mode")
                                symbol: "edit"
                                onTriggered: registry.dispatch("vim")
                            }
                        }
                    }
                }
                Item {
                    implicitWidth: Math.max(Theme.touchTargetSize, Theme.scaled(48))
                    implicitHeight: Math.max(Theme.touchTargetSize, Theme.scaled(40))
                    ToolbarButton {
                        anchors.fill: parent
                        visible: !folder.sorting && !folder.refreshing
                        objectName: "sortButton"
                        //: %1 is the sort key and %2 the direction.
                        text: qsTr("Sort: %1, %2").arg(folder.sortField === 3 ? qsTr("on disk") :
                                                                                folder.sortField
                                                                                === 1 ? qsTr(
                                                                                            "size") : folder.sortField
                                                                                        === 2 ? qsTr(
                                                                                                    "modified") :
                                                                                                qsTr("name")).arg(
                                  folder.sortDescending ? qsTr("descending") : qsTr("ascending"))
                        symbol: folder.sortDescending ? "arrow_downward" : "arrow_upward"
                        compact: true
                        enabled: !folder.busy
                        onClicked: sortMenu.popup()
                        HicsMenu {
                            id: sortMenu
                            enabled: !folder.refreshing
                            palette.window: Theme.surfaceContainerHigh
                            palette.windowText: Theme.mOnSurface
                            palette.text: Theme.mOnSurface
                            palette.highlight: Theme.primaryContainer
                            palette.highlightedText: Theme.mOnSurface
                            font.family: Theme.fontFamily
                            // Chrome and M03 transitions come from HicsMenu (blob membrane).
                            HicsMenuItem {
                                text: folder.sortDescending ? qsTr("Ascending") : qsTr("Descending")
                                onTriggered: {
                                    activeFileView.forceActiveFocus();
                                    folder.toggleSort();
                                }
                            }
                            MenuSeparator {}
                            HicsMenuItem {
                                text: qsTr("Name")
                                checkable: true
                                checked: folder.sortField === 0
                                onTriggered: {
                                    activeFileView.forceActiveFocus();
                                    folder.sortBy(0, folder.sortDescending);
                                }
                            }
                            HicsMenuItem {
                                text: qsTr("Size")
                                checkable: true
                                checked: folder.sortField === 1
                                onTriggered: {
                                    activeFileView.forceActiveFocus();
                                    folder.sortBy(1, folder.sortDescending);
                                }
                            }
                            HicsMenuItem {
                                objectName: "sortAllocated"
                                text: qsTr("On disk")
                                checkable: true
                                checked: folder.sortField === 3
                                onTriggered: {
                                    activeFileView.forceActiveFocus();
                                    folder.sortBy(3, folder.sortDescending);
                                }
                            }
                            HicsMenuItem {
                                text: qsTr("Modified")
                                checkable: true
                                checked: folder.sortField === 2
                                onTriggered: {
                                    activeFileView.forceActiveFocus();
                                    folder.sortBy(2, folder.sortDescending);
                                }
                            }
                            MenuSeparator {}
                            HicsMenu {
                                title: qsTr("Group by")
                                objectName: "groupByMenu"
                                GroupChoice {
                                    criterion: 0
                                    text: qsTr("No grouping")
                                }
                                GroupChoice {
                                    criterion: 1
                                    text: qsTr("Same as sort")
                                }
                                GroupChoice {
                                    criterion: 8
                                    text: qsTr("Tag (first alphabetically)")
                                }
                                GroupChoice {
                                    criterion: 9
                                    text: qsTr("MIME type")
                                }
                                GroupChoice {
                                    criterion: 2
                                    text: qsTr("File extension")
                                }
                                GroupChoice {
                                    criterion: 3
                                    text: qsTr("First letter")
                                }
                                GroupChoice {
                                    criterion: 4
                                    text: qsTr("Size range")
                                }
                                GroupChoice {
                                    criterion: 5
                                    text: qsTr("Modified day (UTC)")
                                }
                                GroupChoice {
                                    criterion: 6
                                    text: qsTr("Modified month (UTC)")
                                }
                                GroupChoice {
                                    criterion: 7
                                    text: qsTr("Modified year (UTC)")
                                }
                                HicsMenuItem {
                                    objectName: "expandAllGroups"
                                    text: qsTr("Expand all groups")
                                    enabled: folder.collapsedCount > 0 && !folder.busy &&
                                             !folder.refreshing && !folder.sorting &&
                                             !folder.filterError.length
                                    onTriggered: folder.foldGroup(-2)
                                }
                            }
                            HicsMenuItem {
                                objectName: "foldersFirstAction"
                                text: qsTr("Folders first")
                                checkable: true
                                checked: !folder.mixDirectories
                                onTriggered: {
                                    activeFileView.forceActiveFocus();
                                    folder.setFoldersFirst(folder.mixDirectories);
                                }
                            }
                        }
                    }
                    ToolbarButton {
                        anchors.fill: parent
                        objectName: "cancelSortButton"
                        visible: folder.sorting
                        text: qsTr("Clear sorting")
                        symbol: "close"
                        compact: true
                        onClicked: {
                            folder.cancelSort();
                            activeFileView.forceActiveFocus();
                        }
                    }
                }
                ToolbarButton {
                    id: openMenuButton
                    text: qsTr("Open", "verb")
                    symbol: "open_in_new"
                    compact: true
                    objectName: "openMenuButton"
                    enabled: !folder.busy && !activation.preparing && !activation.portalBusy
                    onClicked: openMenu.open()
                    HicsMenu {
                        id: openMenu
                        parent: openMenuButton
                        x: 0
                        y: openMenuButton.height + Theme.spaceXS
                        palette.window: Theme.surfaceContainerHigh
                        palette.windowText: Theme.mOnSurface
                        palette.text: Theme.mOnSurface
                        palette.highlight: Theme.primaryContainer
                        palette.highlightedText: Theme.mOnSurface
                        font.family: Theme.fontFamily
                        // Chrome and M03 transitions come from HicsMenu (blob membrane).
                        HicsMenuItem {
                            enabled: activeFileView.currentIndex >= 0
                            symbol: "open_in_new"
                            text: qsTr("Open", "verb")
                            onTriggered: window.activateRow(activeFileView.currentIndex, false)
                        }
                        HicsMenuItem {
                            enabled: activeFileView.currentIndex >= 0
                            symbol: "apps"
                            text: qsTr("Open with…")
                            onTriggered: window.activateRow(activeFileView.currentIndex, true)
                        }
                        HicsMenuItem {
                            objectName: "externalFileAction"
                            symbol: "file_open"
                            text: qsTr("Choose external file…")
                            onTriggered: registry.dispatch("externalFile")
                        }
                        HicsMenuItem {
                            objectName: "externalFolderAction"
                            symbol: "folder"
                            text: qsTr("Choose external folder…")
                            onTriggered: registry.dispatch("externalFolder")
                        }
                    }
                }
                ToolbarButton {
                    objectName: "copyFilesButton"
                    text: qsTr("Copy")
                    symbol: "content_copy"
                    compact: true
                    enabled: activeFileView.selectionCount > 0 && !folder.busy
                    onClicked: registry.dispatch("copy")
                }
                ToolbarButton {
                    objectName: "copyToButton"
                    text: qsTr("Copy to…")
                    symbol: "file_copy"
                    compact: true
                    enabled: activeFileView.selectionCount > 0 && !folder.busy
                    onClicked: registry.dispatch("copyTo")
                }
                ToolbarButton {
                    objectName: "pasteFilesButton"
                    text: qsTr("Paste")
                    symbol: "content_paste"
                    compact: true
                    enabled: !folder.volumeReadOnly && window.canPasteFiles && !folder.busy &&
                             !folder.trashing
                    onClicked: window.pasteFiles(window.activeFileView)
                }
                ToolbarButton {
                    objectName: "moveToButton"
                    text: qsTr("Move to…")
                    symbol: "drive_file_move"
                    compact: true
                    enabled: !folder.volumeReadOnly && activeFileView.selectionCount > 0 &&
                             !folder.busy && !folder.trashing
                    onClicked: window.showMoveDialog()
                }
                ToolbarButton {
                    objectName: "renameButton"
                    text: qsTr("Rename")
                    symbol: "edit"
                    compact: true
                    enabled: !folder.volumeReadOnly && !folder.busy && !folder.creatingDirectory
                             && activeFileView.selectionCount > 0
                    onClicked: registry.dispatch("rename")
                }
                ToolbarButton {
                    objectName: "newFolderButton"
                    text: qsTr("Create folder")
                    symbol: "create_new_folder"
                    compact: true
                    enabled: !folder.volumeReadOnly && !folder.busy && !folder.creatingDirectory
                    onClicked: registry.dispatch("newFolder")
                }
                ToolbarButton {
                    objectName: "newFileButton"
                    text: qsTr("Create file")
                    symbol: "note_add"
                    compact: true
                    enabled: !folder.volumeReadOnly && !folder.busy && !folder.creatingDirectory
                    onClicked: registry.dispatch("newFile")
                }
                ToolbarButton {
                    objectName: "globalSearchButton"
                    text: qsTr("Find files")
                    symbol: "search"
                    compact: true
                    enabled: !window.anyModalOpen && !activeFileView.newFolderEditing
                    onClicked: registry.dispatch("search")
                }
                ToolbarButton {
                    objectName: "filterButton"
                    text: qsTr("Filter")
                    symbol: "filter_alt"
                    compact: true
                    onClicked: filterBar.visible ? filterBar.close() : filterBar.open()
                }
                ToolbarButton {
                    objectName: "splitPanelButton"
                    text: window.splitOpen ?
                              //: %1 identifies the affected pane.
                              qsTr("Keep current panel: %1").arg(Format.displayPath(
                                                                     window.activeFileView.activeLocation)) :
                              qsTr("Split view")
                    Accessible.description: window.splitOpen ?
                                                //: %1 identifies the affected pane.
                                                qsTr("Close other panel: %1").arg(
                                                    window.otherFileView
                                                    ? window.otherFileView.activeLocation : "") : ""
                    toolTipText: window.splitOpen ? text + "\n" + Accessible.description : text
                    symbol: "view_column"
                    compact: true
                    checked: window.splitOpen
                    onClicked: registry.dispatch("split")
                }
                ToolbarButton {
                    objectName: "copyToOtherPanelButton"
                    //: %1 identifies the affected pane.
                    text: qsTr("Copy to other panel: %1").arg(window.otherFileView
                                                              ? window.otherFileView.activeLocation :
                                                                "")
                    symbol: "file_copy"
                    compact: true
                    visible: window.splitOpen
                    enabled: activeFileView.selectionCount > 0 && !folder.busy
                             && window.otherFileView &&
                             !window.otherFileView.activeDirectoryModel.busy
                             && window.otherFileView.activeDirectoryModel.location.length > 0 &&
                             !window.anyModalOpen
                    onClicked: window.sendToOtherPanel()
                }
                ToolbarButton {
                    objectName: "propertiesButton"
                    text: qsTr("Properties")
                    symbol: "info"
                    compact: true
                    enabled: (activeFileView.treeActive ? activeFileView.treeCurrentUri.length > 0 :
                                                          activeFileView.currentIndex >= 0
                                                          && activeFileView.currentIndex
                                                          < folder.count) && !folder.busy
                    onClicked: window.showProperties()
                }
                ToolbarButton {
                    id: trashTarget
                    objectName: "trashButton"
                    text: qsTr("Trash")
                    symbol: "delete"
                    compact: true
                    onClicked: trashPanel.open()
                    DropArea {
                        anchors.fill: parent
                        keys: ["text/uri-list"]
                        enabled: !window.anyModalOpen && window.dropQueue.length < 8
                        onEntered: drag => {
                            drag.accepted = !!(drag.supportedActions & Qt.CopyAction) &&
                                    !drag.formats.includes("application/x-hics-archive-lease");
                        }
                        onDropped: drop => {
                            drop.accepted = false;
                            const model = window.activeFileView.activeDirectoryModel;
                            if (drop.formats.includes("application/vnd.portal.filetransfer")
                                    || drop.formats.includes("application/vnd.portal.files"))
                                return;
                            const files = pasteJob.dropList(drop.getDataAsString("text/uri-list"));
                            if (!files || !model || model.busy || model.trashing || !(
                                        drop.supportedActions & Qt.CopyAction)
                                    || drop.formats.includes("application/x-hics-archive-lease"))
                                return;
                            const pinned = window.dragSnapshot;
                            if (pinned && JSON.stringify(JSON.parse(pinned).map(item => item.uri))
                                    !== files)
                                return;
                            const request = ++window.dropSerial;
                            window.dropQueue = window.dropQueue.concat([
                                                                           {
                                                                               request,
                                                                               model,
                                                                               mode: "trash",
                                                                               frozen: pinned
                                                                                       || null
                                                                           }
                                                                       ]);
                            drop.accept(Qt.CopyAction);
                            if (pinned)
                                Qt.callLater(window.drainDrops);
                            else
                                pasteJob.freezeDrop(request, files);
                        }
                        Rectangle {
                            anchors.fill: parent
                            visible: parent.containsDrag
                            color: "transparent"
                            radius: Theme.radiusMedium
                            border.color: Theme.focusRingColor
                            border.width: 2
                        }
                    }
                }
                ToolbarButton {
                    objectName: "recoveryButton"
                    text: qsTr("Operation journal")
                    symbol: "history"
                    compact: true
                    onClicked: recoveryDialog.open()
                }
                ToolbarButton {
                    text: qsTr("Refresh")
                    symbol: "refresh"
                    compact: true
                    onClicked: registry.dispatch("refresh")
                }
            }
        }
    }
    component EncodingItem: HicsMenuItem {
        required property int code
        choice: true
        checkable: true
        checked: window.selectionStatusModel?.archiveEncoding === code
        onTriggered: {
            window.selectionStatusModel.chooseArchiveEncoding(code);
            checked = Qt.binding(() => window.selectionStatusModel?.archiveEncoding === code);
        }
    }
    component UnitChoice: HicsMenuItem {
        required property string unitName
        objectName: "sizeUnit-" + unitName
        choice: true
        enabled: hicsPreferences.ready && !hicsPreferences.busy
        checkable: true
        checked: Format.sizeUnitName() === unitName
        onTriggered: {
            if (Format.sizeUnitName() !== unitName)
                hicsPreferences.requestSizeUnits(unitName);
            checked = Qt.binding(() => Format.sizeUnitName() === unitName);
        }
    }
    component GroupChoice: HicsMenuItem {
        required property int criterion
        objectName: "groupBy-" + criterion
        choice: true
        checkable: true
        checked: folder.groupField === criterion
        enabled: !folder.busy && !folder.sorting && !folder.refreshing
        onTriggered: {
            activeFileView.forceActiveFocus();
            folder.groupBy(criterion);
            checked = Qt.binding(() => folder.groupField === criterion);
        }
    }
    ColumnLayout {
        id: mainLayout
        anchors.fill: parent
        anchors.margins: Theme.medium
        spacing: Theme.small
        // REQ-CFG-002: this startup failure belongs to the whole window, not a pane.
        Rectangle {
            id: viewStateNotice
            objectName: "viewStateNotice"
            Layout.fillWidth: true
            visible: hicsPreferences.viewStateError.length > 0
            implicitHeight: Math.min(viewStateNoticeContents.implicitHeight + Theme.spaceL * 2,
                                     window.contentItem.height / 2)
            Layout.minimumHeight: 0
            color: Theme.mErrorContainer
            radius: Theme.radiusMedium
            Accessible.role: Accessible.AlertMessage
            //: %1 is the leading label or value, %2 its accompanying detail. Localize the separator.
            Accessible.name: Format.pair(qsTr("%1. %2"), viewStateNoticeTitle.text,
                                         viewStateNoticeMessage.text)
            ScrollView {
                id: viewStateNoticeScroll
                objectName: "viewStateNoticeScroll"
                anchors.fill: parent
                anchors.margins: Theme.spaceL
                clip: true
                contentWidth: availableWidth
                contentHeight: viewStateNoticeContents.implicitHeight
                function reveal(item) {
                    const top = item.mapToItem(contentItem.contentItem, 0, 0).y;
                    const bottom = top + item.height;
                    if (item.height > availableHeight || top < contentItem.contentY)
                        contentItem.contentY = top;
                    else if (bottom > contentItem.contentY + availableHeight)
                        contentItem.contentY = Math.max(0, bottom - availableHeight);
                }
                ColumnLayout {
                    id: viewStateNoticeContents
                    width: viewStateNoticeScroll.availableWidth
                    spacing: Theme.spaceS
                    RowLayout {
                        Layout.fillWidth: true
                        spacing: Theme.spaceM
                        MaterialIcon {
                            symbol: "warning"
                            color: Theme.mOnErrorContainer
                            Layout.alignment: Qt.AlignTop
                        }
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: Theme.spaceXS
                            Label {
                                id: viewStateNoticeTitle
                                objectName: "viewStateNoticeTitle"
                                Layout.fillWidth: true
                                text: qsTr("View settings could not be loaded")
                                textFormat: Text.PlainText
                                wrapMode: Text.Wrap
                                color: Theme.mOnErrorContainer
                                font.pointSize: Theme.bodySmallPointSize
                                font.variableAxes: ({
                                                        "opsz": Theme.bodySmallPointSize
                                                    })
                                font.weight: Font.DemiBold
                            }
                            Label {
                                id: viewStateNoticeMessage
                                objectName: "viewStateNoticeMessage"
                                Layout.fillWidth: true
                                text: qsTr(
                                          "Default views are used. View changes will not be saved in this session. The original views.json file is preserved.")
                                textFormat: Text.PlainText
                                wrapMode: Text.Wrap
                                color: Theme.mOnErrorContainer
                                font.pointSize: Theme.bodySmallPointSize
                                font.variableAxes: ({
                                                        "opsz": Theme.bodySmallPointSize
                                                    })
                            }
                        }
                    }
                    Flow {
                        Layout.fillWidth: true
                        spacing: Theme.spaceS
                        NoticeButton {
                            objectName: "viewStateNoticeOpenFolder"
                            text: qsTr("Open settings folder")
                            symbol: "folder_open"
                            enabled: hicsPreferences.viewStateFolderUri.length > 0
                            onClicked: {
                                const target = window.activeFileView;
                                if (target.navigateTo(hicsPreferences.viewStateFolderUri)) {
                                    viewStateNoticeDetails.checked = false;
                                    target.focusContent();
                                }
                            }
                        }
                        NoticeButton {
                            id: viewStateNoticeDetails
                            objectName: "viewStateNoticeDetails"
                            text: checked ? qsTr("Hide details") : qsTr("Show details")
                            symbol: checked ? "expand_less" : "expand_more"
                            checkable: true
                            Accessible.description: qsTr(
                                                        "Technical details about the view settings error")
                        }
                    }
                    TextArea {
                        objectName: "viewStateNoticeDetailsPanel"
                        Layout.fillWidth: true
                        Layout.minimumHeight: Theme.touchTargetSize
                        visible: viewStateNoticeDetails.checked
                        onActiveFocusChanged: if (activeFocus)
                                                  viewStateNoticeScroll.reveal(this)
                        text: hicsPreferences.viewStateError
                        readOnly: true
                        selectByMouse: true
                        textFormat: TextEdit.PlainText
                        wrapMode: TextEdit.WrapAtWordBoundaryOrAnywhere
                        color: Theme.mOnErrorContainer
                        selectedTextColor: Theme.mOnPrimary
                        selectionColor: Theme.mPrimary
                        font.family: Theme.fontFamily
                        font.pointSize: Theme.bodySmallPointSize
                        font.variableAxes: ({
                                                "opsz": Theme.bodySmallPointSize
                                            })
                        background: Rectangle {
                            color: "transparent"
                            radius: Theme.radiusSmall
                            border.width: parent.activeFocus ? Theme.focusStrokeWidth : 0
                            border.color: Theme.focusRingColor
                        }
                        Accessible.name: qsTr("View settings error details")
                    }
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            visible: tarDialog.notice.length > 0
            Label {
                objectName: "tarNotice"
                Layout.fillWidth: true
                text: tarDialog.notice
                color: Theme.onSurfaceVariant
                wrapMode: Text.Wrap
                Accessible.role: Accessible.AlertMessage
            }
            ToolbarButton {
                objectName: "tarNoticeClose"
                text: tarDialog.running ? qsTr("Cancel") : qsTr("Close")
                onClicked: {
                    if (tarDialog.running && tarDialog.owner)
                        tarDialog.owner.stopArchive();
                    else
                        tarDialog.dismissNotice();
                }
            }
        }
        ArchiveEncodingBar {
            listing: window.selectionStatusModel
        }
        Label {
            objectName: "volumeReadOnlyNotice"
            Layout.fillWidth: true
            visible: !!window.selectionStatusModel && window.selectionStatusModel.volumeReadOnly
                     && window.selectionStatusModel.listingFailure !== "disconnected"
            text: window.selectionStatusModel?.archiveTruncated ? qsTr(
                                                                      "Damaged archive. Showing recovered entries. Integrity is not guaranteed.") :
                                                                  window.selectionStatusModel
                                                                  ?.location.startsWith(
                                                                      "archive://") ? qsTr(
                                                                                          "Read-only archive. Extract files to edit them.") :
                                                                                      qsTranslate(
                                                                                          "StorageDialog",
                                                                                          "Read-only volume")
            color: Theme.onSurfaceVariant
            wrapMode: Text.Wrap
            Accessible.name: text
        }
        Label {
            Layout.fillWidth: true
            objectName: "folderErrorBanner"
            readonly property bool explained: !folder.count && ["missing", "denied", "timeout", "stale",
                "disconnected", "archiveLimit"].includes(folder.listingFailure)
            visible: text.length > 0
            text: (!explained && folder.error) || folder.clipboardError || folder.watchError
            textFormat: Text.PlainText
            color: Theme.error
            wrapMode: Text.Wrap
            // REQ-A11Y-012/026: the banner is an alert for AT, and the same text is
            // announced Assertive so it interrupts progress instead of waiting behind it.
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }
        TextPasteStatus {
            objectName: "addressPasteStatus"
            policy: addressPaste
        }
        Label {
            objectName: "restoredFolderNotice"
            Layout.fillWidth: true
            readonly property FolderModel secondary: window.splitOpen && secondaryLoader.item
                                                     ? secondaryLoader.item.fileView.directoryModel :
                                                       null
            readonly property string first: !primaryFolder.busy && !primaryFolder.error.length
                                            ? primaryFolder.restoredFrom : ""
            readonly property string second: secondary && !secondary.busy && !secondary.error.length
                                             ? secondary.restoredFrom : ""
            visible: first.length > 0 || second.length > 0
            //: %1 identifies the original saved folder, or both missing folders.
            text: qsTr("Opened the nearest parent because the saved folder is missing: %1").arg(
                      [first, second].filter(path => path.length).join(", "))
            textFormat: Text.PlainText
            color: Theme.onTertiaryContainer
            background: Rectangle {
                color: Theme.tertiaryContainer
                radius: Theme.radiusMedium
            }
            padding: Theme.padM
            wrapMode: Text.WrapAnywhere
            maximumLineCount: 2
            elide: Text.ElideRight
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }
        FilterBar {
            id: filterBar
            Layout.fillWidth: true
            directoryModel: window.activeFolder
            returnFocusItem: window.activeFileView
        }
        Label {
            id: tabNotice
            objectName: "tabDragExplanation"
            visible: false
            Layout.fillWidth: true
            padding: Theme.spaceS
            wrapMode: Text.Wrap
            color: Theme.onSecondaryContainer
            background: Rectangle {
                radius: Theme.radiusMedium
                color: Theme.secondaryContainer
            }
            text: qsTr("Tabs can only be moved within this window.")
            function show() {
                visible = true;
                hideTabNotice.restart();
            }
            Timer {
                id: hideTabNotice
                interval: 4500
                onTriggered: tabNotice.visible = false
            }
        }
        TabBar {
            id: tabBar
            background: Rectangle {
                radius: Theme.radiusMedium
                color: Theme.surfaceContainerLow
            }
            spacing: Theme.spaceXS
            objectName: "locationTabBar"
            visible: window.tabLocations.length > 1
            Layout.fillWidth: true
            currentIndex: window.activeTab
            // Repeater may replace the checked button while currentIndex is
            // unchanged. Reconcile only once the final delegates are installed.
            function syncCheckedTab() {
                if (count !== window.tabLocations.length || !visible)
                    return;
                const selected = itemAt(window.activeTab);
                if (selected && !selected.checked)
                    selected.checked = true;
            }
            onCountChanged: Qt.callLater(syncCheckedTab)
            onVisibleChanged: Qt.callLater(syncCheckedTab)
            onCurrentIndexChanged: Qt.callLater(syncCheckedTab)
            // Rebuilding a Repeater temporarily selects index zero. Only user input
            // may navigate. Never feed an intermediate layout index back into the model.
            Keys.onLeftPressed: if (mirrored)
                                    window.nextTab()
                                else
                                    window.previousTab()
            Keys.onRightPressed: if (mirrored)
                                     window.previousTab()
                                 else
                                     window.nextTab()
            Repeater {
                model: window.tabLocations
                delegate: TabButton {
                    id: locationTab
                    background: Rectangle {
                        radius: locationTab.down ? Theme.radiusSmall : Theme.radiusMedium
                        color: locationTab.checked ? Theme.primaryContainer : locationTab.hovered
                                                     ? Theme.surfaceContainerHigh : "transparent"
                        border.width: locationTab.activeFocus ? Theme.focusStrokeWidth : 0
                        border.color: Theme.focusRingColor
                    }
                    contentItem: Text {
                        text: locationTab.text
                        textFormat: Text.PlainText
                        font.family: Theme.fontFamily
                        font.pixelSize: Theme.fontNormal
                        color: locationTab.checked ? Theme.mOnPrimaryContainer : Theme.mOnSurface
                        verticalAlignment: Text.AlignVCenter
                        horizontalAlignment: Text.AlignHCenter
                        elide: Text.ElideMiddle
                    }
                    required property var modelData
                    required property int index
                    implicitHeight: Math.max(Theme.touchTargetSize, Theme.scaled(40))
                    text: String(modelData).replace(/^file:\/\//, "").split("/").filter(Boolean).slice(
                              -1)[0] || qsTr("Home")
                    objectName: "locationTab" + index
                    onClicked: window.switchTab(index)
                    function showMenu() {
                        tabMenu.row = index;
                        tabMenu.popup(locationTab, 0, height);
                    }
                    Keys.onPressed: event => {
                        if (event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && event.modifiers
                                                          === Qt.ShiftModifier)) {
                            showMenu();
                            event.accepted = true;
                        }
                    }
                    TapHandler {
                        acceptedButtons: Qt.RightButton
                        onTapped: locationTab.showMenu()
                    }
                    TapHandler {
                        acceptedButtons: Qt.MiddleButton
                        onTapped: window.arrangeTabs("close", locationTab.index)
                    }
                    DragHandler {
                        id: tabDrag
                        target: null
                        acceptedButtons: Qt.LeftButton
                        property bool cancelled: false
                        onCanceled: cancelled = true
                        onActiveChanged: {
                            if (active) {
                                cancelled = false;
                                return;
                            }
                            if (cancelled)
                                return;
                            const point = locationTab.mapToItem(tabBar, centroid.position);
                            const last = window.tabLocations.length - 1;
                            const over = Math.max(0, Math.min(last, Math.floor(point.x * (last + 1)
                                                                               / tabBar.width)));
                            if (point.y < 0 || point.y > tabBar.height || point.x < 0 || point.x
                                    > tabBar.width)
                                tabNotice.show();
                            const dest = tabBar.mirrored ? last - over : over;
                            const from = locationTab.index;
                            Qt.callLater(() => window.arrangeTabs("move", from, dest));
                        }
                    }
                }
            }
        }
        RowLayout {
            id: panelRow
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 0
            PlacesSidebar {
                id: widePlaces
                onTagHit: hit => {
                    if (hit.parentUri !== currentUri)
                        return;
                    searchDialog.reveal(window.activeFileView, hit);
                }
                onStorageRequested: storageDialog.showFor(window.activeFileView)
                onRecentRequested: searchDialog.showRecent(window.activeFileView)
                objectName: "widePlacesSidebar"
                visible: !window.narrowPlaces && window.placesVisible
                enabled: visible && !window.activeFileView.newFolderEditing
                Layout.preferredWidth: Theme.space2XL * 8
                Layout.minimumWidth: Theme.spaceL * 10
                Layout.maximumWidth: Theme.spaceL * 20
                Layout.fillHeight: true
                places: placesModel
                currentUri: window.activeFolder.canonicalLocation(
                                window.activeFileView.activeLocation)
                currentLocation: window.activeFileView.activeLocation
                returnFocusItem: window.activeFileView
                onNavigateRequested: uri => window.navigatePlace(uri)
                onNewTabRequested: uri => window.openPlaceInNewTab(uri)
            }
            FileView {
                id: view
                paneActive: !window.secondaryActive
                externalInputRevision: window.inputIntentRevision
                paneFrameRadius: window.splitOpen ? Theme.radiusMedium : 0
                objectName: "folderView"
                visible: window.splitOpen || !window.secondaryActive
                enabled: visible
                Accessible.ignored: !visible
                Layout.fillWidth: true
                Layout.fillHeight: true
                directoryModel: primaryFolder
                onActivated: window.secondaryActive = false
                externalModalOpen: window.anyModalOpen
                onTreeActivationRequested: (uri, name) => window.activateUri(
                                                              view.activeDirectoryModel, uri, name,
                                                              false)
                onTreeQuickViewRequested: (uri, name, directory) => quickView.showFor(name, uri,
                                                                                      directory)
                onTreeOpenWithRequested: (uri, name) => window.activateUri(view.activeDirectoryModel,
                                                                           uri, name, true)
                onTreePropertiesRequested: (uri, name) => {
                    properties.returnFocusItem = view;
                    properties.showFor(uri, name);
                }
                contextCommands: window.contextCommands
                pasteEnabled: window.canPasteFiles && !activeDirectoryModel.busy &&
                              !activeDirectoryModel.trashing
                pasteReadPending: window.pasteView === view
                onCancelPasteRequested: window.cancelPasteRead()
                onPasteRequested: window.pasteFiles(view)
                onPasteAsRequested: mode => window.pasteFiles(view, mode)
                onPasteIntoRequested: (destination, row, identity) => window.beginTransfer(view, "",
                                                                                           destination,
                                                                                           row, identity)
                dropAvailable: window.canPasteFiles
                onTransferProblem: text => trashErrorBanner.show(text)
                onCopyToRequested: window.showCopyDialogFor(view)
                onMoveToRequested: window.showMoveDialogFor(view)
                onPatternRequested: patternDialog.begin()
                onQuickViewRequested: row => {
                    const uri = view.activeDirectoryModel.rowUri(row);
                    if (uri.length && !view.activeDirectoryModel.busy)
                        quickView.showFor(view.activeDirectoryModel.rowName(row), uri,
                                          view.activeDirectoryModel.isDirectoryRow(row));
                }
                onPermanentDeleteRequested: window.showPermanentDeleteFor(view)
                onActivationRequested: row => window.activateRowFor(row, false, view)
                onContextOpenRequested: (row, ask) => window.activateRowFor(row, ask, view)
                onPropertiesRequested: row => {
                    const uri = view.activeDirectoryModel.rowUri(row);
                    if (uri.length && !view.activeDirectoryModel.busy) {
                        properties.returnFocusItem = view;
                        properties.showFor(uri, view.activeDirectoryModel.rowName(row));
                    }
                }
                focus: true
                Rectangle {
                    anchors.fill: parent
                    color: "transparent"
                    border.color: Theme.primary
                    border.width: window.splitOpen && !window.secondaryActive
                                  ? Theme.focusStrokeWidth : 0
                    radius: Theme.radiusMedium
                    z: 10
                }
            }
            // Two stable pane identities: split changes layout, never pane lifetime.
            Loader {
                id: secondaryLoader
                objectName: "secondaryPanelLoader"
                Layout.fillWidth: true
                Layout.fillHeight: true
                active: window.secondaryCreated
                onLoaded: window.syncWatchActivity()
                visible: window.splitOpen || window.secondaryActive
                enabled: visible
                Accessible.ignored: !visible
                sourceComponent: Item {
                    readonly property FileView fileView: secondaryView
                    FileView {
                        id: secondaryView
                        // The software renderer can leave a restored second texture black even at 1x.
                        softwareDirectRendering: true
                        onActiveLocationChanged: if (window.splitOpen && !window.restoringSplit)
                                                     Qt.callLater(window.saveSplit)
                        onActiveDirectoryModelChanged: if (window.splitOpen &&
                                                               !window.restoringSplit)
                                                           Qt.callLater(window.saveSplit)
                        paneActive: window.secondaryActive
                        externalInputRevision: window.inputIntentRevision
                        paneFrameRadius: window.splitOpen ? Theme.radiusMedium : 0
                        visible: secondaryLoader.visible
                        enabled: visible
                        Accessible.ignored: !visible
                        objectName: "folderViewSecondary"
                        anchors.fill: parent
                        Rectangle {
                            anchors.fill: parent
                            color: "transparent"
                            border.color: Theme.primary
                            border.width: window.splitOpen && window.secondaryActive
                                          ? Theme.focusStrokeWidth : 0
                            radius: Theme.radiusMedium
                            z: 10
                        }
                        directoryModel: secondaryFolder
                        externalModalOpen: window.anyModalOpen
                        onActivated: window.secondaryActive = true
                        onTreeActivationRequested: (uri, name) => window.activateUri(
                                                                      secondaryView.activeDirectoryModel,
                                                                      uri, name, false)
                        onTreeQuickViewRequested: (uri, name, directory) => quickView.showFor(name,
                                                                                              uri, directory)
                        onTreeOpenWithRequested: (uri, name) => window.activateUri(
                                                                    secondaryView.activeDirectoryModel,
                                                                    uri, name, true)
                        onTreePropertiesRequested: (uri, name) => {
                            properties.returnFocusItem = secondaryView;
                            properties.showFor(uri, name);
                        }
                        onActivationRequested: row => window.activateRowFor(row, false,
                                                                            secondaryView)
                        onContextOpenRequested: (row, ask) => window.activateRowFor(row, ask,
                                                                                    secondaryView)
                        contextCommands: window.contextCommands
                        pasteEnabled: window.canPasteFiles && !activeDirectoryModel.busy &&
                                      !activeDirectoryModel.trashing
                        pasteReadPending: window.pasteView === secondaryView
                        onCancelPasteRequested: window.cancelPasteRead()
                        onPasteRequested: window.pasteFiles(secondaryView)
                        onPasteAsRequested: mode => window.pasteFiles(secondaryView, mode)
                        onPasteIntoRequested: (destination, row, identity) => window.beginTransfer(
                                                                                  secondaryView, "",
                                                                                  destination, row,
                                                                                  identity)
                        dropAvailable: window.canPasteFiles
                        onTransferProblem: text => trashErrorBanner.show(text)
                        onCopyToRequested: window.showCopyDialogFor(secondaryView)
                        onMoveToRequested: window.showMoveDialogFor(secondaryView)
                        onPatternRequested: patternDialog.begin()
                        onPermanentDeleteRequested: window.showPermanentDeleteFor(secondaryView)
                        onPropertiesRequested: row => {
                            const model = secondaryView.activeDirectoryModel;
                            if (!model.busy && model.rowUri(row).length) {
                                properties.returnFocusItem = secondaryView;
                                properties.showFor(model.rowUri(row), model.rowName(row));
                            }
                        }
                        onQuickViewRequested: row => {
                            const uri = secondaryView.activeDirectoryModel.rowUri(row);
                            if (uri.length && !secondaryView.activeDirectoryModel.busy)
                                quickView.showFor(secondaryView.activeDirectoryModel.rowName(row),
                                                  uri, secondaryView.activeDirectoryModel.isDirectoryRow(
                                                      row));
                        }
                    }
                    Connections {
                        target: secondaryFolder
                        function onMoveCommitted(directory, receipt) {
                            window.moveCommitted(directory, receipt);
                        }
                        function onTrashingChanged() {
                            window.showMutationResult(target);
                        }
                        function onTrashErrorChanged() {
                            if (target.trashError.length)
                                trashErrorBanner.show(target.trashError, target.reviewOp);
                        }
                    }
                    Connections {
                        target: secondaryView.activeDirectoryModel !== secondaryFolder
                                ? secondaryView.activeDirectoryModel : null
                        function onMoveCommitted(directory, receipt) {
                            window.moveCommitted(directory, receipt);
                        }
                        function onTrashingChanged() {
                            window.showMutationResult(target);
                        }
                        function onTrashErrorChanged() {
                            if (target.trashError.length)
                                trashErrorBanner.show(target.trashError, target.reviewOp);
                        }
                    }
                    Connections {
                        target: secondaryView.activeDirectoryModel
                        property string cursorIdentity: ""
                        function onBusyChanged() {
                            if (window.splitOpen && !target.busy)
                                Qt.callLater(window.saveSplit);
                        }
                        function onSortAboutToApply() {
                            cursorIdentity = target.rowIdentity(secondaryView.currentIndex);
                        }
                        function onSortApplied() {
                            secondaryView.currentIndex = target.rowForIdentity(cursorIdentity);
                        }
                    }
                    Connections {
                        target: sleepMonitor
                        function onResumed() {
                            secondaryFolder.refresh();
                            secondaryFolder.refreshVolumeSpace();
                        }
                    }
                    FolderModel {
                        id: secondaryFolder
                        objectName: "folderModelSecondary"
                        onBusyChanged: {
                            if (!busy)
                                refreshVolumeSpace();
                            if (!busy && window.restoringSplit) {
                                window.restoringSplit = false;
                                if (!error.length && window.splitOpen)
                                    window.saveSplit();
                            }
                        }
                        Component.onCompleted: {
                            if (window.restoringSplit)
                                restoreDirectory(window.secondaryLocation);
                            else if (window.secondaryLocation.length)
                                openDirectory(canonicalLocation(window.secondaryLocation));
                        }
                    }
                }
            }
        }
        ColumnLayout {
            objectName: "preferencesStatus"
            Layout.fillWidth: true
            visible: hicsPreferences.busy || hicsPreferences.error.length > 0
            spacing: Theme.spaceS
            Label {
                objectName: "preferencesStatusLabel"
                Layout.fillWidth: true
                visible: hicsPreferences.busy
                text: hicsPreferences.ready ? qsTr("Saving preferences…") : qsTr(
                                                  "Loading preferences…")
                color: Theme.mOnSurfaceVariant
                wrapMode: Text.Wrap
            }
            RowLayout {
                Layout.fillWidth: true
                visible: hicsPreferences.error.length > 0
                Label {
                    objectName: "preferencesErrorLabel"
                    Layout.fillWidth: true
                    text: {
                        switch (hicsPreferences.error) {
                        case "invalid":
                            return qsTr(
                                        "Preferences are invalid. Defaults are used; changing this setting will save a backup.");
                        case "version":
                            return qsTr(
                                        "Unsupported settings version. A backup was saved. Defaults are active.");
                        case "too_large":
                            return qsTr(
                                        "Preferences are too large to load. Reduce config.toml to 1 MiB or less.");
                        case "read":
                            return qsTr(
                                        "Could not read preferences. The previous setting is still active.");
                        case "backup":
                        case "write":
                            return qsTr(
                                        "Could not save preferences. The previous setting is still active.");
                        default:
                            return qsTr(
                                        "Preferences worker is unavailable. Retry loading preferences.");
                        }
                    }
                    color: Theme.mError
                    textFormat: Text.PlainText
                    wrapMode: Text.Wrap
                    Accessible.role: Accessible.AlertMessage
                    ToolTip.visible: hovered
                    ToolTip.text: hicsPreferences.details
                    property bool hovered: preferencesErrorHover.hovered
                    HoverHandler {
                        id: preferencesErrorHover
                    }
                }
                ToolbarButton {
                    objectName: "preferencesRetryButton"
                    text: qsTr("Retry")
                    symbol: "refresh"
                    enabled: !hicsPreferences.busy
                    onClicked: hicsPreferences.initialize()
                }
            }
        }
        Rectangle {
            id: downloadOffer
            objectName: "webDownloadOffer"
            property string webUrl: ""
            Layout.fillWidth: true
            Layout.leftMargin: Theme.medium
            Layout.rightMargin: Theme.medium
            implicitHeight: downloadActions.implicitHeight + Theme.spaceM * 2
            color: Theme.primaryContainer
            radius: Theme.radiusMedium
            visible: downloadOffer.webUrl.length > 0
            RowLayout {
                id: downloadActions
                anchors.fill: parent
                anchors.margins: Theme.spaceM
                Label {
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    elide: Text.ElideMiddle
                    textFormat: Text.PlainText
                    color: Theme.onPrimaryContainer
                    text: Format.webHost(downloadOffer.webUrl)
                }
                ToolbarButton {
                    objectName: "openWebDownload"
                    text: qsTr("Download in browser")
                    symbol: "download"
                    contentColor: Theme.onPrimaryContainer
                    onClicked: {
                        const url = downloadOffer.webUrl;
                        downloadOffer.webUrl = "";
                        if (!Format.openWebDrop(url))
                            trashErrorBanner.show(qsTr("Could not open the browser."));
                    }
                }
                ToolbarButton {
                    text: qsTr("Close")
                    symbol: "close"
                    compact: true
                    contentColor: Theme.onPrimaryContainer
                    onClicked: downloadOffer.webUrl = ""
                }
            }
        }
        Rectangle {
            id: trashErrorBanner
            objectName: "trashErrorBanner"
            // The banner is a surface of the window, so it keeps the window's own inset:
            // `anchors.margins` on the parent ColumnLayout does not constrain a Layout child,
            // and the banner therefore ran flush to the edges and past the window's rounded
            // corners. The margins below apply the same inset to the surface itself.
            Layout.fillWidth: true
            Layout.leftMargin: Theme.medium
            Layout.rightMargin: Theme.medium
            visible: false
            implicitHeight: errorContents.implicitHeight + Theme.spaceL * 2
            color: Theme.mErrorContainer
            radius: Theme.radiusMedium
            property string reviewOp: ""
            function retireReviewNotice() {
                if (window.completionTarget?.review) {
                    window.completionTarget = null;
                    desktopProgress.invalidateCompletion();
                }
            }
            onVisibleChanged: if (!visible)
                                  retireReviewNotice()
            function show(message, op) {
                if (op !== reviewOp)
                    retireReviewNotice();
                reviewOp = op || "";
                if (reviewOp && reviewOp !== "desktop" && window.completionTarget?.review
                        !== reviewOp) {
                    window.pendingMoveNotice = null;
                    window.completionTarget = {
                        review: reviewOp
                    };
                    desktopProgress.complete(window.title, qsTranslate("RecoveryDialog",
                                                                       "Review required"), qsTr(
                                                 "Operation journal"), "", false);
                }
                trashErrorLabel.text = message;
                visible = true;
                window.announceError(message);
            }
            ColumnLayout {
                id: errorContents
                anchors.centerIn: parent
                width: Math.max(0, parent.width - Theme.spaceL * 2)
                spacing: Theme.spaceM
                Label {
                    id: trashErrorLabel
                    objectName: "trashErrorLabel"
                    Layout.fillWidth: true
                    color: Theme.mOnErrorContainer
                    textFormat: Text.PlainText
                    wrapMode: Text.WrapAtWordBoundaryOrAnywhere
                    maximumLineCount: 4
                    elide: Text.ElideRight
                    font.family: Theme.fontFamily
                }
                RowLayout {
                    Layout.fillWidth: true
                    ToolbarButton {
                        visible: trashErrorBanner.reviewOp !== "desktop"
                        objectName: "errorOperationJournal"
                        contentColor: Theme.mOnErrorContainer
                        text: qsTr("Operation journal")
                        symbol: "history"
                        onClicked: recoveryDialog.openReview(trashErrorBanner.reviewOp)
                    }
                    Item {
                        Layout.fillWidth: true
                    }
                    ToolbarButton {
                        objectName: "closeOperationError"
                        contentColor: Theme.mOnErrorContainer
                        text: qsTr("Close")
                        symbol: "close"
                        compact: true
                        onClicked: trashErrorBanner.visible = false
                    }
                }
            }
        }
        ExtractionPanel {
            id: extraction
            onRetireNotice: {
                if (window.completionTarget?.archive) {
                    window.completionTarget = null;
                    desktopProgress.invalidateCompletion();
                }
            }
            onFinished: (folder, operation, description) => {
                window.completionTarget = {
                    archive: true,
                    folder: folder,
                    extractionOp: operation
                };
                desktopProgress.complete(window.title, description, folder ? qsTr("Open folder") :
                                                                             "", qsTranslate(
                                             "ExtractionPanel", "Undo"), !!operation);
            }
            owner: primaryFolder
            onNavigate: uri => window.activeFileView.navigateTo(uri)
        }
        ToolbarButton {
            objectName: "copyRestore"
            Layout.fillWidth: true
            visible: copyDialog.minimized && !copyDialog.visible
            enabled: !window.anyModalOpen
            symbol: copyDialog.reportJob.busy ? "content_copy" : copyDialog.report.failed
                                                ? "warning" : "history"
            text: copyDialog.reportJob.busy ?
                      //: %1 is the current count or position, %Ln the total number of entries.
                      qsTr("Copying %1 of %Ln · Show details", "", Number(copyDialog.report.total)
                           || 0).arg(Format.number(copyDialog.report.processed)) : qsTr(
                          "Copy report · Show details")
            contentColor: Theme.onPrimaryContainer
            background: Rectangle {
                radius: Theme.radiusLarge
                color: Theme.primaryContainer
                border.color: parent.activeFocus ? Theme.focusRingColor : "transparent"
                border.width: Theme.focusStrokeWidth
            }
            onClicked: {
                copyDialog.returnFocusItem = window.activeFileView;
                copyDialog.open();
            }
        }
        ToolbarButton {
            objectName: "cancelQueuedDrops"
            visible: window.dropQueue.length > 0
            text: qsTr("Cancel queued drops")
            symbol: "cancel"
            onClicked: {
                window.dropQueue = [];
                pasteJob.cancelDrops();
            }
        }
        ColumnLayout {
            Layout.fillWidth: true
            visible: fileClipboardReader.busy || pasteJob.busy || window.pasteReport.total > 0 || (
                         window.pasteReport.error || "").length > 0
            Label {
                objectName: "pasteStatusLabel"
                Layout.fillWidth: true
                text: window.pasteView ? qsTr("Reading clipboard…") : pasteJob.busy ?
                                             //: %1 is the current count or position, %Ln the total number of entries.
                                             qsTr("Paste: %1 of %Ln", "", Number(
                                                      window.pasteReport.total || 0) || 0).arg(
                                                 Format.number(window.pasteReport.processed || 0)) :
                                             //: %1 moved, %2 skipped, %3 failed, %4 warnings, %5 not processed.
                                             qsTr("Moved: %1 · Skipped: %2 · Errors: %3 · Warnings: %4 · Pending: %5").arg(
                                                 Format.number(window.pasteReport.copied || 0)).arg(
                                                 Format.number(window.pasteReport.skipped || 0)).arg(
                                                 Format.number(window.pasteReport.failed || 0)).arg(
                                                 Format.number(window.pasteReport.warnings
                                                               || 0)).arg(Format.number(Math.max(0,
                                                                                                 window.pasteReport.total
                                                                                                 - window.pasteReport.processed)))
                color: Theme.mOnSurfaceVariant
                wrapMode: Text.Wrap
            }
            Label {
                objectName: "pasteErrorLabel"
                Layout.fillWidth: true
                visible: text.length > 0
                text: window.pasteReport.error || ""
                maximumLineCount: 3
                elide: Text.ElideRight
                HoverHandler {
                    id: pasteErrorHover
                }
                ToolTip.visible: pasteErrorHover.hovered
                ToolTip.text: text
                color: Theme.error
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
            }
            ScrollView {
                Layout.fillWidth: true
                Layout.preferredHeight: Math.min(Theme.scaled(120), pasteRows.implicitHeight)
                visible: (window.pasteReport.rows || []).length > 0
                clip: true
                contentWidth: availableWidth
                ColumnLayout {
                    id: pasteRows
                    width: parent.width
                    Repeater {
                        model: (window.pasteReport.rows || []).slice(0, 200)
                        Label {
                            required property var modelData
                            Layout.fillWidth: true
                            //: %1 is the leading label or value, %2 its accompanying detail. Localize the separator.
                            text: Format.pair(qsTr("%1: %2"), modelData.name || "",
                                              modelData.detail || modelData.status || "")
                            textFormat: Text.PlainText
                            wrapMode: Text.Wrap
                            maximumLineCount: 3
                            elide: Text.ElideRight
                            color: Theme.mOnSurfaceVariant
                        }
                    }
                }
            }
            ToolbarButton {
                objectName: "cancelPasteButton"
                visible: pasteJob.busy || fileClipboardReader.busy
                text: qsTr("Cancel")
                compact: true
                onClicked: {
                    if (window.pasteView)
                        window.cancelPasteRead();
                    else
                        pasteJob.cancel();
                }
            }
        }
        Label {
            Layout.fillWidth: true
            objectName: "activationErrorLabel"
            visible: activation.associationFailed || activation.preparationError.length > 0
                     || activation.portalError.length > 0
            text: activation.associationFailed ? qsTr(
                                                     "Application started, but the default could not be saved.") :
                                                 activation.preparationError
                                                 || activation.portalError
            textFormat: Text.PlainText
            wrapMode: Text.Wrap
            color: Theme.error
            Accessible.role: Accessible.AlertMessage
        }
        RowLayout {
            visible: activation.preparing || activation.portalBusy
            Layout.fillWidth: true
            Label {
                text: qsTr("Opening file…")
                color: Theme.mOnSurfaceVariant
                Layout.fillWidth: true
            }
            ToolbarButton {
                text: qsTr("Cancel")
                onClicked: {
                    activation.cancel();
                    activeFileView.forceActiveFocus();
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            visible: window.selectionStatusModel.trashing
            Label {
                Layout.fillWidth: true
                color: Theme.mOnSurfaceVariant
                //: The numerus argument counts entries in this operation or view. Use the plural forms of the target language.
                text: qsTr("Processing %n items", "", window.selectionStatusModel.trashTotal)
                wrapMode: Text.Wrap
            }
            ToolbarButton {
                objectName: "cancelMutation"
                text: qsTr("Cancel")
                symbol: "close"
                onClicked: window.selectionStatusModel.cancelTrash()
            }
        }
        Label {
            id: mutationSummary
            objectName: "mutationSummary"
            visible: mutationLifetime.running
            Layout.fillWidth: true
            horizontalAlignment: Text.AlignHCenter
            color: Theme.mOnSurfaceVariant
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
            Accessible.role: Accessible.StaticText
            Timer {
                id: mutationLifetime
                interval: 8000
            }
        }
        Label {
            objectName: "retainedSelectionNotice"
            Layout.fillWidth: true
            visible: window.selectionStatusView.offProjectionSelectionCount > 0
            //: The numerus argument counts entries in this operation or view. Use the plural forms of the target language.
            text: qsTr(
                      "Selected outside this view: %Ln. Actions affect visible selected items only.",
                      "", Number(window.selectionStatusView.offProjectionSelectionCount) || 0)
            textFormat: Text.PlainText
            wrapMode: Text.Wrap
            font.family: Theme.fontFamily
            font.pointSize: Theme.bodySmallPointSize
            color: Theme.mOnSurfaceVariant
            Accessible.role: Accessible.StaticText
        }
        ToolbarButton {
            objectName: "clearAllSelectionButton"
            visible: window.selectionStatusView.retainedSelectionCount > 0
            Layout.maximumWidth: parent.width
            text: qsTr("Clear all selection")
            symbol: "deselect"
            wrapText: true
            font.family: Theme.fontFamily
            font.pointSize: Theme.bodySmallPointSize
            onClicked: window.selectionStatusView.clearVisibleSelection()
        }
        Label {
            objectName: "vimStatus"
            visible: window.vimMode
            text: qsTr("-- VIM -- · Esc to exit")
            color: Theme.primary
            font.family: Theme.fontFamily
            font.bold: true
        }
        RowLayout {
            id: statusBar
            objectName: "statusBar"
            Layout.fillWidth: true
            spacing: Theme.small
            Label {
                objectName: "statusLabel"
                // The status line may be elided; the pseudolocale probe asserts `truncated`
                // is false at the default width (REQ-I18N-042).
                readonly property bool truncated: contentWidth > width + 1
                readonly property string transientText: window.selectionStatusView.typeAheadStatus
                                                        || (window.selectionStatusModel.busy ? qsTr(
                                                                                                   "Reading folder…") :
                                                                                               window.selectionStatusModel.clipboardBusy
                                                                                               ? qsTr("Preparing clipboard…") :
                                                                                                 window.selectionStatusModel.sorting
                                                                                                 ? qsTr("Sorting…") :
                                                                                                   window.selectionStatusModel.refreshing
                                                                                                   ? qsTr("Refreshing folder…") :
                                                                                                     "")
                readonly property string selectionText: window.selectionStatusModel.watchMechanism
                                                        === "polling" ?
                                                            //: %1 is the current count or position, %Ln the total number of entries.
                                                            qsTr("Selected: %1 of %Ln · auto-refresh by polling",
                                                                 "", Number(
                                                                     window.selectionStatusView.statusTotal)
                                                                 || 0).arg(Format.number(
                                                                               window.selectionStatusView.selectionCount)) :
                                                            //: %1 is the current count or position, %Ln the total number of entries.
                                                            qsTr("Selected: %1 of %Ln", "", Number(
                                                                     window.selectionStatusView.statusTotal)
                                                                 || 0).arg(Format.number(
                                                                               window.selectionStatusView.selectionCount))
                Layout.fillWidth: true
                textFormat: Text.PlainText
                elide: Text.ElideRight
                // REQ-VIEW-114: the selected count stays visible next to transient messages.
                //: %1 is the leading label or value, %2 its accompanying detail. Localize the separator.
                text: transientText.length ? Format.pair(qsTr("%1: %2"), transientText,
                                                         selectionText) : selectionText
                color: Theme.mOnSurfaceVariant
            }
            ToolbarButton {
                objectName: "typeAheadPreviousMatch"
                text: qsTr("Previous match")
                toolTipText: text + "  " + Accessible.description
                //: %1 is a literal keyboard shortcut, for example Shift+F3.
                Accessible.description: qsTr("Keyboard shortcut: %1").arg("Shift+F3")
                symbol: mirrored ? "chevron_right" : "chevron_left"
                compact: true
                focusPolicy: Qt.NoFocus // Mouse activation must not clear the view's prefix.
                visible: window.selectionStatusView.typeAheadText.length > 0
                enabled: visible && window.selectionStatusView.activeFocus && !window.anyModalOpen
                         && !window.selectionStatusView.typeAheadComposing &&
                         !window.selectionStatusView.newFolderEditing &&
                         !window.selectionStatusModel.busy && !window.selectionStatusModel.sorting
                onClicked: window.selectionStatusView.searchPrefix(false, true, true)
            }
            ToolbarButton {
                objectName: "typeAheadNextMatch"
                text: qsTr("Next match")
                toolTipText: text + "  " + Accessible.description
                //: %1 is a literal keyboard shortcut, for example F3.
                Accessible.description: qsTr("Keyboard shortcut: %1").arg("F3")
                symbol: mirrored ? "chevron_left" : "chevron_right"
                compact: true
                focusPolicy: Qt.NoFocus
                visible: window.selectionStatusView.typeAheadText.length > 0
                enabled: visible && window.selectionStatusView.activeFocus && !window.anyModalOpen
                         && !window.selectionStatusView.typeAheadComposing &&
                         !window.selectionStatusView.newFolderEditing &&
                         !window.selectionStatusModel.busy && !window.selectionStatusModel.sorting
                onClicked: window.selectionStatusView.searchPrefix(false, true, false)
            }
            Label {
                objectName: "statusSelectionSize"
                visible: window.selectionStatusModel !== null
                textFormat: Text.PlainText
                elide: Text.ElideRight
                Layout.maximumWidth: Math.max(Theme.scaled(80), window.width * 0.28)
                //: %1 is a localized storage amount including the unit.
                text: qsTranslate("CopyReportDialog", "Data size: %1").arg(Format.dataSizeText(
                                                                               window.selectionStatusView.selectionSizeBytes
                                                                               || "0"))
                color: Theme.mOnSurfaceVariant
            }
            Label {
                objectName: "statusFreeSpace"
                visible: text.length > 0 && (window.selectionStatusModel.volumeFreeBytes
                                             || "").length > 0
                textFormat: Text.PlainText
                elide: Text.ElideRight
                Layout.maximumWidth: Math.max(Theme.scaled(80), window.width * 0.28)
                //: %1 is a localized storage amount including the unit.
                text: qsTranslate("StorageDialog", "Available ≈ %1").arg(Format.dataSizeText(
                                                                             window.selectionStatusModel.volumeFreeBytes
                                                                             || ""))
                color: Theme.mOnSurfaceVariant
            }
        }
    }
    // Preserve the shared button's focus/hover/pressed and reduced-motion
    // behavior; its foreground follows this error surface's semantic role.
    component NoticeButton: ToolbarButton {
        id: noticeButton
        width: Math.min(implicitWidth, parent.width)
        wrapText: true
        contentColor: checked ? Theme.mOnPrimaryContainer : Theme.mOnErrorContainer
        font.pointSize: Theme.bodySmallPointSize
        font.variableAxes: ({
                                "opsz": Theme.bodySmallPointSize
                            })
        onActiveFocusChanged: if (activeFocus)
                                  viewStateNoticeScroll.reveal(this)
    }
    TapHandler {
        enabled: !window.anyModalOpen
        acceptedButtons: Qt.BackButton
        onTapped: activeFileView.navigateBack()
    }
    TapHandler {
        enabled: !window.anyModalOpen
        acceptedButtons: Qt.ForwardButton
        onTapped: activeFileView.navigateForward()
    }
    Shortcut {
        sequences: ["Ctrl+=", "Ctrl++"]
        enabled: !activeFileView.newFolderEditing && !activeFileView.activeFocus &&
                 !window.anyModalOpen
        onActivated: registry.dispatch("zoomIn")
    }
    Shortcut {
        sequence: "Ctrl+-"
        enabled: !activeFileView.newFolderEditing && !activeFileView.activeFocus &&
                 !window.anyModalOpen
        onActivated: registry.dispatch("zoomOut")
    }
    Shortcut {
        sequence: "Ctrl+0"
        enabled: !activeFileView.newFolderEditing && !activeFileView.activeFocus &&
                 !window.anyModalOpen
        onActivated: registry.dispatch("zoomReset")
    }
    Shortcut {
        sequence: "Ctrl+Shift+E"
        autoRepeat: false
        enabled: window.focusNavigationAllowed && !activeFileView.renamingEntry &&
                 !activeFileView.typeAheadText.length && activeFileView.activeFocus
        onActivated: registry.dispatch("extractHere")
    }
    // REQ-KBD-046: Ctrl+Shift+E is reserved for archive extraction; split uses Ctrl+Alt+E.
    Shortcut {
        sequences: window.keysFor("split", ["Ctrl+Alt+E"])
        enabled: !activeFileView.newFolderEditing && !window.anyModalOpen
        onActivated: registry.dispatch("split")
    }
    Shortcut {
        sequence: "Ctrl+H"
        enabled: !activeFileView.newFolderEditing && !activeFileView.activeFocus &&
                 !window.anyModalOpen && !folder.sorting && !folder.refreshing
        onActivated: registry.dispatch("hidden")
    }
    Shortcut {
        sequences: window.keysFor("sort", ["Ctrl+Shift+L"])
        enabled: !activeFileView.newFolderEditing && activeFileView.activeFocus &&
                 !window.anyModalOpen && !folder.busy && !folder.sorting && !folder.refreshing
        onActivated: registry.dispatch("sort")
    }
    Shortcut {
        sequences: window.keysFor("icons", ["Ctrl+1"])
        enabled: !activeFileView.newFolderEditing && activeFileView.activeFocus &&
                 !window.anyModalOpen
        onActivated: registry.dispatch("icons")
    }
    Shortcut {
        sequences: window.keysFor("columns", ["Ctrl+3"])
        enabled: !activeFileView.newFolderEditing && activeFileView.activeFocus &&
                 !window.anyModalOpen
        onActivated: registry.dispatch("columns")
    }
    Shortcut {
        sequences: window.keysFor("gallery", ["Ctrl+5"])
        enabled: !activeFileView.newFolderEditing && activeFileView.activeFocus &&
                 !window.anyModalOpen
        onActivated: registry.dispatch("gallery")
    }
    Shortcut {
        sequences: window.keysFor("tree", ["Ctrl+4"])
        enabled: !activeFileView.newFolderEditing && activeFileView.activeFocus &&
                 !window.anyModalOpen
        onActivated: registry.dispatch("tree")
    }
    Shortcut {
        sequences: window.keysFor("list", ["Ctrl+2"])
        enabled: !activeFileView.newFolderEditing && activeFileView.activeFocus &&
                 !window.anyModalOpen
        onActivated: registry.dispatch("list")
    }
    Shortcut {
        sequence: "Alt+Return"
        enabled: !activeFileView.newFolderEditing && activeFileView.activeFocus &&
                 !window.anyModalOpen
        onActivated: window.showProperties()
    }
    Shortcut {
        sequence: "Alt+Left"
        enabled: !activeFileView.newFolderEditing && !window.anyModalOpen
        onActivated: activeFileView.navigateBack()
    }
    Shortcut {
        sequence: "Alt+Right"
        enabled: !activeFileView.newFolderEditing && !window.anyModalOpen
        onActivated: activeFileView.navigateForward()
    }
    Shortcut {
        sequence: "Alt+Up"
        enabled: !activeFileView.newFolderEditing && !window.anyModalOpen &&
                 !widePlaces.navigationItem.activeFocus &&
                 !narrowPlacesSidebar.navigationItem.activeFocus
        onActivated: activeFileView.navigateUp()
    }
    Shortcut {
        sequences: window.keysFor("address", ["Ctrl+L"])
        enabled: !activeFileView.newFolderEditing && !window.anyModalOpen
        onActivated: registry.dispatch("address")
    }
    Shortcut {
        sequences: window.keysFor("focusNext", ["F6", "Ctrl+Alt+PgDown"])
        enabled: !activeFileView.newFolderEditing && window.focusNavigationAllowed
        onActivated: registry.dispatch("focusNext")
    }
    Shortcut {
        sequences: window.keysFor("focusPrevious", ["Shift+F6", "Ctrl+Alt+PgUp"])
        enabled: !activeFileView.newFolderEditing && window.focusNavigationAllowed
        onActivated: registry.dispatch("focusPrevious")
    }
    Shortcut {
        sequences: window.keysFor("filter", ["Ctrl+F"])
        enabled: !window.anyModalOpen && !activeFileView.newFolderEditing
        onActivated: registry.dispatch("filter")
    }
    Shortcut {
        sequences: window.keysFor("search", ["Ctrl+Shift+F"])
        enabled: !window.anyModalOpen && !activeFileView.newFolderEditing
        onActivated: registry.dispatch("search")
    }
    StorageDialog {
        id: storageDialog
        onNavigate: uri => {
            if (owner && owner.visible)
                owner.navigateTo(uri);
        }
    }
    SearchDialog {
        id: searchDialog
        onReveal: (view, hit) => {
            if (!view || view !== window.activeFileView)
                return;
            if (filterBar.visible)
                filterBar.close();
            view.revealSearchHit(hit);
        }
    }
    BatchRenameModel {
        id: batchRenameModel
        objectName: "batchRenameModel"
        onCanUndoChanged: if (!busy)
                              window.publishMoveNotice()
        onMoveConflict: path => {
            undoConflict.path = path;
            undoConflict.open();
        }
        onDirectoryChanged: directory => window.refreshPublishedFolder(directory)
    }
    Shortcut {
        sequences: window.keysFor("pattern", ["Ctrl+Shift+S"])
        autoRepeat: false
        enabled: !window.anyModalOpen && window.activeFileView.activeFocus &&
                 !window.activeFileView.newFolderEditing &&
                 !window.activeFileView.typeAheadComposing && !address.inputMethodComposing
        onActivated: registry.dispatch("pattern")
    }
    Dialog {
        id: patternDialog
        objectName: "patternDialog"
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(484, parent.width - Theme.space2XL)
        padding: Theme.spaceL
        modal: true
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
        property FolderModel source: null
        property bool tree: false
        property int action: 0
        property int failure: 0
        property bool pending: false
        // REQ-UX-023: the "Select by pattern" field uses the product-owned
        // bounded async clipboard policy.
        FilenamePastePolicy {
            id: patternPaste
            target: patternText
            plainText: true
            blocked: patternDialog.pending
        }
        function begin() {
            if (visible || window.anyModalOpen)
                return;
            patternPaste.invalidateScope();
            source = window.activeFileView.activeDirectoryModel;
            tree = window.activeFileView.treeActive;
            failure = 0;
            action = 0;
            patternText.text = "*";
            open();
        }
        function submit() {
            if (pending || !patternText.text.length || patternText.inputMethodComposing)
                return;
            if (source !== window.activeFileView.activeDirectoryModel || tree
                    !== window.activeFileView.treeActive) {
                failure = 2;
                return;
            }
            pending = true;
            failure = 0;
            source.selectPattern(patternText.text, action, tree);
        }
        onOpened: {
            patternText.forceActiveFocus();
            patternText.selectAll();
        }
        onAboutToHide: patternPaste.invalidateScope()
        onClosed: {
            patternPaste.invalidateScope();
            if (source)
                source.cancelPattern();
            source = null;
            pending = false;
            window.activeFileView.forceActiveFocus();
        }
        Connections {
            target: patternDialog.source
            function onPatternFinished(status) {
                patternDialog.pending = false;
                patternDialog.failure = status;
                if (!status)
                    patternDialog.close();
                else
                    patternText.forceActiveFocus();
            }
        }
        background: Rectangle {
            color: Theme.surfaceContainerHigh
            radius: Theme.radiusLarge
            border.color: Theme.outline
        }
        contentItem: ColumnLayout {
            spacing: Theme.spaceM
            Label {
                text: qsTr("Select by pattern")
                color: Theme.mOnSurface
                font.pixelSize: Theme.fontLarge
                font.family: Theme.fontFamily
                wrapMode: Text.Wrap
                Layout.fillWidth: true
            }
            TextField {
                id: patternText
                objectName: "selectionPattern"
                ContextMenu.menu: TextPasteMenu {
                    editor: patternText
                    policy: patternPaste
                }
                Layout.fillWidth: true
                implicitHeight: Math.max(Theme.touchTargetSize, Theme.scaled(48))
                Accessible.name: qsTr("File name pattern")
                Accessible.description: patternNote.text
                readOnly: patternDialog.pending
                maximumLength: 4096
                selectByMouse: true
                padding: Theme.spaceM
                color: Theme.mOnSurface
                font.family: Theme.fontFamily
                selectionColor: Theme.primaryContainer
                selectedTextColor: Theme.mOnPrimaryContainer
                background: Rectangle {
                    color: Theme.surfaceContainer
                    radius: Theme.radiusMedium
                    border.width: patternText.activeFocus ? Theme.focusStrokeWidth : 1
                    border.color: patternDialog.failure ? Theme.mError : patternText.activeFocus
                                                          ? Theme.focusRingColor : Theme.outline
                }
                onTextEdited: patternDialog.failure = 0
                onAccepted: patternDialog.submit()
            }
            TextPasteStatus {
                objectName: "patternPasteStatus"
                policy: patternPaste
            }
            Label {
                id: patternNote
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                color: patternDialog.failure ? Theme.mError : Theme.mOnSurfaceVariant
                text: patternDialog.failure === 1 ? qsTr(
                                                        "Check the pattern. The selection has not changed.") :
                                                    patternDialog.failure === 2 ? qsTr(
                                                                                      "The file list changed. Try again.") :
                                                                                  qsTr("Examples: *.txt, photo-?.{jpg,png}, [a-z]*")
            }
            GridLayout {
                Layout.fillWidth: true
                columns: width < Theme.space2XL * 12 ? 1 : 3
                columnSpacing: Theme.spaceXS
                rowSpacing: Theme.spaceXS
                Repeater {
                    model: [qsTr("Replace selection"), qsTr("Add"), qsTr("Subtract")]
                    delegate: ToolbarButton {
                        required property int index
                        required property string modelData
                        objectName: "patternOption" + index
                        text: modelData
                        checked: patternDialog.action === index
                        enabled: !patternDialog.pending
                        wrapText: true
                        Layout.fillWidth: true
                        Layout.preferredWidth: index === 0 ? Theme.scaled(160) : Theme.scaled(96)
                        onClicked: patternDialog.action = index
                    }
                }
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                ToolbarButton {
                    text: qsTr("Cancel")
                    onClicked: patternDialog.close()
                }
                ToolbarButton {
                    objectName: "patternApply"
                    text: qsTr("Select")
                    symbol: "check"
                    enabled: !patternDialog.pending && patternText.text.length > 0
                    onClicked: patternDialog.submit()
                }
            }
        }
    }
    Dialog {
        id: undoConflict
        objectName: "undoMoveConflict"
        closePolicy: Popup.CloseOnEscape
        property string path: ""
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        width: Math.min(520, parent.width - Theme.space2XL)
        padding: Theme.space2XL
        onOpened: undoClose.forceActiveFocus()
        onClosed: window.activeFileView.forceActiveFocus()
        background: Rectangle {
            color: Theme.surfaceContainerHigh
            radius: Theme.radiusLarge
            border.color: Theme.outline
        }
        contentItem: ColumnLayout {
            spacing: Theme.spaceM
            Label {
                text: qsTr("Original name is in use")
                color: Theme.mOnSurface
                font.pixelSize: Theme.fontLarge
                wrapMode: Text.Wrap
                Layout.fillWidth: true
            }
            Label {
                text: undoConflict.path
                textFormat: Text.PlainText
                color: Theme.mOnSurfaceVariant
                wrapMode: Text.WrapAnywhere
                maximumLineCount: 4
                elide: Text.ElideMiddle
                Layout.fillWidth: true
            }
            Label {
                text: qsTr("Both items were kept. Free the original name and try undo again.")
                color: Theme.mOnSurface
                wrapMode: Text.Wrap
                Layout.fillWidth: true
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                ToolbarButton {
                    id: undoClose
                    text: qsTr("Close")
                    onClicked: undoConflict.close()
                }
                ToolbarButton {
                    objectName: "undoMoveRetry"
                    text: qsTr("Try again")
                    enabled: batchRenameModel.canUndo && batchRenameModel.moveUndo &&
                             !batchRenameModel.busy
                    onClicked: {
                        undoConflict.close();
                        Qt.callLater(batchUndoBar.undo);
                    }
                }
            }
        }
    }
    BatchRenameDialog {
        id: batchRenameDialog
        renameModel: batchRenameModel
    }
    BatchUndoBar {
        id: batchUndoBar
        outcome: batchRenameDialog.report.outcome || ""
        renameModel: batchRenameModel
        blocked: window.anyModalOpen || window.activeFileView.contextMenuShowing
        returnFocusItem: window.activeFileView
        anchors.horizontalCenter: parent.horizontalCenter
        width: Math.min(640, mainLayout.width)
        y: Math.max(0, mainLayout.y + panelRow.y + panelRow.height - height - Theme.spaceM)
    }
    Connections {
        target: window.activeFileView
        function onSearchEverywhere(query) {
            searchDialog.everywhere = true;
            searchDialog.showFor(window.activeFileView, query);
        }
        function onBatchUndoRequested() {
            batchUndoBar.undo();
        }
        function onBatchRenameRequested(sources, owner) {
            batchRenameDialog.showFor(sources, window.activeFileView, owner.location);
        }
        function onNewTabRequested(row) {
            const model = window.activeFileView.activeDirectoryModel;
            if (model)
                window.middleTab(model.rowUri(row), model.isDirectoryRow(row));
        }
        function onNewTabUriRequested(uri, directory) {
            window.middleTab(uri, directory);
        }
    }
    Shortcut {
        sequence: "Ctrl+Z"
        autoRepeat: false
        enabled: batchRenameModel.canUndo && !batchRenameModel.busy && !batchUndoBar.blocked && (
                     activeFileView.activeFocus || batchUndoBar.actionFocused) &&
                 !activeFileView.newFolderEditing && !activeFileView.typeAheadComposing &&
                 !activeFileView.typeAheadText.length
        onActivated: registry.dispatch("undo")
    }
    Shortcut {
        sequence: "Ctrl+Shift+Z"
        autoRepeat: false
        enabled: batchRenameModel.canRedo && !batchRenameModel.busy && !batchUndoBar.blocked && (
                     activeFileView.activeFocus || batchUndoBar.actionFocused) &&
                 !activeFileView.newFolderEditing && !activeFileView.typeAheadComposing &&
                 !activeFileView.typeAheadText.length
        onActivated: registry.dispatch("redo")
    }
    Shortcut {
        sequence: "Ctrl+Y"
        autoRepeat: false
        enabled: batchRenameModel.canRedo && !batchRenameModel.busy && !batchUndoBar.blocked && (
                     activeFileView.activeFocus || batchUndoBar.actionFocused) &&
                 !activeFileView.newFolderEditing && !activeFileView.typeAheadComposing &&
                 !activeFileView.typeAheadText.length
        onActivated: registry.dispatch("redo")
    }
    Shortcut {
        sequences: window.keysFor("batchRename", ["Ctrl+Shift+R"])
        autoRepeat: false
        enabled: activeFileView.activeFocus && activeFileView.selectionCount > 1 &&
                 !window.anyModalOpen && !folder.busy && !folder.creatingDirectory &&
                 !activeFileView.newFolderEditing && !activeFileView.typeAheadComposing &&
                 !activeFileView.typeAheadText.length
        onActivated: registry.dispatch("batchRename")
    }
    Shortcut {
        sequence: "Ctrl+Shift+V"
        autoRepeat: false
        enabled: activeFileView.activeFocus && activeFileView.selectionCount === 1
                 && activeFileView.pasteEnabled && !window.anyModalOpen && !folder.busy &&
                 !folder.creatingDirectory && !activeFileView.newFolderEditing &&
                 !activeFileView.typeAheadComposing && !activeFileView.typeAheadText.length
        onActivated: activeFileView.pasteIntoSelectedFolder()
    }
    Shortcut {
        sequence: "Ctrl+Shift+Enter"
        autoRepeat: false
        enabled: activeFileView.activeFocus && activeFileView.selectionCount === 1 &&
                 !window.anyModalOpen && !folder.busy && !folder.creatingDirectory &&
                 !activeFileView.newFolderEditing && !activeFileView.typeAheadComposing &&
                 !activeFileView.typeAheadText.length
        onActivated: registry.dispatch("openNewWindow")
    }
    Shortcut {
        sequence: "Ctrl+Alt+Enter"
        autoRepeat: false
        enabled: activeFileView.activeFocus && activeFileView.selectionCount === 1 &&
                 !window.anyModalOpen && !folder.busy && !folder.creatingDirectory &&
                 !activeFileView.newFolderEditing && !activeFileView.typeAheadComposing &&
                 !activeFileView.typeAheadText.length
        onActivated: registry.dispatch("openOtherPane")
    }
    Shortcut {
        sequences: window.keysFor("view.terminal", ["Shift+F4", "Ctrl+Alt+T"])
        autoRepeat: false
        enabled: activeFileView.activeFocus && !window.anyModalOpen && !folder.busy &&
                 !folder.creatingDirectory && !activeFileView.newFolderEditing &&
                 !activeFileView.typeAheadComposing && !activeFileView.typeAheadText.length
        onActivated: registry.dispatch("showTerminal")
    }
    Shortcut {
        sequence: "Ctrl+Enter"
        autoRepeat: false
        enabled: activeFileView.activeFocus && activeFileView.selectionCount === 1 &&
                 !window.anyModalOpen && !folder.busy && !folder.creatingDirectory &&
                 !activeFileView.newFolderEditing && !activeFileView.typeAheadComposing &&
                 !activeFileView.typeAheadText.length
        onActivated: registry.dispatch("openNewTab")
    }
    // REQ-KBD-046: the action registry advertises these chords; they own the same
    // window scope as the other view commands and are disabled while a modal or editor owns input.
    Shortcut {
        sequences: window.keysFor("newTab", ["Ctrl+T"])
        autoRepeat: false
        enabled: !window.anyModalOpen && !folder.busy && !folder.creatingDirectory &&
                 !activeFileView.newFolderEditing && !activeFileView.typeAheadComposing &&
                 !address.inputMethodComposing
        onActivated: registry.dispatch("newTab")
    }
    Shortcut {
        sequences: window.keysFor("closeTab", ["Ctrl+W"])
        autoRepeat: false
        enabled: !window.anyModalOpen && window.canCloseTab && !activeFileView.newFolderEditing &&
                 !activeFileView.typeAheadComposing && !address.inputMethodComposing
        onActivated: registry.dispatch("closeTab")
    }
    Shortcut {
        sequences: window.keysFor("nextTab", ["Ctrl+Tab"])
        autoRepeat: false
        enabled: !window.anyModalOpen && !folder.busy && !folder.creatingDirectory &&
                 !activeFileView.newFolderEditing && !activeFileView.typeAheadComposing &&
                 !address.inputMethodComposing
        onActivated: registry.dispatch("nextTab")
    }
    Shortcut {
        sequences: window.keysFor("previousTab", ["Ctrl+Shift+Tab"])
        autoRepeat: false
        enabled: !window.anyModalOpen && !folder.busy && !folder.creatingDirectory &&
                 !activeFileView.newFolderEditing && !activeFileView.typeAheadComposing &&
                 !address.inputMethodComposing
        onActivated: registry.dispatch("previousTab")
    }
    Shortcut {
        sequences: window.keysFor("openWith", ["Ctrl+Shift+O"])
        autoRepeat: false
        enabled: activeFileView.activeFocus && activeFileView.selectionCount > 0 &&
                 !window.anyModalOpen && !folder.busy && !folder.creatingDirectory &&
                 !activeFileView.newFolderEditing && !activeFileView.typeAheadComposing &&
                 !activeFileView.typeAheadText.length
        onActivated: registry.dispatch("openWith")
    }
    Shortcut {
        sequences: window.keysFor("view.rename", ["F2", "Ctrl+Alt+R"])
        autoRepeat: false
        enabled: !activeFileView.newFolderEditing && activeFileView.activeFocus &&
                 !window.anyModalOpen && !folder.busy && !folder.creatingDirectory
                 && activeFileView.selectionCount > 0 && !activeFileView.typeAheadComposing
        onActivated: registry.dispatch("rename")
    }
    // Shared by menu/toolbar, keyboard routes and the palette. Keep callbacks late-bound
    // to the current pane, and re-check availability when a command is dispatched.
    property bool beforeFullScreenMaximized: false
    function toggleFullScreen() {
        if (visibility === Window.FullScreen) {
            if (beforeFullScreenMaximized)
                showMaximized();
            else
                showNormal();
        } else {
            beforeFullScreenMaximized = visibility === Window.Maximized;
            showFullScreen();
        }
    }
    Shortcut {
        sequences: window.keysFor("fullscreen", window.fullscreenKeys)
        autoRepeat: false
        enabled: window.focusNavigationAllowed
        onActivated: registry.dispatch("fullscreen")
    }
    component ActionRegistry: QtObject {
        objectName: "actionRegistry"
        property var providerActions: []
        readonly property int actionCount: actions.length
        readonly property string unavailable: qsTr("Wait for the folder to finish loading")
        readonly property string selection: qsTr("Select a file or folder first")
        readonly property string busy: folder.busy || folder.creatingDirectory ? unavailable : ""
        readonly property string needsSelection: busy || (activeFileView.selectionCount ? "" :
                                                                                          selection)
        function action(code, title, symbol, keys, reason, run) {
            if (folder.volumeReadOnly && ["createTar", "extractHere", "newFolder", "newFile",
                                          "rename", "batchRename", "cut", "paste", "pasteInto",
                                          "moveTo", "trash", "deletePermanent"].includes(code))
                reason = qsTranslate("StorageDialog", "Read-only volume");
            const binding = window.bindingNames[code] || "";
            return {
                code,
                title,
                symbol,
                keys: binding ? window.keysFor(binding, keys) : keys,
                defaults: keys,
                binding,
                reason,
                run
            };
        }
        readonly property PlacesSidebar placePane: window.narrowPlaces ? narrowPlacesSidebar :
                                                                         widePlaces
        readonly property string rowReason: busy || (activeFileView && !activeFileView.treeActive
                                                     && activeFileView.cursorRow >= 0 &&
                                                     !activeFileView.switching ? "" : selection)
        function selectCursor(flags) {
            const view = activeFileView;
            const row = view.cursorRow;
            if (row < 0 || view.treeActive || view.switching)
                return;
            view.focusContent();
            view.currentIndex = row;
            if (flags !== 0)
                view.activeDirectoryModel.anchorRange(row);
            view.activeDirectoryModel.selectRow(row, flags);
        }
        function scrollPage(delta) {
            const view = activeFileView;
            view.focusContent();
            view.moveCursor(view.cursorRow + delta * view.pageStep, Qt.NoModifier);
        }
        readonly property var actions: [action("selectOne", qsTr("Select current item"),
                                               "select_all", ["Home", "End"], rowReason, ()
                                               => selectCursor(0)), action("toggleItem", qsTr(
                                                                               "Toggle current item"),
                                                                           "select_all",
                                                                           ["Ctrl+Space"], rowReason,
                                                                           () => selectCursor(1)),
            action("range", qsTr("Select range to current item"), "select_all", ["Shift+Down",
                                                                                 "Shift+Up"],
                   rowReason, () => selectCursor(2)), action("addRange", qsTr(
                                                                 "Add range to selection"),
                                                             "select_all", ["Ctrl+Shift+Down",
                                                                            "Ctrl+Shift+Up"],
                                                             rowReason, () => selectCursor(3)),
            action("scrollUp", qsTr("Page up"), "arrow_upward", ["PgUp"], rowReason, () => scrollPage(
                                                                                               -1)), action(
                "scrollDown", qsTr("Page down"), "arrow_downward", ["PgDown"], rowReason, ()
                => scrollPage(1)), action("renamePlace", qsTr("Rename bookmark"), "edit", [],
                                          placePane?.currentRow()?.bookmarkId?.length ? "" : qsTr(
                                                                                            "Select a bookmark first"),
                                          () => placePane.rename(placePane.currentRow())), action(
                "fullscreen", window.visibility === Window.FullScreen ? qsTr("Exit full screen") :
                                                                        qsTr("Full screen"),
                "fullscreen", window.fullscreenKeys, "", () => window.toggleFullScreen()), action(
                "crashReports", qsTr("Show crash reports"), "info", [], "", () => Qt.callLater(() => crashReports.open(
                                                                                                         ))), action(
                "keyboardEdit", qsTr("Edit shortcuts"), "edit", [], "", () => Qt.callLater(()
                                                                                           => keyEditor.open(
                                                                                                  ))), action(
                "vim", window.vimMode ? qsTr("Disable Vim mode") : qsTr("Enable Vim mode"), "edit",
                [], "", () => window.toggleVim()), action("help", qsTr("Keyboard shortcuts"), "info",
                                                          ["F1", "Ctrl+?"], "", () => Qt.callLater((
                                                                                                       ) => commandPalette.showFor(
                                                                                                                window.activeFileView,
                                                                                                                true))), action(
                "palette", qsTr("Command palette…"), "search", ["Ctrl+Shift+P", "Ctrl+K"], "", ()
                => commandPalette.showFor(window.activeFocusItem)), action("address", qsTr(
                                                                               "Folder path"),
                                                                           "edit", ["Ctrl+L"], "", (
                                                                               ) => window.focusAddress(
                                                                                        )), action(
                "addBookmark", qsTranslate("PlacesSidebar", "Add bookmark"), "bookmark_add",
                ["Ctrl+D"], placesModel.ready && !placesModel.busy ? "" : qsTr(
                                                                         "Wait for the folder to finish loading"),
                () => window.addBookmarkHere()), action("undo", qsTranslate("NewFolderEditor",
                                                                            "Undo"), "undo",
                                                        ["Ctrl+Z"], "", () => batchUndoBar.undo()),
            action("redo", qsTranslate("NewFolderEditor", "Redo"), "redo", ["Ctrl+Shift+Z",
                                                                            "Ctrl+Y"], "", ()
                   => batchUndoBar.redo()), action("spatialMode", qsTr(
                                                       "Open folders in separate windows"),
                                                   "open_in_new", [], "", () => {
                                                       window.spatialMode = !window.spatialMode;
                                                   }), action("copyOther", qsTr(
                                                                  "Copy to other panel"),
                                                              "file_copy", [], window.otherFileView
                                                              && activeFileView.selectionCount > 0
                                                              && !window.otherFileView.activeDirectoryModel.busy
                                                              ? busy : unavailable, ()
                                                              => window.sendToOtherPanel()), action(
                "split", qsTr("Split view"), "view_column", ["Ctrl+Alt+E"], "", () => window.toggleSplit(
                                                                                          )), action(
                "filter", qsTr("Filter"), "filter_list", ["Ctrl+F"], "", () => filterBar.open()), action(
                "search", qsTr("Find files"), "search", ["Ctrl+Shift+F"], "", () => {
                    searchDialog.everywhere = false;
                    searchDialog.showFor(activeFileView, "");
                }), action("searchHome", qsTranslate("FolderPlaceholder", "Search home folder"),
                           "search", [], "", () => {
                               searchDialog.everywhere = true;
                               searchDialog.showFor(activeFileView, "");
                           }), action("recentFiles", qsTranslate("SearchDialog", "Recent files"),
                                      "history", [], "", () => searchDialog.showRecent(
                                                                   activeFileView)), action(
                "refresh", qsTr("Refresh"), "refresh", window.refreshKeys, "", () => folder.refresh(
                                                                                         )), action(
                "places", qsTr("Places"), "folder", window.placesKeys, "", () => window.togglePlaces(
                                                                                     )), action(
                "hidden", qsTr("Show hidden files"), "visibility", ["Ctrl+H"], folder.sorting
                || folder.refreshing ? unavailable : "", () => window.toggleHidden()), action("sortName",
                                                                                              qsTr("Name"),
                                                                                              "arrow_upward",
                                                                                              [], busy
                                                                                              || (folder.sorting
                                                                                                  || folder.refreshing
                                                                                                  ? unavailable :
                                                                                                    ""), ()
                                                                                              => {
                                                                                                  activeFileView.forceActiveFocus(
                                                                                                              );
                                                                                                  folder.sortBy(
                                                                                                              0, folder.sortDescending);
                                                                                              }), action(
                "sortSize", qsTr("Size"), "arrow_upward", [], busy || (folder.sorting || folder.refreshing
                                                                       ? unavailable : ""), () => {
                                                                           activeFileView.forceActiveFocus(
                                                                                       );
                                                                           folder.sortBy(1,
                                                                                         folder.sortDescending);
                                                                       }), action("sortModified",
                                                                                  qsTr("Modified"),
                                                                                  "arrow_upward", [],
                                                                                  busy || (folder.sorting
                                                                                           || folder.refreshing
                                                                                           ? unavailable :
                                                                                             ""), ()
                                                                                  => {
                                                                                      activeFileView.forceActiveFocus(
                                                                                                  );
                                                                                      folder.sortBy(
                                                                                                  2, folder.sortDescending);
                                                                                  }), action(
                "sortAllocated", qsTr("On disk"), "arrow_upward", [], busy || (folder.sorting
                                                                               || folder.refreshing
                                                                               ? unavailable : ""), (
                    ) => {
                        activeFileView.forceActiveFocus();
                        folder.sortBy(3, folder.sortDescending);
                    }), action("sort", qsTr("Sorting…"), "arrow_upward", ["Ctrl+Shift+L"], busy || (
                                   folder.sorting || folder.refreshing ? unavailable : ""), ()
                               => window.openSortMenu()), action("sortDirection",
                                                                 folder.sortDescending ? qsTr(
                                                                                             "Descending") :
                                                                                         qsTr("Ascending"),
                                                                 "arrow_upward", [], busy || (
                                                                     folder.sorting
                                                                     || folder.refreshing
                                                                     ? unavailable : ""), () => {
                                                                         activeFileView.forceActiveFocus(
                                                                                     );
                                                                         folder.toggleSort();
                                                                     }), action("foldersFirst", qsTr(
                                                                                    "Folders first"),
                                                                                "arrow_downward", [],
                                                                                busy || (folder.sorting
                                                                                         || folder.refreshing
                                                                                         ? unavailable :
                                                                                           ""), ()
                                                                                => {
                                                                                    activeFileView.forceActiveFocus(
                                                                                                );
                                                                                    folder.setFoldersFirst(
                                                                                                folder.mixDirectories);
                                                                                }), action(
                "clearSorting", qsTr("Clear sorting"), "restart_alt", [], busy || (folder.sorting
                                                                                   || folder.refreshing
                                                                                   ? unavailable :
                                                                                     ""), () => {
                                                                                         folder.cancelSort(
                                                                                                     );
                                                                                         activeFileView.forceActiveFocus(
                                                                                                     );
                                                                                     }), action(
                "icons", qsTr("Icons"), "grid_view", ["Ctrl+1"], "", () => activeFileView.setIcons(
                                                                               true)), action("list",
                                                                                              qsTr("List"),
                                                                                              "view_list",
                                                                                              ["Ctrl+2"],
                                                                                              "", () => activeFileView.setIcons(
                                                                                                            false)), action(
                "columns", qsTr("Columns"), "view_column", ["Ctrl+3"], "", ()
                => activeFileView.setMode("columns")), action("tree", qsTr("Tree"), "account_tree",
                                                              ["Ctrl+4"], "", ()
                                                              => activeFileView.setMode("tree")),
            action("gallery", qsTr("Gallery"), "gallery_thumbnail", ["Ctrl+5"], "", ()
                   => activeFileView.setMode("gallery")), action("newFolder", qsTr("Create folder"),
                                                                 "create_new_folder",
                                                                 ["Ctrl+Shift+N", "F7"], busy, ()
                                                                 => activeFileView.beginNewFolder()),
            action("newFile", qsTr("Create file"), "note_add", ["Ctrl+Shift+M"], busy, ()
                   => activeFileView.beginNewFile()), action("open", qsTr("Open"), "open_in_new",
                                                             ["Enter"], needsSelection, ()
                                                             => activeFileView.activate(
                                                                    activeFileView.currentIndex)),
            action("quickView", qsTr("Quick view"), "visibility", ["Space"], needsSelection, ()
                   => activeFileView.quickViewRequested(activeFileView.currentIndex)), action(
                "externalFile", qsTr("Choose external file…"), "open_in_new", [], busy || (
                    activation.preparing || activation.portalBusy ? unavailable : ""), ()
                => window.chooseExternal(false)), action("externalFolder", qsTr(
                                                             "Choose external folder…"), "folder",
                                                         [], busy || (activation.preparing
                                                                      || activation.portalBusy
                                                                      ? unavailable : ""), ()
                                                         => window.chooseExternal(true)), action(
                "openWith", qsTr("Open with…"), "open_in_new", ["Ctrl+Shift+O"], needsSelection, ()
                => activeFileView.contextOpenRequested(activeFileView.currentIndex, true)), action(
                "openOtherPane", qsTr("Open in other pane"), "view_column", ["Ctrl+Alt+Enter"],
                needsSelection, () => window.openInOtherPane()), action("createTar", qsTr(
                                                                            "Create TAR archive…"),
                                                                        "folder_zip", [],
                                                                        tarDialog.running
                                                                        || extraction.running
                                                                        ? unavailable :
                                                                          needsSelection, ()
                                                                        => Qt.callLater(()
                                                                                        => tarDialog.prepare(
                                                                                               ))), action(
                "extractTemporary", extraction.temporaryTitle, "folder_zip", [], tarDialog.running
                || !extraction.available ? unavailable : activeFileView.selectionCount !== 1
                                           ? selection : needsSelection, () => extraction.start(
                                                                                   window.activeFileView.selectionSourcesJson(
                                                                                       ), true)),
            action("extractHere", qsTr("Extract beside archive"), "folder_zip", ["Ctrl+Shift+E"],
                   tarDialog.running || !extraction.available ? unavailable :
                                                                activeFileView.selectionCount !== 1
                                                                ? selection : needsSelection, ()
                   => extraction.start(window.activeFileView.selectionSourcesJson())), action(
                "openNewWindow", qsTr("Open in new window"), "open_in_new", ["Ctrl+Shift+Enter"],
                needsSelection, () => window.openInNewWindow()), action("openNewTab", qsTr(
                                                                            "Open in new tab"),
                                                                        "add", ["Ctrl+Enter"],
                                                                        needsSelection, ()
                                                                        => window.openSelectedInNewTab(
                                                                               )), action("newTab",
                                                                                          qsTr("Open in new tab"),
                                                                                          "add", ["Ctrl+T"],
                                                                                          busy, ()
                                                                                          => window.openNewTab(
                                                                                                 activeFileView.activeLocation)),
            action("tabMenu", qsTr("Tab actions"), "more_horiz", [], busy, () => {
                tabMenu.row = window.activeTab;
                tabMenu.popup();
            }), action("closeTab", qsTr("Close"), "close", ["Ctrl+W"], window.canCloseTab ? "" : unavailable, (
                           ) => window.closeTab()), action("nextTab", qsTranslate("GalleryView",
                                                                                  "Next"), "chevron_right",
                                                           ["Ctrl+Tab"], busy, () => window.nextTab(
                                                                                         )), action(
                "previousTab", qsTranslate("GalleryView", "Previous"), "chevron_left",
                ["Ctrl+Shift+Tab"], busy, () => window.previousTab()), action("contextMenu", qsTr(
                                                                                  "Selection"),
                                                                              "folder_special",
                                                                              ["Shift+F10", "Menu"],
                                                                              "", () => activeFileView.showKeyboardContext(
                                                                                            )), action(
                "showTerminal", qsTr("Show in terminal"), "terminal", ["Shift+F4", "Ctrl+Alt+T"], "",
                () => shellBridge.showInTerminal(activeFileView.activeLocation)), action("trash",
                                                                                         qsTr("Move to Trash"),
                                                                                         "delete", ["Delete",
                                                                                                    "F8"], needsSelection,
                                                                                         () => activeFileView.requestTrash(
                                                                                                   )), action(
                "deletePermanent", qsTr("Delete permanently"), "delete_forever", ["Shift+Delete"],
                needsSelection, () => activeFileView.permanentDeleteRequested()), action("rename",
                                                                                         qsTr("Rename"),
                                                                                         "edit", ["F2",
                                                                                                  "Ctrl+Alt+R"],
                                                                                         needsSelection,
                                                                                         () => activeFileView.beginRename(
                                                                                                   )), action(
                "batchRename", qsTr("Batch rename…"), "edit", ["Ctrl+Shift+R"], needsSelection || (
                    activeFileView.selectionCount > 1 ? "" : qsTr("Select at least two items")), ()
                => activeFileView.beginRename()), action("copy", qsTr("Copy"), "content_copy",
                                                         ["Ctrl+C", "Ctrl+Insert"], needsSelection, (
                                                             ) => activeFileView.copySelectedFiles(
                                                                      )), action("copyTo", qsTr(
                                                                                     "Copy to…"),
                                                                                 "file_copy", [],
                                                                                 needsSelection, ()
                                                                                 => window.showCopyDialog(
                                                                                        )), action(
                "cut", qsTr("Cut", "verb"), "content_cut", ["Ctrl+X"], needsSelection, ()
                => activeFileView.cutSelectedFiles()), action("copyPath", qsTr("Copy path"), "link",
                                                              ["Ctrl+Shift+C"], needsSelection, ()
                                                              => activeFileView.copySelectedText(
                                                                     false)), action("copyName",
                                                                                     qsTr("Copy name"),
                                                                                     "text_fields",
                                                                                     ["Ctrl+Alt+C"],
                                                                                     needsSelection,
                                                                                     () => activeFileView.copySelectedText(
                                                                                               true)), action(
                "paste", qsTr("Paste"), "content_paste", ["Ctrl+V"], busy || (folder.trashing ||
                                                                              !window.pasteJobsIdle
                                                                              ? qsTr("Wait for the current operation to finish") :
                                                                                ""), ()
                => activeFileView.requestPaste()), action("pasteInto", qsTr("Paste into folder"),
                                                          "content_paste", ["Ctrl+Shift+V"], busy
                                                          || (activeFileView.selectionCount === 1
                                                              ? "" : qsTr("Select one folder")), ()
                                                          => activeFileView.pasteIntoSelectedFolder(
                                                                 )), action("moveTo", qsTr(
                                                                                "Move to…"),
                                                                            "drive_file_move", [],
                                                                            needsSelection || (
                                                                                folder.trashing
                                                                                ? unavailable : ""),
                                                                            () => window.showMoveDialog(
                                                                                      )), action(
                "properties", qsTr("Properties"), "info", ["Alt+Enter"], busy || ((
                                                                                      activeFileView.treeActive
                                                                                      ? activeFileView.treeCurrentUri.length
                                                                                        > 0 : activeFileView.currentIndex
                                                                                        >= 0 && activeFileView.currentIndex
                                                                                        < folder.count)
                                                                                  ? "" : selection),
                () => window.showProperties()), action("back", qsTr("Back"), "arrow_back",
                                                       ["Alt+Left"], activeFileView.canNavigateBack
                                                       ? "" : qsTr("No earlier folder"), ()
                                                       => activeFileView.navigateBack()), action(
                "forward", qsTr("Forward"), "arrow_forward", ["Alt+Right"],
                activeFileView.canNavigateForward ? "" : qsTr("No later folder"), ()
                => activeFileView.navigateForward()), action("up", qsTr("Up"), "arrow_upward",
                                                             ["Alt+Up", "Backspace"], busy, ()
                                                             => activeFileView.navigateUp()), action(
                "zoomIn", qsTr("Increase icon size"), "zoom_in", ["Ctrl+=", "Ctrl++"],
                activeFileView.zoomLevel < Theme.iconSizes.length - 1 ? "" : qsTr(
                                                                            "Maximum icon size"), (
                    ) => activeFileView.changeZoom(1)), action("zoomOut", qsTr("Decrease icon size"),
                                                               "zoom_out", ["Ctrl+-"],
                                                               activeFileView.zoomLevel > 0 ? "" :
                                                                                              qsTr("Minimum icon size"),
                                                               () => activeFileView.changeZoom(-1)),
            action("zoomReset", qsTr("Default icon size"), "restart_alt", ["Ctrl+0"],
                   activeFileView.zoomLevel !== Theme.defaultZoom ? "" : qsTr(
                                                                        "Already at default size"), (
                       ) => activeFileView.resetZoom()), action("pattern", qsTr(
                                                                    "Select by pattern…"),
                                                                "select_all", ["Ctrl+Shift+S"],
                                                                busy || (activeFileView.entryCount
                                                                         ? "" : qsTr(
                                                                               "Folder is empty")), (
                                                                    ) => patternDialog.begin()),
            action("all", qsTr("Select all"), "select_all", ["Ctrl+A"], busy, () => activeFileView.selectAllVisible(
                                                                                        )), action(
                "invert", qsTr("Invert selection"), "select_all", ["Ctrl+Shift+A"], busy || (
                    folder.count ? "" : qsTr("Folder is empty")), ()
                => activeFileView.invertVisibleSelection()), action("clear", qsTr("Deselect"),
                                                                    "deselect", ["Ctrl+Shift+Space"],
                                                                    activeFileView.retainedSelectionCount
                                                                    ? "" : selection, ()
                                                                    => activeFileView.clearVisibleSelection(
                                                                           )), action("focusNext",
                                                                                      qsTranslate(
                                                                                          "GalleryView",
                                                                                          "Next"), "arrow_downward",
                                                                                      ["F6", "Ctrl+Alt+PgDown"],
                                                                                      window.focusNavigationAllowed
                                                                                      ? "" : busy, (
                                                                                          ) => window.cycleFocus(
                                                                                                   false)), action(
                "focusPrevious", qsTranslate("GalleryView", "Previous"), "arrow_upward", ["Shift+F6",
                                                                                          "Ctrl+Alt+PgUp"],
                window.focusNavigationAllowed ? "" : busy, () => window.cycleFocus(true)), action(
                "sizeUnitsSi", qsTr("Decimal (SI)"), "view_list", [], hicsPreferences.ready &&
                !hicsPreferences.busy ? "" : qsTr("Wait for the folder to finish loading"), ()
                => hicsPreferences.requestSizeUnits("si")), action("sizeUnitsIec", qsTr(
                                                                       "Binary (IEC)"), "view_list",
                                                                   [], hicsPreferences.ready &&
                                                                   !hicsPreferences.busy ? "" : qsTr(
                                                                                               "Wait for the folder to finish loading"),
                                                                   () => hicsPreferences.requestSizeUnits(
                                                                             "iec")), action(
                "sizeUnitsBytes", qsTr("Exact bytes"), "view_list", [], hicsPreferences.ready &&
                !hicsPreferences.busy ? "" : qsTr("Wait for the folder to finish loading"), ()
                => hicsPreferences.requestSizeUnits("bytes")), action("propertyColumn", qsTr(
                                                                          "Property column…"),
                                                                      "view_column", [],
                                                                      activeFileView.mode
                                                                      === "list" ? "" : unavailable,
                                                                      () => {
                                                                          Qt.callLater(()
                                                                                       => propertyChooser.open(
                                                                                              ));
                                                                      }), action("ownerColumn", qsTr(
                                                                                     "Owner column"),
                                                                                 "person", [], "", (
                                                                                     ) => {
                                                                                         activeFileView.toggleDetailColumn(
                                                                                                     1);
                                                                                     }), action(
                "targetColumn", qsTr("Link target column"), "link", [], "", () => {
                    activeFileView.toggleDetailColumn(2);
                }), action("sizeUnits", qsTr("File size units"), "view_list", [],
                           hicsPreferences.ready && !hicsPreferences.busy ? "" : qsTr(
                                                                                "Wait for the folder to finish loading"),
                           () => hicsPreferences.requestSizeUnits(Format.sizeUnitName() === "si"
                                                                  ? "iec" : Format.sizeUnitName()
                                                                    === "iec" ? "bytes" : "si")),
            //: %1 is a pixel measurement. Keep the unit separate.
            action("scrollLimit400", qsTr("%1 px/s").arg(400), "arrow_downward", [],
                   hicsPreferences.ready && !hicsPreferences.busy ? "" : qsTr(
                                                                        "Wait for the folder to finish loading"),
                   () => hicsPreferences.requestScrollLimit(400)),
            //: %1 is a pixel measurement. Keep the unit separate.
            action("scrollLimit800", qsTr("%1 px/s").arg(800), "arrow_downward", [],
                   hicsPreferences.ready && !hicsPreferences.busy ? "" : qsTr(
                                                                        "Wait for the folder to finish loading"),
                   () => hicsPreferences.requestScrollLimit(800)),
            //: %1 is a pixel measurement. Keep the unit separate.
            action("scrollLimit1200", qsTr("%1 px/s").arg(1200), "arrow_downward", [],
                   hicsPreferences.ready && !hicsPreferences.busy ? "" : qsTr(
                                                                        "Wait for the folder to finish loading"),
                   () => hicsPreferences.requestScrollLimit(1200)),
            //: %1 is a pixel measurement. Keep the unit separate.
            action("scrollLimit1600", qsTr("%1 px/s").arg(1600), "arrow_downward", [],
                   hicsPreferences.ready && !hicsPreferences.busy ? "" : qsTr(
                                                                        "Wait for the folder to finish loading"),
                   () => hicsPreferences.requestScrollLimit(1600)),
            //: %1 is a pixel measurement. Keep the unit separate.
            action("scrollLimit2000", qsTr("%1 px/s").arg(2000), "arrow_downward", [],
                   hicsPreferences.ready && !hicsPreferences.busy ? "" : qsTr(
                                                                        "Wait for the folder to finish loading"),
                   () => hicsPreferences.requestScrollLimit(2000)), action("singleClickOpen", qsTr(
                                                                               "Open files and folders with one click"),
                                                                           "touch_app", [],
                                                                           hicsPreferences.ready &&
                                                                           !hicsPreferences.busy
                                                                           ? "" : qsTr(
                                                                                 "Wait for the folder to finish loading"),
                                                                           () => hicsPreferences.requestSingleClickOpen(
                                                                                     !hicsPreferences.singleClickOpen)),
            action("renameSelectBasenameOnly", qsTr("Select only the name when renaming files"),
                   "edit", [], hicsPreferences.ready && !hicsPreferences.busy ? "" : qsTr(
                                                                                    "Wait for the folder to finish loading"),
                   () => hicsPreferences.requestRenameSelectBasenameOnly(
                             !hicsPreferences.renameSelectBasenameOnly)), action("viewDefault", qsTr(
                                                                                     "Use this view by default"),
                                                                                 "view_list", [], "",
                                                                                 () => activeFileView.activeDirectoryModel.rememberMode(
                                                                                           activeFileView.mode,
                                                                                           true)), action(
                "rememberView", qsTr("Remember view for this folder"), "folder", [], "", ()
                => activeFileView.activeDirectoryModel.rememberMode(activeFileView.mode,
                                                                    false))].concat(providerActions)
        function routed(text) {
            if (text.startsWith("@"))
                return action("local", qsTr("Filter"), "filter_list", [], "", () => {
                    filterBar.open();
                    filterBar.navigationItem.text = text.slice(1);
                });
            if (text.startsWith("/"))
                return action("global", qsTr("Find files"), "search", [], "", () => {
                    searchDialog.everywhere = true;
                    searchDialog.showFor(activeFileView, text.slice(1));
                });
            if (text === "~" || text.startsWith("~/")) {
                const path = folder.homeChild(text);
                return action("path", text, "folder", [], path.length ? "" : qsTr(
                                                                            "Enter a folder inside Home"),
                              () => {
                                  activeFileView.navigateTo(path);
                              });
            }
            return null;
        }
        function dispatch(code) {
            const item = actions.find(a => a.code === code);
            if (!item || item.reason)
                return false;
            item.run();
            return true;
        }
    }
    ActionRegistry {
        id: registry
    }
    function dispatchRowAction(view, code) {
        if (view === activeFileView && !anyModalOpen)
            registry.dispatch(code);
    }
    readonly property var contextCommands: {
        const result = {
            copyPath: {
                keys: ["Ctrl+Shift+C"]
            },
            copyName: {
                keys: ["Ctrl+Alt+C"]
            }
        };
        for (const action of registry.actions)
            result[action.code] = action;
        return result;
    }
    CommandPalette {
        id: commandPalette
        registryModel: registry
        keyModel: primaryFolder
        onRunning: (code, text) => {
            window.activeFileView.forceActiveFocus();
            const route = registry.routed(text);
            if (route && route.code === code && !route.reason)
                route.run();
            else
                registry.dispatch(code);
        }
    }
    Shortcut {
        sequences: window.keysFor("help", ["F1", "Ctrl+?"])
        autoRepeat: false
        enabled: !window.anyModalOpen && !activeFileView.contextMenuShowing &&
                 !activeFileView.typeAheadComposing
        onActivated: registry.dispatch("help")
    }
    Shortcut {
        sequences: window.keysFor("palette.open", ["Ctrl+Shift+P", "Ctrl+K"])
        autoRepeat: false
        enabled: !window.anyModalOpen && !activeFileView.contextMenuShowing &&
                 !address.inputMethodComposing && !activeFileView.typeAheadComposing
        onActivated: registry.dispatch("palette")
    }
    readonly property var bindingNames: {
        "copyOther": "copyOther",
        "fullscreen": "fullscreen",
        "help": "help",
        "palette": "palette.open",
        "address": "address",
        "addBookmark": "addBookmark",
        "split": "split",
        "filter": "filter",
        "search": "search",
        "refresh": "refresh",
        "places": "places",
        "sort": "sort",
        "icons": "icons",
        "list": "list",
        "columns": "columns",
        "tree": "tree",
        "gallery": "gallery",
        "openWith": "openWith",
        "showTerminal": "view.terminal",
        "batchRename": "batchRename",
        "rename": "view.rename",
        "newTab": "newTab",
        "closeTab": "closeTab",
        "nextTab": "nextTab",
        "previousTab": "previousTab",
        "pattern": "pattern",
        "focusNext": "focusNext",
        "focusPrevious": "focusPrevious",
        "newFile": "view.new_file",
        "newFolder": "view.new_folder"
    }
    CrashReportsDialog {
        id: crashReports
    }
    KeyEditor {
        id: keyEditor
        entries: registry.actions
        current: window.configuredKeys
    }
    Connections {
        target: hicsPreferences
        function onReadyChanged() {
            if (hicsPreferences.ready)
                Qt.callLater(() => Format.checkDesktopKeys(keyEditor.sheetRows()));
        }
    }
    readonly property var configuredKeys: JSON.parse(hicsPreferences.bindingsJson)
    readonly property bool orthodoxLayout: configuredKeys._scheme === "orthodox"
    onOrthodoxLayoutChanged: Qt.callLater(ensureOrthodoxLayout)
    function ensureOrthodoxLayout() {
        if (orthodoxLayout && !splitOpen && primaryFolder.location.length && !primaryFolder.busy)
            toggleSplit();
    }
    function keysFor(action, defaults) {
        const keys = configuredKeys[action];
        return keys === undefined ? keyEditor.schemeKeys(configuredKeys._scheme, action, defaults) :
                                    Format.portableKeys(keys, defaults);
    }
    Shortcut {
        sequences: window.keysFor("view.new_file", ["Ctrl+Shift+M"])
        autoRepeat: false
        enabled: activeFileView.paneActive && activeFileView.activeFocus &&
                 !activeFileView.newFolderEditing && !activeFileView.contextMenuShowing &&
                 !window.anyModalOpen && !folder.busy && !folder.creatingDirectory &&
                 !activeFileView.typeAheadComposing && !address.inputMethodComposing
        onActivated: registry.dispatch("newFile")
    }
    Shortcut {
        sequences: window.keysFor("view.new_folder", ["Ctrl+Shift+N", "F7"])
        autoRepeat: false
        enabled: !activeFileView.newFolderEditing && !window.anyModalOpen && !folder.busy &&
                 !folder.creatingDirectory && !activeFileView.typeAheadComposing &&
                 !address.inputMethodComposing
        onActivated: registry.dispatch("newFolder")
    }
    Shortcut {
        sequences: window.keysFor("places", window.placesKeys)
        autoRepeat: false
        enabled: window.focusNavigationAllowed
        onActivated: registry.dispatch("places")
    }
    Shortcut {
        sequences: window.keysFor("addBookmark", ["Ctrl+D"])
        enabled: !activeFileView.newFolderEditing && !window.anyModalOpen && placesModel.ready &&
                 !placesModel.busy
        onActivated: registry.dispatch("addBookmark")
    }
    Shortcut {
        sequences: window.keysFor("copyOther", [])
        autoRepeat: false
        enabled: window.focusNavigationAllowed && window.splitOpen
                 && window.activeFileView.activeFocus
        onActivated: registry.dispatch("copyOther")
    }
    Shortcut {
        sequences: window.keysFor("refresh", window.refreshKeys)
        autoRepeat: false
        enabled: window.focusNavigationAllowed
        onActivated: registry.dispatch("refresh")
    }
}
