pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Motion 1.0 as HM
import "TerminalKeys.js" as TerminalKeys
import Hics.Native

ApplicationWindow {
    id: window
    readonly property string densityActionText: Theme.density === 0 ? qsTr("Use compact density")
                                                : Theme.density === 1 ? qsTr("Use touch density")
                                                : qsTr("Use regular density")
    readonly property bool zipEditorAvailable: /^archive:\/\/[^!]+\.zip!\/[^!]*$/.test(activeFolder?.location || "") && !activeFolder?.archiveTruncated
    property string draggedFolderUri: ""
    property var storageDialogRef: storageLoader.item
    // Keep the service, credentials flow and mount callbacks alive once requested.
    // Synchronous creation guarantees the initiating address/click is never dropped.
    property var resultReturn: null
    function openFolderOpposite(location) {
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
    function revealResult(pane, hit, receipt, basket) {
        if (!pane || pane !== activeFileView)
            return;
        resultReturn = {pane, key: trail(activeTab).key, receipt, basket};
        if (filterBar.visible)
            filterBar.close();
        pane.revealSearchHit(hit);
    }
    function returnToResults() {
        const saved = resultReturn;
        if (!saved || saved.pane !== activeFileView || saved.key !== trail(activeTab).key)
            return;
        resultReturn = null;
        if (saved.basket)
            collection.resumeResults(saved.receipt);
        else
            searchDialog.resumeResults(saved.pane, saved.receipt);
    }
    function ensureStorageDialog(): StorageDialog {
        storageLoader.active = true;
        return storageLoader.item;
    }
    // Compatibility counter for the primary pane. FileView owns frame delivery.
    property int thumbnailBatchRevision: 0
    property real inputIntentRevision: 0
    /// Whether a second panel is open (REQ-VIEW-060).
    property bool vimMode: false
    property bool splitOpen: false
    property var tabLocations: []
    property int activeTab: 0
    property bool tabSessionReady: false
    property bool freshWindowSession: false
    readonly property bool windowProfileManaged: !!windowProfiles.layout
    readonly property int windowConflictMode: windowProfiles.layout?.conflicts ?? -1
    property var startupTabView: null
    // A folder opens in the background. A file has a temporary preview tab
    // whose lifetime follows the existing safe viewer, never an external launch.
    property int previewReturnTab: -1
    property bool placesVisible: true
    readonly property var placesKeys: ["F9", "Ctrl+Alt+P"]
    readonly property var refreshKeys: ["F5", "Ctrl+R"]
    // REQ-KBD-040: a non-F-key alternative exists for every F-key action.
    readonly property var fullscreenKeys: ["F11", "Ctrl+Shift+F11", "Ctrl+Shift+U"]
    readonly property bool narrowPlaces: width < Math.max(700, Theme.scaled(560))
                                         || height < Theme.scaled(340) || (splitOpen
                                          && width < Theme.scaled(1120 + placesDivider.preferredBase))
    // Logical key codes shared with FileView (REQ-KBD-005); the view reads them from
    // the window so the palette registry and direct handlers own the same action code.
    readonly property int contextMenuKey: Qt.Key_Menu
    readonly property int contextMenuKeyAlt: Qt.Key_F10
    readonly property int typeAheadPreviousKey: Qt.Key_G
    readonly property int typeAheadNextKey: Qt.Key_F3
    // Per-tab cursor trails are parallel to locations. Identical paths are distinct tabs.
    property var jumpLists: []
    // Window-local undo stack. Keep native navigation parked for whole groups only.
    property var closedTabGroups: []
    property int nextTabKey: 0
    property Item applicationMenuReturnFocus: null
    property bool changingLocationTabs: false
    readonly property bool closingWindow: tabLocations.length === 1 && !splitOpen
                                          && previewReturnTab < 0
    readonly property string tabBlockReason: previewReturnTab >= 0 || primaryFolder.creatingDirectory
                                             || folder.creatingDirectory ? qsTr("Wait for the current operation to finish") :
                                             primaryFolder.busy || folder.busy ? qsTr("Wait for the folder to finish loading") : ""
    readonly property bool tabsReady: !tabBlockReason.length
    readonly property bool canCloseTab: tabMenu.closable(activeTab)
    property bool sleepPausedCopy: false
    property int sleepCheckpointPending: 0
    readonly property bool sleepCopyReady: operations.checkpointReady && (!copyDialog.reportJob.busy
                                           || copyDialog.report.pauseStatus === "paused")
    property bool secondaryCreated: false
    property int splitFocusGeneration: 0
    readonly property var activeFileView: secondaryActive && secondaryLoader.item
                                          ? secondaryLoader.item.fileView : view
    readonly property var activeFolder: activeFileView.activeDirectoryModel
    readonly property var otherFileView: splitOpen && secondaryLoader.item ? secondaryActive ? view :
                                                                                               secondaryLoader.item.fileView :
                                                                                               null
    readonly property var folder: activeFolder
    property int folderArtRevision: 0
    readonly property var folderDecorations: {
        const revision = folderArtRevision;
        return folder ? JSON.parse(folder.folderArt()) || {} : {};
    }
    function editFolderArt(choice) {
        const uri = activeFileView.zoomFolder;
        if (!uri.startsWith("file:///"))
            return;
        const map = Object.assign({}, folderDecorations);
        const art = (map[uri] || [0, 0, ""]).slice();
        if (choice < 4) {
            art[0] = choice;
            art[2] = "";
        } else if (choice < 7) {
            art[1] = choice - 4;
            art[2] = "";
        } else if (choice === 7) {
            const items = JSON.parse(folder.selectedUrisJson() || "[]");
            if (items.length !== 1 || !/[.](png|jpe?g|gif|bmp|webp)$/i.test(items[0])) {
                tabNotice.show(qsTr("Select one local PNG, JPEG, GIF, BMP or WebP image in this folder."));
                return;
            }
            art[2] = items[0];
        }
        if (choice === 8)
            delete map[uri];
        else
            map[uri] = art;
        if (!folder.saveFolderArt(JSON.stringify(map))) {
            tabNotice.show(qsTr("Cannot save folder appearance. Check the image or reset other folders."));
            return;
        }
        ++folderArtRevision;
        tabNotice.show(qsTr("Folder appearance updated"));
    }
    readonly property bool historyAvailable: !!activeFolder && !!activeFileView.activeLocation && (
                                                 !activeFileView.columnsActive || !
                                                 !activeFileView.readyColumnsItem)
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
    readonly property bool nonTrashModalOpen: telemetryDialog.visible || collection.visible || workspacePicker.visible || tabFinder.visible
                                              || propertyChooserLoader.showing || tarDialog.visible
                                              || batchExtraction.visible || archiveWork.visible || projectFiles.visible || photoReview.visible || imageActions.visible || clipboardDocument.visible || settingsCenter.visible || windowProfiles.visible || settingsTransfer.visible || keyEditor.visible || elementHelpDialog.visible
                                              || desktop.visible || pickerOpen
                                              || commandPalette.visible || patternDialog.visible || namedSets.visible || visitFinder.visible
                                              || undoConflict.visible || properties.visible
                                              || appChooser.visible || riskDialog.visible
                                              || recoveryDialog.visible || searchDialog.visible || !
                                              !storageDialogRef?.visible
                                              || permanentDeleteLoader.showing
                                              || view.confirmingTrash || !!secondaryLoader.item
                                              ?.fileView.confirmingTrash
                                              || copyToLoader.showing || moveDialogLoader.showing || pastePicker.visible
                                              || quickView.visible || widePlaces.editorOpen || (
                                                  narrowPlacesSidebar?.editorOpen ?? false)
    readonly property bool otherModalOpen: actionBuilderDialog.visible || contextEditor.visible || checksums.visible || diskUsage.visible || compareFolders.visible || unrelatedModalOpen || copyDialog.visible
                                           || operations.visible || operations.extraModal
                                           || copyReportLoader.showing
                                           || batchRenameDialogLoader.showing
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
    readonly property bool mirrored: LayoutMirroring.enabled
    readonly property QtObject themeTokens: Theme
    // REQ-A11Y-025/026/027/028: what a screen reader hears, and when. The window keeps
    // one announcement channel; a message is spoken only when it changes, so a copy of
    // 1200 files produces a start, a few milestones and a completion instead of 1200
    // announcements. Every string is produced here with `qsTr()`; Rust only supplies the
    // numbers.
    property string announcement: ""
    property bool announcementAssertive: false
    /// The bridge element that speaks (declared below, resolved at call time).
    property Item announceBridgeItem: null
    // A folder transition supersedes cursor speech. Defer until busy has
    // settled so streamed inserts never announce intermediate counts.
    property string lastSpokenFolder: ""
    readonly property string speechLocation: activeFileView?.activeLocation ?? ""
    readonly property int speechIndex: activeFileView?.readyTreeItem?.currentIndex ?? activeFileView
                                       ?.readyColumnsItem?.currentIndex ?? activeFileView
                                       ?.currentIndex ?? -1
    /// The milestone already spoken for the current paste job: "" (nothing), "start",
    /// "25", "50", "75" or "done" (REQ-A11Y-025).
    property string announcedPasteStage: ""
    /// `a11y.verbose_progress` (spec 21 §3.6, REQ-A11Y-028): off by default, so the
    /// intermediate percentages stay silent for someone who does not want them.
    property bool verboseProgress: false
    property string lastProgressAnnouncement: ""
    /// Copy progress speech for the current job: "", "start", "25"…"75", "done".
    property string copySpeechSpoken: ""
    property bool pendingCopyReport: false
    property string pendingReportDirectory: ""
    property var pendingReportView: null
    property var completionTarget: null
    property var pendingMoveNotice: null
    property bool confirmNotificationUndo: false
    property var draggingUris: null
    property string dragSnapshot: ""
    // A search result may contain a local URI. Its source view still cannot move it.
    // Keep the initiating model across pane changes and honour a later unmount.
    property QtObject dragWriteOwner: null
    property string dragWriteLocation: ""
    readonly property bool dragCopyOnly: !!draggingUris && !dragSourceWritable(dragWriteOwner,
                                                                               dragWriteLocation)
    property var dropReceiver: null
    property int dropSerial: 0
    property var dropQueue: []
    readonly property bool dropSlotFree: pasteJobsIdle && !pasteJob.prepared && !pasteView &&
                                         !anyModalOpen
    property var pendingTransfer: null
    property var lastDropGate: ({})
    property string pasteCutReceipt: ""
    property var pasteView: null
    property var clipboardDestination: null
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
    property string pasteMode: ""
    property bool initialFramePresented: false
    readonly property bool focusNavigationAllowed: !activeFileView.newFolderEditing &&
                                                   !window.anyModalOpen && !selectionMenu.visible
                                                   && !viewMenu.chainOpen && !sortMenuLoader.item
                                                   ?.chainOpen && !openMenu.visible &&
                                                   !applicationMenuLoader.item?.visible &&
                                                   !historyMenu.visible &&
                                                   !activeFileView.contextMenuVisible &&
                                                   !activeFileView.typeAheadComposing &&
                                                   !address.inputMethodComposing
    property bool spatialMode: shellBridge.spatialStartup()
    property var activationDirectoryModel: null
    property real activationStartedMs: 0
    property var activationView: null
    property bool preparingMember: false
    // Shared by menu/toolbar, keyboard routes and the palette. Keep callbacks late-bound
    // to the current pane, and re-check availability when a command is dispatched.
    property bool beforeFullScreenMaximized: false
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
    readonly property var configuredKeys: TerminalKeys.migrate(JSON.parse(
                                                                   hicsPreferences.bindingsJson),
                                                               Format)
    readonly property bool orthodoxLayout: configuredKeys._scheme === "orthodox"
    function observeUserInput() {
        ++inputIntentRevision;
    }
    function toggleVim() {
        activeFileView.clearTypeAhead();
        vimMode = !vimMode;
        activeFileView.focusContent();
    }
    function vimFilter() {
        filterBar.open();
    }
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
        primaryFolder.rememberTabs(JSON.stringify([activeTab, tabLocations, workspacePicker.tabViews(), tabMenu.policies()]));
    }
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
        if (!uri || !uri.length || !tabsReady)
            return;
        trail(tabLocations.length);
        activateLocationWithHistory(tabLocations.concat([uri]), jumpLists.slice(),
                                    tabLocations.length, 0);
    }
    readonly property bool canReceiveTab: tabSessionReady && !anyModalOpen && !primaryFolder.busy
                                          && !primaryFolder.refreshing &&
                                          !primaryFolder.creatingDirectory &&
                                          !view.newFolderEditing && previewReturnTab < 0
    Connections {
        target: Format
        function onTabDropped(owner, uri) {
            if (owner !== window || !window.canReceiveTab)
                return;
            const target = primaryFolder.localDestination(uri);
            if (target.length && target.startsWith(primaryFolder.rootLocation()))
                window.openNewTab(target);
            else
                tabNotice.show(tabMenu.transferError);
        }
    }
    // Presentation only. Switching, DnD and session persistence retain tabLocations.
    function describeTab(location) {
        const saved = placesModel.savedName(location);
        const canonical = primaryFolder.canonicalLocation(location);
        let parts = [];
        let address = canonical;
        if (canonical) {
            // The common byte-aware formatter handles literal percent signs and invalid UTF-8.
            parts = JSON.parse(primaryFolder.crumbLabels(canonical));
            if (canonical.startsWith("archive://") && canonical.endsWith("!/") && parts.length)
                parts[0] = parts[0].replace(/!$/, "");
            if (canonical.startsWith("search://"))
                parts.unshift(saved || qsTr("Find files"));
            else if (canonical === primaryFolder.homeLocation() && canonical !== "file:///")
                parts[0] = qsTr("Home");
        } else {
            // Never show userinfo, query or fragment. Decode only individual path components.
            const remote = /^([a-z][a-z0-9+.-]*:\/\/)([^/?#]*)([^?#]*)/i.exec(location);
            if (remote) {
                const host = remote[2].split("@").pop();
                address = remote[1] + host + remote[3];
                parts = remote[3].split("/").filter(Boolean).reverse().map(part => {
                    try {
                        return decodeURIComponent(part).replace(/[\x00-\x1f\x7f]/g, "�");
                    } catch (error) {
                        return part;
                    }
                });
                parts.push(host || remote[1]);
            }
        }
        return {parts: parts.length ? parts : ["/"], address: address || "/"};
    }
    function describeTabs(locations) {
        const rows = locations.map(location => describeTab(location));
        return rows.map(row => {
            let depth = 1;
            for (const other of rows) {
                if (other.address === row.address)
                    continue;
                let shared = 0;
                while (shared < row.parts.length && row.parts[shared] === other.parts[shared])
                    ++shared;
                depth = Math.max(depth, shared + 1);
            }
            const suffix = row.parts.slice(1, depth).reverse().join("/").replace(/^\/\//, "/");
            const label = depth > row.parts.length ? row.address :
                          row.parts[0] + (suffix ? " — " + suffix : "");
            return {title: Format.displayName(label), detail: Format.displayPath(row.address)};
        });
    }
    function switchTab(index) {
        if (!tabsReady || index < 0 || index >= tabLocations.length
                || index === activeTab)
            return;
        trail(tabLocations.length - 1);
        activateLocationWithHistory(tabLocations, jumpLists, index, 0);
    }
    function selectedTabTarget() {
        const source = activeFileView;
        const model = source.activeDirectoryModel;
        if (!model || model.busy || model.refreshing || model.sorting || source.switching
                || source.selectionCount !== 1)
            return "";
        model.selectionRevision;
        if (source.treeActive) {
            const tree = source.readyTreeItem;
            const uri = tree?.selectedUris[0];
            return uri && tree.rows[tree.indexOfUri(uri)]?.directory ? uri : "";
        }
        let row = source.currentIndex;
        if (row < 0 || !model.isRowSelected(row))
            row = model.rowForSourceSnapshot(model.selectedSourcesJson());
        return row >= 0 && model.isDirectoryRow(row) ? model.rowUri(row) : "";
    }
    function openSelectedInNewTab() {
        if (window.anyModalOpen || !tabsReady)
            return;
        const uri = selectedTabTarget();
        if (uri.length)
            openNewTab(uri);
    }
    component NavigationButton: ToolbarButton {
        horizontalPadding: window.narrowPlaces ? Theme.small : Theme.medium
    }
    component NewHereButton: NavigationButton {
        text: qsTr("New tab here")
        compact: true
        symbol: "add"
        enabled: !window.anyModalOpen && window.tabsReady
        onClicked: registry.dispatch("newTab")
    }
    function openSortMenu() {
        sortMenuLoader.active = true;
        sortMenuLoader.item.popup();
    }
    function openApplicationMenu() {
        if (window.anyModalOpen || applicationMenuLoader.item?.visible)
            return;
        applicationMenuReturnFocus = window.activeFocusItem || window.activeFileView;
        applicationMenuLoader.active = true;
        applicationMenuLoader.item.open();
    }
    component HistoryButton: NavigationButton {
        id: historyButton
        required property int delta
        property bool held: false
        function destination() {
            const pane = window.activeFileView;
            if (!enabled || !pane.activeLocation || !window.historyAvailable)
                return "";
            const visits = historyMenu.snapshot(pane);
            const target = visits.items[visits.at + delta];
            return target ? window.describeTab(target).address : "";
        }
        onPressed: held = false
        onPressAndHold: {
            held = true;
            window.showHistory(-1, historyButton);
        }
        onClicked: if (!held)
                       window.activeFileView.navigateHistory(delta)
        compact: true
        toolTipText: {
            const target = destination();
            return target ? Format.pair(qsTr("%1: %2"), text, Format.displayPath(target)) : text;
        }
        Accessible.description: toolTipText
        TapHandler {
            acceptedButtons: Qt.RightButton
            onTapped: window.showHistory(-1, historyButton)
        }
    }
    function showHistory(index = -1, anchor = null) {
        const pane = window.activeFileView;
        const model = window.activeFolder;
        if (index >= 0) {
            historyMenu.choose(index);
            historyMenu.close();
            return;
        }
        if (!window.historyAvailable || model.busy || model.refreshing || window.anyModalOpen)
            return;
        // Entering Columns at the same URI need not emit activeLocationChanged.
        if (pane.columnsActive)
            pane.recordColumnsLocation();
        const visits = historyMenu.snapshot(pane);
        if (!visits || visits.at < 0 || visits.at >= visits.items.length)
            return;
        historyMenu.sourcePane = pane;
        historyMenu.sourceModel = model;
        historyMenu.sourceTab = activeTab;
        historyMenu.columns = pane.columnsActive;
        historyMenu.items = visits.items;
        historyMenu.currentAt = visits.at;
        if (anchor)
            historyMenu.popup(anchor, 0, anchor.height);
        else
            historyMenu.popup(pane, Theme.spaceL, Theme.spaceL);
    }
    function showElementHelp() {
        const focused = window.activeFocusItem;
        let name = "";
        let description = "";
        if (focused) {
            try {
                name = String(focused.Accessible.name || "");
                description = String(focused.Accessible.description || "");
            } catch (error) {
                name = "";
                description = "";
            }
        }
        elementHelpDialog.elementName = name;
        elementHelpDialog.elementDescription = description;
        elementHelpDialog.returnFocusItem = focused;
        elementHelpDialog.open();
    }
    function addBookmarkHere(uri = window.activeFolder.canonicalLocation(window.activeFileView.activeLocation)) {
        if (!uri.length || uri.startsWith("search://") || placesModel.busy || !placesModel.ready)
            return;
        if (window.narrowPlaces) {
            placesDrawer.open();
            narrowPlacesSidebar.addCurrent(uri);
        } else {
            widePlaces.addCurrent(uri);
        }
    }
    function activateLocation(locations, logs, index, duplicate) {
        return activateLocationWithHistory(locations, logs, index, duplicate);
    }
    function activateLocationWithHistory(locations, logs, index, duplicate, retained
                                         = closedTabGroups) {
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
                history: view.returnHistory.slice(),
                columnsHistory: view.columnsHistory?.slice() ?? [],
                columnsHistoryIndex: view.columnsHistoryIndex ?? -1
            };
        }
        const layout = duplicate ? logs.find(entry => entry.key === duplicate)?.layout :
                                   next.layout;


        const reuse = !layout && !duplicate && index === tabLocations.length && !secondaryActive
              && view.mode === "list" && !view.renamingEntry && !view.pendingSearchHit &&
              !view.pendingPublication;
        const live = logs.map(entry => entry.key);
        for (const group of retained)
            for (const entry of group.entries)
                live.push(entry.log.key);
        changingLocationTabs = true;
        const accepted = primaryFolder.activateLocationTab(locations[index], JSON.stringify(
                                                               [previous.key, next.key, duplicate,
                                                                live, reuse]));
        changingLocationTabs = false;
        if (!accepted)
            return;
        closedTabGroups = retained;
        jumpLists = logs;
        primaryFolder.setTabRootLocked(!!(next.policy & 2));
        // Never point Fusion's TabBar at an index outside its current model.
        if (index < tabLocations.length)
            activeTab = index;
        tabLocations = locations;
        if (activeTab !== index)
            activeTab = index;
        if (previous !== next) {
            view.returnHistory = layout?.history ? layout.history.slice() : [];
            view.columnsHistory = layout?.columnsHistory?.slice() ?? [];
            view.columnsHistoryIndex = layout?.columnsHistoryIndex ?? -1;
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
                if (reuse && !primaryFolder.busy)
                    view.startFreshTab();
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
    function arrangeTabs(operation, index, to = -1) {
        if (operation === "close" && (jumpLists[index]?.policy & 1))
            return;
        if (operation === "close" && index === 0 && closingWindow && canCloseTab) {
            window.close();
            return;
        }
        if (!tabsReady || index < 0 || index
                >= tabLocations.length)

            return;
        trail(tabLocations.length - 1);
        const entries = tabLocations.map((uri, i) => ({
            uri,
            log: jumpLists[i],
            current: i === activeTab
        }));
        const previous = entries[activeTab];
        let retained = closedTabGroups;
        if (operation === "close" || operation === "left" || operation === "right" || operation === "others") {
            if (entries.length === 1 && operation === "close") {
                if (splitOpen)
                    toggleSplit();
                return;
            }
            const removed = [];
            for (let i = entries.length - 1; i >= 0; --i) {
                const selected = operation === "left" ? i < index : operation === "right" ? i > index
                                     : operation === "others" ? i !== index : i === index;
                if (selected && !(entries[i].log.policy & 1)) {
                    const item = entries.splice(i, 1)[0];
                    item.position = i;
                    removed.unshift(item);
                }
            }
            const count = removed.length;
            if (!count)
                return;
            const start = removed[0].position;
            // Only model locations, never connection forms or raw remote credentials.
            const valid = uri => primaryFolder.canonicalLocation(uri).length > 0;
            if (count <= 128 && removed.every(item => valid(item.uri) && item.log.items.every(valid))) {
                const focusKey = operation === "close" ? removed[0].log.key : previous.log.key;
                retained = retained.slice(-15);
                let total = count;
                for (let i = retained.length - 1; i >= 0; --i) {
                    total += retained[i].entries.length;
                    if (total > 128) {
                        retained = retained.slice(i + 1);
                        break;
                    }
                }
                retained.push({index: start, entries: removed, focusKey});
            }
        } else if (operation === "duplicate") {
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
        const anchor = jumpLists[index].key;
        const next = current >= 0 ? current : operation === "close" ? Math.min(index, entries.length - 1)
                                                                    : entries.findIndex(entry => entry.log.key === anchor);
        activateLocationWithHistory(entries.map(entry => entry.uri), entries.map(entry => entry.log),
                                    next, operation === "duplicate" ? entries[index].log.key : 0,
                                    retained);
    }
    function restoreTab() {
        const closed = closedTabGroups[closedTabGroups.length - 1];
        if (!closed || !canReceiveTab)
            return;
        trail(tabLocations.length - 1);
        const index = Math.min(closed.index, tabLocations.length);
        const locations = tabLocations.slice();
        const logs = jumpLists.slice();
        for (const entry of closed.entries) {
            const position = Math.min(entry.position, locations.length);
            locations.splice(position, 0, entry.uri);
            logs.splice(position, 0, entry.log);
        }
        const focus = logs.findIndex(log => log.key === closed.focusKey);
        activateLocationWithHistory(locations, logs, focus < 0 ? index : focus, 0,
                                    closedTabGroups.slice(0, -1));
    }
    function closeTab() {
        arrangeTabs("close", activeTab);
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
    function openRemoteFavorite(uri) {
        const address = placesModel.remoteFavorite(uri);
        if (!address)
            return false;
        if (placesDrawer.visible)
            placesDrawer.close();
        window.ensureStorageDialog().showAddress(window.activeFileView, address);
        return true;
    }
    function readOnlyReason(model) {
        if (model?.location.startsWith("search://"))
            return qsTr("Search results. Copy files or open their location to edit them.");
        return qsTranslate("StorageDialog", "Read-only volume");
    }
    function navigatePlace(uri) {
        if (openRemoteFavorite(uri))
            return;
        if (activeFileView.navigateTo(uri)) {
            if (placesDrawer.visible) {
                placesDrawer.close();
                activeFileView.forceActiveFocus(Qt.ShortcutFocusReason);
            }
        }
    }
    function openPlaceInNewTab(uri) {
        if (openRemoteFavorite(uri))
            return;
        if (!uri || !uri.length || folder.busy)
            return;
        if (placesDrawer.visible)
            placesDrawer.close();
        openNewTab(uri);
    }
    function startSleepCheckpoint() {
        if (!sleepCheckpointPending)
            return;
        const cycle = sleepCheckpointPending;
        sleepCheckpointPending = 0;
        sleepCopyLimit.stop();
        primaryFolder.checkpointJournal(cycle);
    }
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
    // PasteJob prepares a transfer or performs a move. CopyDialog owns
    // copy announcements. Busy can fall before the final snapshot arrives.
    function publishProgress() {
        const report = pasteReport;
        if (pasteJob.busy) {
            if (report.phase !== 2) {
                announcedPasteStage = "";
                return;
            }
            const stage = progressMilestone(report.processed, report.total) || "start";
            if (stage !== announcedPasteStage && (stage === "start" || verboseProgress)) {
                announcedPasteStage = stage;
                announce(pasteStatusLabel.text, false);
            }
            return;
        }
        if (announcedPasteStage === "done" || ![3, 4, 5].includes(report.phase))
            return;
        announcedPasteStage = "done";
        announce(report.error || pasteStatusLabel.text, report.phase === 5 || report.failed > 0);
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
    /// Every modal is spoken by its own name as it opens (REQ-A11Y-016, spec 21 §3.2):
    /// a dialog at Polite, a conflict at Assertive. The focus move belongs to the dialog.
    function announceOpened(name, assertive) {
        if (name && name.length)
            announce(name, assertive === true);
    }
    // Replace the route and its payload together. A late action must never
    // operate on the next receipt in the shared undo stack.
    function refreshPublishedFolder(directory) {
        primaryFolder.refreshDirectory(directory);
        if (view.activeDirectoryModel !== primaryFolder)
            view.activeDirectoryModel.refreshDirectory(directory);
        if (secondaryLoader.item)
            secondaryLoader.item.fileView.activeDirectoryModel.refreshDirectory(directory);
    }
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
    function openPendingCopyReport() {
        if (pendingCopyReport) {
            pendingCopyReport = false;
            Qt.callLater(() => copyReportLoader.ensure().open());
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
    function offerDownload(url) {
        if (window.anyModalOpen)
            return;
        downloadOffer.webUrl = url;
        window.announceOpened(qsTr("Download in browser"), false);
    }
    function inspectDrop(receiver, uri) {
        if (dropReceiver && dropReceiver.releasedUri)
            dropReceiver.releasedUri = "";
        dropReceiver = receiver;
        if (receiver?.ordinaryDrag)
            pasteJob.inspectDragReturn(uri, receiver.offered, dragSnapshot);
        else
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
    function dragSourceWritable(model, location) {
        return !!model && !!location && model.location === location && model.volumeReadOnly
                === false;

    }
    // The source model can navigate or disappear while another job holds the queue.
    // External offers have no source pane. Their frozen identities remain mandatory.
    function dropOrigin() {
        return draggingUris ? {
                                  model: dragWriteOwner,
                                  location: dragWriteLocation
                              } : null;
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
                                             origin: mode === "move" ? dropOrigin() : null,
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
    function drainDrops() {
        if (!dropSlotFree || !dropQueue.length)
            return;
        const head = dropQueue[0];
        if (head.frozen === null)
            return;
        dropQueue = dropQueue.slice(1);
        if (head.origin && !dragSourceWritable(head.origin.model, head.origin.location)) {
            trashErrorBanner.show(qsTr(
                                      "The selection could not be captured. Select the files again."));
            Qt.callLater(drainDrops);
            return;
        }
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
        clipboardDestination = null;
        pasteJob.beginDrop(head.uri, head.capture, head.frozen, head.mode === "move");
    }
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
                !destination || !owner.writableLocation || owner.newFolderEditing)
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
        clipboardDestination = null;
        pasteJob.begin(destination);
    }
    function cancelPasteRead() {
        if (!pasteView)
            return;
        pasteView = null;
        pendingTransfer = null;
        fileClipboardReader.cancel();
        pasteJob.cancel();
    }
    function pasteFiles(sourceView, mode) {
        if (!pasteJob.busy)
            pendingTransfer = null;
        if (!canPasteFiles || !sourceView?.writableLocation || sourceView.newFolderEditing)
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
        clipboardDestination = {
            view: sourceView,
            model
        };
        pasteJob.begin(model.canonicalLocation(pasteLocation));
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
    function startObservers() {
        primaryFolder.afterFirstFrame();
        placesModel.initialize();
        batchRenameModel.restoreUndo();
    }
    function startInitialViews() {
        const workspace = JSON.parse(primaryFolder.initialWorkspace() || "null");
        const saved = workspace ? [workspace.active, workspace.paths, workspace.views, workspace.policies] : !primaryFolder.busy && !primaryFolder.location.length ? JSON.parse(
                                                                                  primaryFolder.savedTabs(
                                                                                      ) || "null") :
                                                                              null;
        if (saved) {
            if (saved[3])
                saved[3].forEach((value, i) => { trail(i).policy = value; });
            if (saved[2])
                saved[2].forEach((item, index) => {
                    if (item)
                        trail(index).layout = {
                            mode: item[0],
                            zoom: Theme.tabZoomCodes.indexOf(item[1])
                        };
                });
            // Publish policies before constructing tab delegates. Nested JS
            // object changes alone do not notify QML bindings.
            jumpLists = jumpLists.slice();
            tabLocations = saved[1];
            activeTab = saved[0];
        }
        const locked = !!(jumpLists[activeTab]?.policy & 2);
        if (workspace || locked)
            primaryFolder.openDirectory(saved[1][activeTab]);
        else
            primaryFolder.startInitialListing();
        primaryFolder.setTabRootLocked(locked);
        const initial = saved && jumpLists[activeTab]?.layout;
        if (initial)
            startupTabView = {
                index: activeTab,
                uri: saved[1][activeTab],
                mode: initial.mode,
                zoom: initial.zoom
            };
        panelDivider.percent = workspace ? workspace.percent : primaryFolder.primaryPercent();
        placesDivider.preferredBase = primaryFolder.placesWidth();
        workspacePicker.pending = workspace;
        secondaryLocation = workspace ? workspace.split : primaryFolder.splitFolder();
        if (secondaryLocation.length) {
            restoringSplit = true;
            splitOpen = true;
        }
        syncWatchActivity();
        if (!saved)
            tabLocations = [primaryFolder.location];
        freshWindowSession = !saved && !workspace && !secondaryLocation.length;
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
    function showPermanentDelete() {
        showPermanentDeleteFor(activeFileView);
    }
    function showPermanentDeleteFor(sourceView) {
        if (!sourceView?.writableLocation)
            return;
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
        const picker = permanentDeleteLoader.ensure();
        picker.ownerModel = folder;
        picker.treeSources = sourceView.treeActive;
        picker.returnFocusItem = sourceView;
        picker.sourcesJson = sources;
        picker.names = JSON.parse(namesJson);
        picker.otherLinks = folder.selectionHasOtherLinks(sourceView.treeActive);
        picker.open();
    }
    function showMoveDialog() {
        showMoveDialogFor(activeFileView);
    }
    function showMoveDialogFor(sourceView) {
        if (!sourceView?.writableLocation)
            return;
        const folder = sourceView.activeDirectoryModel;
        if (!folder.busy && !folder.trashing) {
            const sources = sourceView.selectionSourcesJson();
            if (!sources.length || sources === "[]") {
                trashErrorBanner.show(qsTr(
                                          "The selection could not be captured. Select the files again."));
                return;
            }
            const picker = moveDialogLoader.ensure();
            picker.sourceSummary = transferSummary(sourceView);
            picker.ownerModel = folder;
            picker.returnFocusItem = sourceView;
            picker.sourcesJson = sources;
            picker.startDirectory = folder.canonicalLocation(folder.location);
            picker.open();
        }
    }
    function transferSummary(view) {
        const model = view.activeDirectoryModel;
        const known = view.treeActive ? model.treeSizedSelectionCount : model.sizedSelectionCount;
        const amount = Format.dataSizeText(view.selectionSizeBytes);
        const size = !known ? qsTr("Size unknown") : known < view.selectionCount
                     ? qsTr("Partial: %1").arg(amount) : qsTr("Selection size: %1").arg(amount);
        //: %1 source folder, %2 selected item count, %3 known size or estimate.
        return qsTr("From %1 · Items: %2 · %3").arg(Format.displayPath(model.location))
                    .arg(view.selectionCount).arg(size);
    }
    function showCopyDialog() {
        showCopyDialogFor(activeFileView);
    }
    function showCopyDialogFor(sourceView) {
        const folder = sourceView.activeDirectoryModel;
        if (!folder.busy && sourceView.selectionCount > 0) {
            const sources = sourceView.selectionSourcesJson();
            if (sources.length && sources !== "[]") {
                const picker = copyToLoader.ensure();
                picker.sourceSummary = transferSummary(sourceView);
                picker.sourcesJson = sources;
                picker.returnFocusItem = sourceView;
                picker.startDirectory = folder.canonicalLocation(folder.location);
                picker.open();
            } else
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
        const model = activeFileView.activeDirectoryModel;
        if (model.busy)
            return;
        if (activeFileView.selectionCount > 1) {
            properties.showSelection(activeFileView);
            return;
        }
        const uri = model.rowUri(activeFileView.currentIndex);
        if (uri.length)
            properties.showFor(uri, model.rowName(activeFileView.currentIndex));
    }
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
    // Only the default Enter chord is contextual. Explicit user bindings win.
    readonly property bool defaultPaneChord: configuredKeys.openNewWindow === undefined
                                             && configuredKeys.openOtherPane === undefined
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
        openFolderOpposite(location);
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
            operations.startFor(sourceView, sources, target.canonicalLocation(target.location));
        } else if (sourceView.selectionCount > 0) {
            trashErrorBanner.show(qsTr(
                                      "The selected objects could not be identified. Refresh the folder and try again."));
        }
    }
    function toggleHidden() {
        activeFileView.currentIndex = folder.toggleHidden(activeFileView.currentIndex);
        activeFileView.forceActiveFocus();
    }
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
        return activateUriWithGesture(model, uri, name, ask, preferred);
    }
    function activateUriWithGesture(model, uri, name, ask, preferred = false, doubleClick = false) {
        if (!model || model.busy || !uri.length)
            return;
        activationStartedMs = Format.dragClockMs();
        activationDirectoryModel = model;
        activationView = view.activeDirectoryModel === model ? view : secondaryLoader.item
                                                               && secondaryLoader.item.fileView.activeDirectoryModel
                                                               === model
                                                               ? secondaryLoader.item.fileView :
                                                                 null;
        riskDialog.returnFocusItem = activationView;
        if (doubleClick)
            activation.openDoubleClick(uri, name);
        else if (preferred)
            activation.openPreferred(uri, name);
        else
            activation.open(uri, name, ask);
    }
    function activateRow(row, ask) {
        activateRowWithGesture(row, ask, activeFileView, false);
    }
    function activateRowFor(row, ask, sourceView) {
        return activateRowWithGesture(row, ask, sourceView);
    }
    function activateRowWithGesture(row, ask, sourceView, doubleClick = false) {
        if (preparingMember)
            return;
        const folder = sourceView.activeDirectoryModel;
        if (sourceView.treeActive) {
            window.activateUriWithGesture(folder, sourceView.treeCurrentUri,
                                          sourceView.treeCurrentName, ask, false, doubleClick);
            return;
        }
        activateEntry(sourceView, folder.rowUri(row), folder.rowName(row),
                      folder.isDirectoryRow(row), ask, doubleClick, row);
    }
    function activateEntry(sourceView, uri, name, directory, ask, doubleClick, row) {
        const folder = sourceView.activeDirectoryModel;
        if (uri.startsWith("archive://")) {
            if (directory)
                sourceView.navigateTo(uri);
            else {
                const location = folder.location;
                preparingMember = true;
                Format.prepareExternalMember(uri, local => {
                    window.preparingMember = false;
                    if (!folder || !sourceView || window.activeFileView !== sourceView
                            || sourceView.activeDirectoryModel !== folder || folder.location
                            !== location || folder.busy || window.otherModalOpen || (row >= 0 && folder.rowUri(row) !== uri))
                        return;
                    if (!local.length)
                        window.announceError(qsTr("Unpack this file before opening it."));
                    else
                        window.activateUriWithGesture(folder, local, name, true);
                });
            }
            return;
        }
        if (!ask && !directory && /\.hicsquery$/i.test(name)) {
            if (uri.startsWith("file:")) {
                sourceView.navigateTo(uri.replace("file:", "search:"));
                return;
            }
            searchDialog.showPortable(sourceView, uri);
            return;
        }
        if (!ask && !directory && folder.archiveCandidate(name)) {
            folder.openPickerArchive(uri, true);
            return;
        }
        window.activateUriWithGesture(folder, uri, name, ask, false, doubleClick);
    }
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
    function dispatchRowAction(view, code) {
        if (view === activeFileView && !anyModalOpen)
            registry.dispatch(code);
    }
    function ensureOrthodoxLayout() {
        // Managed layouts own startup splitting independently of the shortcut scheme.
        if (!windowProfiles.state || windowProfileManaged || windowProfiles.request === "windowApply"
                || windowProfiles.request === "windowUndo")
            return;
        if (orthodoxLayout && !splitOpen && primaryFolder.location.length && !primaryFolder.busy)
            toggleSplit();
    }
    function keysFor(action, defaults) {
        const keys = configuredKeys[action];
        // A hand-edited profile may bypass the editor's conflict check.
        if (action === "view.terminal" && configuredKeys.terminalPanel !== undefined) {
            const panel = Array.from(Format.portableKeys(configuredKeys.terminalPanel,
                                                         ["Ctrl+Alt+T"]));
            return Array.from(Format.portableKeys(keys ?? defaults, defaults)).filter(key =>
            !panel.some(other => keyEditor.identity(other) === keyEditor.identity(key)));
        }
        if (action === "refreshThumbnails" && keys === undefined && Object.values(
                    configuredKeys).some(list => Array.isArray(list) && list.some(key
                                                                                  => keyEditor.identity(
                                                                                         key) === keyEditor.identity(
                                                                                         "Ctrl+Alt+R"))))
            return [];
        if (action === "properties" && keys === undefined && vimMode)
            return defaults.filter(key => key !== "Ctrl+I");
        return keys === undefined ? keyEditor.schemeKeys(configuredKeys._scheme, action, defaults) :
                                    Format.portableKeys(keys, defaults);
    }
    onTabLocationsChanged: Qt.callLater(persistTabs)
    onActiveTabChanged: Qt.callLater(persistTabs)
    onNarrowPlacesChanged: if (!narrowPlaces)
                               placesDrawer.close()
    onSleepCopyReadyChanged: if (sleepCopyReady)
                                 startSleepCheckpoint()
    onWidthChanged: if (geometryReady)
                        Qt.callLater(trackGeometry)
    onHeightChanged: if (geometryReady)
                         Qt.callLater(trackGeometry)
    onSpeechLocationChanged: Qt.callLater(window.speakFolder)
    onSpeechIndexChanged: scheduleCursorSpeech()
    Connections {
        target: window.activeFileView
        function onReadyColumnsItemChanged() {
            if (window.activeFileView.readyColumnsItem)
                window.activeFileView.recordColumnsLocation();
        }
        function onSelectionCountChanged() {
            window.scheduleCursorSpeech();
        }
    }
    function scheduleCursorSpeech() {
        if (speechIndex < 0 || !folder || folder.busy || anyModalOpen ||
                !activeFileView.activeFocus || !extension.navigationSpeechEnabled())
            return;
        cursorSpeech.owner = activeFileView;
        cursorSpeech.location = speechLocation;
        cursorSpeech.index = speechIndex;
        cursorSpeech.restart();
    }
    onDropSlotFreeChanged: if (dropSlotFree)
                               Qt.callLater(drainDrops)
    onClosing: function (event) {
        if (batchExtraction.visible || archiveWork.visible) {
            event.accepted = false;
            return;
        }
        if (trashModel.purgeActive || (trashModel.busy && trashModel.purgeTotal > 0)) {
            event.accepted = false;
            if (trashModel.purgeActive && !trashModel.purgeCancelled)
                trashModel.cancelPurge();
            return;
        }
        persistGeometry();
        fileClipboardReader.cancel();
        pasteJob.cancel();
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
    onActiveChanged: {
        syncWatchActivity();
        if (active)
            archiveWork.returned();
    }
    onVisibilityChanged: {
        syncWatchActivity();
        if (geometryReady)
            Qt.callLater(trackGeometry);
    }
    Component.onCompleted: {
        Format.observeDragWindow(window);
        Format.registerWindowIndex(tabFinder);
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
        shellBridge.restoreExtraWindows();
    }
    onSelectionStatusModelChanged: Qt.callLater(() => {
        if (window.selectionStatusModel)
            window.selectionStatusModel.refreshVolumeSpace();
    })
    onOrthodoxLayoutChanged: Qt.callLater(ensureOrthodoxLayout)
    minimumWidth: 640
    minimumHeight: 480
    width: 1100
    height: 760
    title: qsTr("Ded Pikhto — Files")
    // REQ-I18N-024: the whole layout mirrors for a right-to-left UI. Icons, numbers,
    // paths and shortcuts explicitly opt out where the spec says so (§4.6); everything
    // else inherits the mirrored order.
    LayoutMirroring.enabled: Qt.application.layoutDirection === Qt.RightToLeft
    LayoutMirroring.childrenInherit: true
    color: themeTokens.surface
    background: Rectangle {
        color: window.themeTokens.surface
    }
    font.family: Theme.fontFamily
    header: Rectangle {
        enabled: !activeFileView.newFolderEditing
        height: Math.max(Theme.scaled(headerGrid.columns === 1 && actionStrip.visible ? 120 : 72), headerGrid.implicitHeight
                         + Theme.medium * 2)
        color: Theme.surfaceContainer
        GridLayout {
            id: headerGrid
            // Reserve room for navigation, the chosen path fraction, pinned commands,
            // search and overflow. Selection changes must not change the row count.
            // Linked navigation and copy-across need two additional slots in split mode.
            readonly property real fixedWidth: Theme.scaled((toolbarEditor.profile ? 795 : 815)
                                                   + (window.splitOpen ? 112 : 0))
            readonly property real availableWidth: window.width - 2 * Theme.medium
            readonly property real pathMinimum: Theme.scaled(200)
            readonly property real pathShare: Math.max(pathMinimum, Math.min(
                Math.round(availableWidth * toolbarEditor.navigation.percent / 100),
                availableWidth - fixedWidth))
            columns: toolbarEditor.navigation.rows === 2 || availableWidth < fixedWidth + pathMinimum ? 1 : 2
            rowSpacing: Theme.small
            columnSpacing: Theme.small
            anchors.fill: parent
            anchors.margins: Theme.medium
            GridLayout {
                id: navigationStripItem
                objectName: "navigationToolbar"
                Layout.fillWidth: true
                columnSpacing: window.narrowPlaces ? Theme.spaceXS : Theme.small
                // Leave room for the address and send excess commands back to overflow.
                readonly property var moved: toolbarEditor.navKeys.filter(k =>
                    !toolbarEditor.defaultNavigation.order.includes(k) && !k.startsWith(":") && !k.startsWith("|"))
                readonly property int capacity: Math.max(0, Math.floor(
                    (headerGrid.availableWidth * (headerGrid.columns === 2 ? 0.5 : 1) - Theme.scaled(620)) / Theme.scaled(64)))
                readonly property var spill: {
                    const extra = moved.slice(capacity)
                    if (headerGrid.columns !== 1) return extra
                    // Reserve the path minimum and the application menu before placing navigation.
                    const unit = applicationMenuButton.implicitWidth + columnSpacing
                    const available = headerGrid.availableWidth - Theme.scaled(140)
                    const order = ["firstLocationTab", "forwardButton", "homeButton",
                                   "upButton", "backButton", "placesButton"]
                    const candidates = order.filter(k => toolbarEditor.navKeys.includes(k)
                        && (k !== "firstLocationTab" || window.tabLocations.length === 1))
                    const excess = candidates.length + 1 - Math.floor(available / unit)
                    return extra.concat(candidates.slice(0, Math.max(0, excess)))
                }
                readonly property var slots: toolbarEditor.navKeys.filter(k =>
                    !spill.includes(k) && (k !== "firstLocationTab" || window.tabLocations.length === 1) &&
                    (window.width >= 900 || (!k.startsWith(":") && !k.startsWith("|"))))
                Repeater {
                    model: navigationStripItem.slots.filter(k => k.startsWith("|") || k.startsWith(":"))
                    delegate: Item {
                        required property string modelData
                        Layout.row: 0
                        Layout.column: 2 + navigationStripItem.slots.indexOf(modelData)
                        Layout.fillWidth: modelData.startsWith("|")
                        implicitWidth: Theme.spaceXS
                        implicitHeight: Theme.iconStandard
                        Rectangle {
                            anchors.centerIn: parent
                            width: 1
                            height: parent.height
                            color: Theme.outline
                            visible: parent.modelData.startsWith(":")
                        }
                    }
                }
                NavigationButton {
                    id: applicationMenuButton
                    onClicked: window.openApplicationMenu()
                    objectName: "applicationMenuButton"
                    Layout.row: 0
                    Layout.column: 0
                    text: qsTr("Application menu")
                    toolTipText: qsTr("Application menu")
                    symbol: "menu"
                    compact: true
                    Loader {
                        id: applicationMenuLoader
                        active: false
                        sourceComponent: HicsMenu {
                            objectName: "applicationMenu"
                            parent: applicationMenuButton
                            x: 0
                            y: applicationMenuButton.height + Theme.spaceXS
                            exitFocusTarget: window.applicationMenuReturnFocus
                            property string pendingCommand: ""
                            onClosed: {
                                const code = pendingCommand;
                                pendingCommand = "";
                                if (code.length)
                                    registry.dispatch(code);
                            }
                            ApplicationCommand {
                                objectName: "settingsMenuEntry"
                                actionId: "settingsCenter"
                            }
                            HicsMenu {
                                title: qsTr("File")
                                objectName: "applicationFileMenu"
                                ApplicationCommand {
                                    actionId: "open"
                                }
                                ApplicationCommand {
                                    actionId: "newTab"
                                }
                                ApplicationCommand {
                                    actionId: "newFolder"
                                }
                                ApplicationCommand {
                                    actionId: "newFile"
                                }
                                ApplicationCommand {
                                    objectName: "archiveEditEntry"
                                    actionId: "archiveEdit"
                                    visible: window.zipEditorAvailable
                                }
                                ApplicationCommand {
                                    objectName: "projectFilesEntry"
                                    actionId: "projectFiles"
                                }
                                ApplicationCommand {
                                    objectName: "photoReviewEntry"
                                    actionId: "photoReview"
                                }
                                ApplicationCommand {
                                    objectName: "imageActionsEntry"
                                    actionId: "imageActions"
                                }
                                ApplicationCommand {
                                    objectName: "clipboardDocumentEntry"
                                    actionId: "clipboardDocument"
                                }
                                ApplicationCommand {
                                    actionId: "rename"
                                }
                                ApplicationCommand {
                                    actionId: "trash"
                                }
                                ApplicationCommand {
                                    actionId: "closeTab"
                                }
                                ApplicationCommand {
                                    actionId: "restoreTab"
                                }
                                ApplicationCommand {
                                    objectName: "findWindowTabCommand"
                                    actionId: "findWindowTab"
                                }
                                ApplicationCommand {
                                    objectName: "workspaceCommand"
                                    actionId: "workspaces"
                                }
                            }
                            HicsMenu {
                                title: qsTr("Edit")
                                objectName: "applicationEditMenu"
                                ApplicationCommand {
                                    actionId: "undo"
                                }
                                ApplicationCommand {
                                    actionId: "redo"
                                }
                                ApplicationCommand {
                                    actionId: "cut"
                                }
                                ApplicationCommand {
                                    actionId: "copy"
                                }
                                ApplicationCommand {
                                    actionId: "paste"
                                }
                                ApplicationCommand {
                                    actionId: "batchRename"
                                }
                                ApplicationCommand {
                                    actionId: "copyPath"
                                }
                                ApplicationCommand {
                                    actionId: "copyUri"
                                }
                                ApplicationCommand {
                                    actionId: "properties"
                                }
                            }
                            HicsMenu {
                                title: qsTr("View")
                                objectName: "applicationViewMenu"
                                ApplicationCommand {
                                    actionId: "icons"
                                }
                                ApplicationCommand {
                                    actionId: "list"
                                }
                                ApplicationCommand {
                                    actionId: "columns"
                                }
                                ApplicationCommand {
                                    actionId: "tree"
                                }
                                ApplicationCommand {
                                    actionId: "toggleTreeNode"
                                    visible: window.activeFileView.treeActive
                                }
                                ApplicationCommand {
                                    actionId: "gallery"
                                }
                                ApplicationCommand {
                                    actionId: "hidden"
                                }
                                ApplicationCommand {
                                    actionId: "sort"
                                }
                                ApplicationCommand {
                                    actionId: "split"
                                }
                                ApplicationCommand {
                                    actionId: "customActions"
                                }
                                ApplicationCommand {
                                    actionId: "editContextMenus"
                                }
                                ApplicationCommand {
                                    actionId: "editToolbar"
                                }
                                ApplicationCommand {
                                    actionId: "pairNavigation"
                                    visible: window.splitOpen
                                }
                                ApplicationCommand {
                                    actionId: "checksums"
                                }
                                ApplicationCommand {
                                    actionId: "diskUsage"
                                }
                                ApplicationCommand {
                                    actionId: "findDuplicates"
                                }
                                ApplicationCommand {
                                    actionId: "compareFolders"
                                }
                                ApplicationCommand {
                                    actionId: "toggleTheme"
                                    objectName: "toggleThemeAction"
                                }
                                ApplicationCommand {
                                    actionId: "toggleDensity"
                                }
                                ApplicationCommand {
                                    actionId: "fullscreen"
                                }
                            }
                            HicsMenu {
                                title: qsTr("Go")
                                objectName: "applicationGoMenu"
                                ApplicationCommand {
                                    actionId: "back"
                                }
                                ApplicationCommand {
                                    actionId: "forward"
                                }
                                ApplicationCommand {
                                    actionId: "up"
                                }
                                ApplicationCommand {
                                    actionId: "home"
                                }
                                ApplicationCommand {
                                    actionId: "address"
                                }
                                ApplicationCommand {
                                    actionId: "sidePreview"
                                }
                                ApplicationCommand {
                                    actionId: "places"
                                }
                                ApplicationCommand {
                                    actionId: "openTrash"
                                }
                                ApplicationCommand {
                                    actionId: "historyList"
                                }
                                ApplicationCommand {
                                    actionId: "findVisit"
                                }
                            }
                            HicsMenu {
                                title: qsTr("Help")
                                objectName: "applicationHelpMenu"
                                ApplicationCommand {
                                    actionId: "help"
                                }
                                ApplicationCommand {
                                    actionId: "elementHelp"
                                }
                                ApplicationCommand {
                                    actionId: "keyboardEdit"
                                }
                                ApplicationCommand {
                                    actionId: "crashReports"
                                }
                            }
                        }
                    }
                }
                NavigationButton {
                    onClicked: registry.dispatch("places")
                    objectName: "placesButton"
                    Layout.row: 0
                    Layout.column: 2 + navigationStripItem.slots.indexOf("placesButton")
                    readonly property bool inActions: toolbarEditor.layout.order.includes(objectName)
                                                      || navigationStripItem.spill.includes(objectName)
                    readonly property int collapseOrder: 6
                    readonly property bool inContext: true
                    parent: inActions ? actionStrip : navigationStripItem
                    x: inActions ? actionStrip.position(this) : 0
                    visible: inActions ? actionStrip.commands.includes(this) && !actionStrip.overflow.includes(this)
                                       : navigationStripItem.slots.includes(objectName)
                    text: qsTr("Places")
                    symbol: "folder_special"
                    compact: true
                    checked: window.narrowPlaces ? placesDrawer.visible : window.placesVisible
                }
                NavigationButton {
                    onClicked: window.returnToResults()
                    objectName: "returnToResults"
                    Layout.row: 0
                    Layout.column: 1
                    visible: window.resultReturn?.pane === window.activeFileView &&
                             window.resultReturn?.key === window.trail(window.activeTab).key
                    enabled: !window.anyModalOpen && !window.activeFolder?.busy
                    text: qsTr("Return to results")
                    symbol: "history"
                    compact: true
                }
                HistoryButton {
                    delta: -1
                    objectName: "backButton"
                    Layout.row: 0
                    Layout.column: 2 + navigationStripItem.slots.indexOf("backButton")
                    readonly property bool inActions: toolbarEditor.layout.order.includes(objectName)
                                                      || navigationStripItem.spill.includes(objectName)
                    readonly property int collapseOrder: 6
                    readonly property bool inContext: true
                    parent: inActions ? actionStrip : navigationStripItem
                    x: inActions ? actionStrip.position(this) : 0
                    visible: inActions ? actionStrip.commands.includes(this) && !actionStrip.overflow.includes(this)
                                       : navigationStripItem.slots.includes(objectName)
                    text: qsTr("Back")
                    symbol: "arrow_back"
                    enabled: activeFileView.canNavigateBack
                }
                HistoryButton {
                    delta: 1
                    objectName: "forwardButton"
                    Layout.row: 0
                    Layout.column: 2 + navigationStripItem.slots.indexOf("forwardButton")
                    readonly property bool inActions: toolbarEditor.layout.order.includes(objectName)
                                                      || navigationStripItem.spill.includes(objectName)
                    readonly property int collapseOrder: 6
                    readonly property bool inContext: true
                    parent: inActions ? actionStrip : navigationStripItem
                    x: inActions ? actionStrip.position(this) : 0
                    visible: inActions ? actionStrip.commands.includes(this) && !actionStrip.overflow.includes(this)
                                       : navigationStripItem.slots.includes(objectName)
                    text: qsTr("Forward")
                    symbol: "arrow_forward"
                    enabled: activeFileView.canNavigateForward
                }
                NavigationButton {
                    onClicked: activeFileView.navigateHome()
                    objectName: "homeButton"
                    Layout.row: 0
                    Layout.column: 2 + navigationStripItem.slots.indexOf("homeButton")
                    readonly property bool inActions: toolbarEditor.layout.order.includes(objectName)
                                                      || navigationStripItem.spill.includes(objectName)
                    readonly property int collapseOrder: 6
                    readonly property bool inContext: true
                    parent: inActions ? actionStrip : navigationStripItem
                    x: inActions ? actionStrip.position(this) : 0
                    visible: inActions ? actionStrip.commands.includes(this) && !actionStrip.overflow.includes(this)
                                       : navigationStripItem.slots.includes(objectName)
                    text: qsTr("Home")
                    symbol: "home"
                    compact: true
                }
                NavigationButton {
                    onClicked: activeFileView.navigateUp()
                    objectName: "upButton"
                    Layout.row: 0
                    Layout.column: 2 + navigationStripItem.slots.indexOf("upButton")
                    readonly property bool inActions: toolbarEditor.layout.order.includes(objectName)
                                                      || navigationStripItem.spill.includes(objectName)
                    readonly property int collapseOrder: 6
                    readonly property bool inContext: true
                    parent: inActions ? actionStrip : navigationStripItem
                    x: inActions ? actionStrip.position(this) : 0
                    visible: inActions ? actionStrip.commands.includes(this) && !actionStrip.overflow.includes(this)
                                       : navigationStripItem.slots.includes(objectName)
                    enabled: activeFileView.canNavigateUp
                    toolTipText: {
                        const parent = activeFileView.parentTarget;
                        if (!parent)
                            return qsTr("No parent folder");
                        const uri = activeFileView.activeLocation;
                        const label = uri.startsWith("archive://") && uri.endsWith("!/") ?
                                      qsTr("Leave archive") : text;
                        return Format.pair(qsTr("%1: %2"), label, Format.displayPath(
                                               window.describeTab(parent).address));
                    }
                    Accessible.description: toolTipText
                    text: qsTr("Up")
                    symbol: "arrow_upward"
                    compact: true
                }
                NewHereButton {
                    objectName: "firstLocationTab"
                    Layout.row: 0
                    Layout.column: 2 + navigationStripItem.slots.indexOf("firstLocationTab")
                    readonly property bool inActions: toolbarEditor.layout.order.includes(objectName)
                                                      || navigationStripItem.spill.includes(objectName)
                    readonly property int collapseOrder: 6
                    readonly property bool inContext: window.tabLocations.length === 1
                    parent: inActions ? actionStrip : navigationStripItem
                    x: inActions ? actionStrip.position(this) : 0
                    visible: inActions ? actionStrip.commands.includes(this) && !actionStrip.overflow.includes(this)
                                       : navigationStripItem.slots.includes(objectName)
                }
                Item {
                    id: pathBar
                    objectName: "navigationPathBar"
                    Layout.row: 0
                    Layout.column: 2 + navigationStripItem.slots.indexOf("navigationPathBar")
                    readonly property bool editing: address.activeFocus || address.text
                                                    !== folder.location
                    readonly property string location: activeFileView.activeLocation
                    Layout.minimumWidth: headerGrid.columns === 2 ? headerGrid.pathShare : Theme.scaled(140)
                    Layout.fillWidth: true
                    implicitHeight: Math.max(address.implicitHeight, editPath.implicitHeight)
                    LayoutMirroring.enabled: false
                    LayoutMirroring.childrenInherit: false
                    FilenamePastePolicy {
                        id: addressPaste
                        target: address
                        plainText: true
                    }
                    TextField {
                        id: address
                        onActiveFocusChanged: if (!activeFocus && addressPaste)
                                                  addressPaste.invalidateScope()
                        onAccepted: {
                            const uri = text.trim();
                            if (/^https?:/i.test(uri)) {
                                const web = /[\r\n]/.test(text) ? "" : Format.webDrop(uri);
                                if (!web.length) {
                                    trashErrorBanner.show(qsTr("Could not open the browser."));
                                    return;
                                }
                                window.cancelAddressEdit();
                                window.offerDownload(web);
                                if (downloadOffer.visible)
                                    webDownloadConfirm.forceActiveFocus(Qt.ShortcutFocusReason);
                                return;
                            }
                            if (new RegExp("^(sftp|smb|davs|dav|ftps?|nfs|s3|mtp|gphoto2|afc|"
                                           + "obex|google-drive|onedrive|owncloud|nextcloud)://",
                                           "i").test(uri)) {
                                window.cancelAddressEdit();
                                window.ensureStorageDialog().showAddress(activeFileView, uri);
                            } else if (text === "~" || text.startsWith("~/")) {
                                const target = folder.homeChild(text);
                                if (!target.length)
                                    trashErrorBanner.show(qsTr("Enter a folder inside Home"));
                                else if (activeFileView.navigateTo(target))
                                    window.cancelAddressEdit();
                            } else if (activeFileView.navigateTo(text)) {
                                window.cancelAddressEdit();
                            }
                        }
                        Keys.onEscapePressed: event => {
                            window.cancelAddressEdit();
                            event.accepted = true;
                        }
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
                        color: Theme.mOnSurface
                        selectionColor: Theme.primaryContainer
                        selectedTextColor: Theme.mOnPrimaryContainer
                        selectByMouse: true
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
                        LayoutMirroring.enabled: false
                        LayoutMirroring.childrenInherit: true
                        radius: Theme.radiusLarge
                        color: Theme.surfaceContainerHigh
                        MouseArea {
                            onClicked: window.focusAddress()
                            anchors.fill: parent
                        }
                        ListView {
                            id: crumbs
                            readonly property real inset: Theme.scaled(6)
                            readonly property real availableWidth: Math.max(0,
                                (pinPath.visible ? pinPath.x : editPath.x) - 2 * inset)
                            // ListView estimates contentWidth during layout. Use the polished
                            // measurement so resizing around the pin cannot re-enter layout.
                            property real measuredWidth: 1
                            function measureCrumbs() {
                                measuredWidth = Math.max(1, contentWidth);
                            }
                            onContentWidthChanged: Qt.callLater(measureCrumbs)
                            function revealCurrent() {
                                if (count > 0) {
                                    forceLayout();
                                    positionViewAtIndex(0, ListView.Beginning);
                                }
                            }
                            onModelChanged: Qt.callLater(revealCurrent)
                            onWidthChanged: Qt.callLater(revealCurrent)
                            objectName: "addressCrumbs"
                            x: inset + (window.mirrored ? availableWidth - width : 0)
                            width: Math.min(availableWidth, measuredWidth)
                            height: parent.height
                            clip: true
                            orientation: ListView.Horizontal
                            layoutDirection: window.mirrored ? Qt.LeftToRight : Qt.RightToLeft
                            boundsBehavior: Flickable.StopAtBounds
                            model: placesModel.savedName(pathBar.location) ? [placesModel.savedName(
                                                                                  pathBar.location)] :
                                                                             JSON.parse(
                                                                                 primaryFolder.crumbLabels(
                                                                                     pathBar.location))
                            delegate: Row {
                                id: segment
                                required property int index
                                required property string modelData
                                // Model order is distance from the active directory in both locales.
                                readonly property int depth: index
                                layoutDirection: window.mirrored ? Qt.RightToLeft : Qt.LeftToRight
                                // Give ListView the final delegate extent before Row polish.
                                width: crumbButton.width + (depth > 0 ? separator.width : 0)
                                onWidthChanged: if (depth === 0) Qt.callLater(crumbs.revealCurrent)
                                height: crumbs.height
                                ToolbarButton {
                                    id: crumbButton
                                    onClicked: {
                                        if (segment.depth === 0) {
                                            window.focusAddress();
                                            return;
                                        }
                                        const target = primaryFolder.ancestorLocation(
                                                  pathBar.location, segment.depth);
                                        if (target.length && activeFileView.navigateTo(target))
                                            activeFileView.forceActiveFocus(Qt.MouseFocusReason);
                                    }
                                    objectName: "crumb-" + segment.depth
                                    height: segment.height
                                    // The current directory gets first use of the viewport.
                                    // Ancestors stay scrollable even when it fills the bar.
                                    width: Math.min(implicitWidth, segment.depth === 0
                                                    ? crumbs.availableWidth
                                                    : Math.max(Theme.touchTargetSize, Theme.scaled(40),
                                                               crumbs.availableWidth * 0.6))
                                    text: segment.modelData
                                    checked: segment.depth === 0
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
                                    FileDrop {
                                        objectName: "crumbDrop-" + segment.depth
                                        anchors.fill: parent
                                        host: window
                                        ownerView: window.activeFileView
                                        folderUri: segment.depth ? primaryFolder.ancestorLocation(
                                                                       pathBar.location,
                                                                       segment.depth) :
                                                                   primaryFolder.canonicalLocation(
                                                                       pathBar.location)
                                    }
                                }
                                MaterialIcon {
                                    id: separator
                                    visible: segment.depth > 0
                                    anchors.verticalCenter: parent.verticalCenter
                                    symbol: window.mirrored ? "chevron_left" : "chevron_right"
                                    TapHandler {
                                        onTapped: window.focusAddress()
                                    }
                                    color: Theme.mOnSurfaceVariant
                                }
                            }
                            WheelHandler {
                                onWheel: event => {
                                    const dy = event.pixelDelta.y || event.angleDelta.y / 2;
                                    if (!dy || crumbs.contentWidth <= crumbs.width)
                                        return;
                                    const rtl = crumbs.layoutDirection === Qt.RightToLeft;
                                    const minimum = rtl ? -crumbs.contentWidth : crumbs.originX;
                                    const maximum = minimum + crumbs.contentWidth - crumbs.width;
                                    crumbs.contentX = Math.max(minimum, Math.min(maximum,
                                        crumbs.contentX + (rtl ? -dy : dy)));
                                    event.accepted = true;
                                }
                                target: null
                            }
                        }
                        NavigationButton {
                            id: pinPath
                            readonly property string targetUri: primaryFolder.canonicalLocation(
                                                                    pathBar.location)
                            onClicked: window.addBookmarkHere(targetUri)
                            objectName: "pinCurrentFavorite"
                            anchors.right: editPath.left
                            anchors.verticalCenter: parent.verticalCenter
                            compact: true
                            visible: targetUri.length > 0 && !targetUri.startsWith("search://")
                            enabled: placesModel.ready && !placesModel.busy &&
                                     !folder.busy
                            checked: placesModel.pinnedUris.includes(targetUri)
                            text: checked ? qsTr("Pinned to Favorites") : qsTr("Pin to Favorites")
                            symbol: checked ? "bookmark" : "bookmark_add"
                        }
                        NavigationButton {
                            id: editPath
                            onClicked: window.focusAddress()
                            objectName: "editAddressButton"
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            focusPolicy: Qt.NoFocus
                            compact: true
                            text: qsTr("Folder path")
                            symbol: "edit"
                        }
                    }
                }
                NavigationButton {
                    onClicked: window.cancelAddressEdit()
                    Keys.onEscapePressed: event => {
                        window.cancelAddressEdit();
                        event.accepted = true;
                    }
                    objectName: "cancelAddressButton"
                    Layout.row: 0
                    Layout.column: navigationStripItem.slots.length + 2
                    text: qsTr("Discard path input")
                    symbol: "close"
                    compact: true
                    visible: address.text !== folder.location
                }
            }
            Item {
                id: actionStrip
                readonly property bool tight: constrained || headerGrid.columns === 2 && !toolbarEditor.profile
                                              && headerGrid.availableWidth < Theme.scaled(1640)
                readonly property bool constrained: headerGrid.availableWidth < Theme.scaled(360)
                readonly property real spacing: tight ? Theme.spaceXS :
                                                toolbarEditor.current.compact ? Theme.small : Theme.spaceM
                readonly property bool iconOnly: !toolbarEditor.layout.labels || width < Theme.scaled(1320)
                readonly property var shown: toolbarEditor.shown.concat(navigationStripItem.spill)
                readonly property var commands: {
                    const byName = new Map()
                    for (const child of children)
                        if (child.objectName && child.inContext !== false)
                            byName.set(child.objectName, child)
                    return shown.map(key => byName.get(key)).filter(Boolean)
                }
                readonly property real fullRowWidth: Math.max(0, commands.reduce((w,c) => w + c.implicitWidth + spacing, -spacing))
                readonly property var overflow: {
                    let needed = fullRowWidth
                    const hidden = []
                    if (needed > width) {
                        needed += moreActions.implicitWidth + spacing
                        const candidates = commands.filter(c => c.collapseOrder !== undefined)
                                                   .sort((a,b) => a.collapseOrder - b.collapseOrder)
                        for (const command of candidates) {
                            hidden.push(command)
                            needed -= command.implicitWidth + spacing
                            if (needed <= width) break
                        }
                    }
                    return commands.filter(c => hidden.includes(c))
                }
                readonly property var offsets: {
                    const offsets = new Map()
                    const slots = shown
                    const gaps = slots.filter(key => key.startsWith("|")).length
                    const buttons = commands.filter(c => !overflow.includes(c))
                    if (overflow.length) buttons.push(moreActions)
                    const free = width - buttons.reduce((w,c) => w + c.implicitWidth + spacing, -spacing)
                    let offset = 0
                    let index = 0
                    for (const key of slots.concat("toolbarMore")) {
                        if (key.startsWith("|")) {
                            offset += Math.max(0, free) / gaps
                        } else if (index < buttons.length && buttons[index].objectName === key) {
                            const button = buttons[index++]
                            offsets.set(key, window.mirrored ? width - offset - button.implicitWidth : offset)
                            offset += button.implicitWidth + spacing
                        }
                    }
                    return offsets
                }
                function position(button: Item): real {
                    return offsets.get(button.objectName) ?? 0
                }
                objectName: "actionToolbar"
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                Layout.alignment: Qt.AlignRight
                Layout.preferredWidth: fullRowWidth
                visible: commands.length > 0
                implicitHeight: Theme.toolbarHeight
                // Draw in existing gaps only. Keep the separators out of the
                // command list, focus chain and overflow menu.
                Item {
                    objectName: "toolbarGroupLines"
                    anchors.fill: parent
                    Accessible.ignored: true
                    readonly property var boundaries: {
                        const positions = actionStrip.offsets
                        const lines = []
                        let previous = ""
                        let groupChanged = false
                        for (const key of toolbarEditor.layout.order) {
                            if (key.startsWith("#")) {
                                groupChanged = true
                            } else if (positions.has(key)) {
                                if (previous && groupChanged) {
                                    const x = window.mirrored ? positions.get(previous) : positions.get(key)
                                    lines.push(Math.round(x - actionStrip.spacing / 2))
                                }
                                previous = key
                                groupChanged = false
                            }
                        }
                        return lines
                    }
                    Repeater {
                        model: parent.boundaries
                        delegate: Rectangle {
                            required property int modelData
                            objectName: "toolbarGroupDivider"
                            x: modelData
                            anchors.verticalCenter: parent.verticalCenter
                            width: 1
                            height: Math.min(parent.height, Theme.scaled(22))
                            color: Theme.outlineVariant
                            Accessible.ignored: true
                        }
                    }
                }
                component PinnedCommand: ToolbarButton {
                    horizontalPadding: actionStrip.constrained && !inNavigation ? Theme.rowGap : Theme.medium
                    readonly property bool inNavigation: navigationStripItem.slots.includes(objectName)
                    parent: inNavigation ? navigationStripItem : actionStrip
                    Layout.row: 0
                    Layout.column: 2 + navigationStripItem.slots.indexOf(objectName)
                    x: inNavigation ? 0 : actionStrip.position(this)
                    visible: inNavigation ? true : actionStrip.commands.includes(this) && !actionStrip.overflow.includes(this)
                    compact: inNavigation || actionStrip.iconOnly
                }
                PinnedCommand {
                    onClicked: selectionMenu.popup()
                    objectName: "selectionButton"
                    text: qsTr("Selection")
                    symbol: "select_all"

                    HicsMenu {
                        id: selectionMenu
                        property string pendingPanel: ""
                        function showPanel(panel) {
                            if (panel === "createLink" || panel === "createTar" || panel
                                    === "addToArchive" || panel === "createAesZip" || panel
                                    === "crashReports")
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
                        objectName: "selectionMenu"
                        palette.window: Theme.surfaceContainerHigh
                        palette.windowText: Theme.mOnSurface
                        palette.text: Theme.mOnSurface
                        palette.buttonText: Theme.mOnSurface
                        palette.highlight: Theme.primaryContainer
                        palette.highlightedText: Theme.mOnSurface
                        HicsMenuItem {
                            onTriggered: selectionMenu.launch("commands")
                            objectName: "commandPaletteAction"
                            text: qsTr("Command palette…")
                        }
                        HicsMenuItem {
                            onTriggered: selectionMenu.launch("help")
                            objectName: "shortcutHelpAction"
                            text: qsTr("Keyboard shortcuts")
                        }
                        HicsMenuItem {
                            onTriggered: selectionMenu.launch("keyboardEdit")
                            objectName: "editShortcutAction"
                            text: qsTr("Edit shortcuts")
                        }
                        HicsMenuItem {
                            onTriggered: selectionMenu.launch("crashReports")
                            objectName: "showCrashReportsAction"
                            text: qsTr("Show crash reports")
                        }
                        // Chrome and M03 transitions come from HicsMenu (blob membrane).
                        HicsMenuItem {
                            onTriggered: registry.dispatch("all")
                            objectName: "selectAllAction"
                            text: qsTr("Select all")
                        }
                        HicsMenuItem {
                            onTriggered: registry.dispatch("namedSelections")
                            objectName: "namedSelectionsAction"
                            text: qsTr("Named selections")
                            enabled: namedSets.available
                        }
                        HicsMenuItem {
                            onTriggered: registry.dispatch("pattern")
                            objectName: "selectPatternAction"
                            text: qsTr("Select by pattern…")
                            enabled: activeFileView.entryCount > 0 && !folder.busy
                        }
                        HicsMenuItem {
                            onTriggered: registry.dispatch("invert")
                            objectName: "invertSelectionAction"
                            text: qsTr("Invert selection")
                            enabled: folder.count > 0 && !folder.busy
                        }
                        HicsMenuItem {
                            onTriggered: selectionMenu.launch("addToArchive")
                            objectName: "addToArchiveAction"
                            text: qsTr("Add file to existing archive…")
                            symbol: "folder_zip"
                            enabled: !tarDialog.running && !extraction.running && !!window.folder
                                     && !window.folder.volumeReadOnly && !window.folder.busy
                                     && window.activeFileView.selectionCount === 2
                        }
                        HicsMenuItem {
                            onTriggered: selectionMenu.launch(actionId)
                            objectName: "createLinkAction"
                            actionId: "createLink"
                            commands: window.contextCommands
                            text: command ? command.title : ""
                            symbol: command ? command.symbol : ""
                            enabled: !!command && !command.reason
                        }
                        HicsMenuItem {
                            onTriggered: selectionMenu.launch("createTar")
                            objectName: "createTarAction"
                            text: qsTr("Create TAR archive…")
                            symbol: "folder_zip"
                            enabled: !tarDialog.running && !extraction.running && !!window.folder
                                     && !window.folder.volumeReadOnly && !window.folder.busy
                                     && window.activeFileView.selectionCount > 0
                        }
                        HicsMenuItem {
                            onTriggered: selectionMenu.launch("createAesZip")
                            objectName: "createAesZipAction"
                            text: qsTr("Create encrypted ZIP…")
                            symbol: "folder_zip"
                            enabled: !tarDialog.running && !extraction.running && !!window.folder
                                     && !window.folder.volumeReadOnly && !window.folder.busy
                                     && window.activeFileView.selectionCount > 0
                        }
                        HicsMenuItem {
                            onTriggered: registry.dispatch("extractHere")
                            objectName: "extractHereAction"
                            text: qsTr("Extract beside archive")
                            symbol: "folder_zip"
                            enabled: extraction.available && !tarDialog.running &&
                                     !window.folder.busy && !window.folder.volumeReadOnly
                                     && window.activeFileView.selectionCount >= 1
                        }
                        HicsMenuItem {
                            onTriggered: registry.dispatch("extractTemporary")
                            objectName: "extractTemporaryAction"
                            text: extraction.temporaryTitle
                            symbol: "folder_zip"
                            enabled: extraction.available && !tarDialog.running &&
                                     !window.folder.busy && window.activeFileView.selectionCount
                                     === 1
                        }
                        HicsMenuItem {
                            onTriggered: registry.dispatch("clear")
                            objectName: "deselectAction"
                            text: qsTr("Deselect")
                            enabled: activeFileView.retainedSelectionCount > 0
                        }
                    }
                }
                PinnedCommand {
                    // The view switch is the only way to reach the modes by mouse, so it is
                    // named: a probe has to find the control the user presses, not call
                    // `setMode` behind their back.
                    id: viewButton
                    onClicked: viewMenu.open()
                    objectName: "viewButton"
                    text: activeFileView.compactGrid ? qsTr("Compact grid") : activeFileView.providerActive ? qsTr("Table") :
                                                          activeFileView.iconsActive ? qsTr(
                                                                                           "Icons") :
                                                                                       activeFileView.columnsActive
                                                                                       ? qsTr("Columns") :
                                                                                         activeFileView.galleryActive
                                                                                         ? qsTr("Gallery") :
                                                                                           activeFileView.treeActive
                                                                                           ? qsTr("Tree") :
                                                                                             qsTr("List")
                    //: %1 names the display mode.
                    Accessible.name: qsTr("View: %1").arg(text)
                    toolTipText: Accessible.name
                    trailingSymbol: actionStrip.tight ? "" : "expand_more"
                    symbol: activeFileView.iconsActive ? "grid_view" : activeFileView.columnsActive
                                                         ? "view_column" :
                                                           activeFileView.galleryActive
                                                           ? "gallery_thumbnail" :
                                                             activeFileView.treeActive
                                                             ? "account_tree" : "view_list"
                    compact: inNavigation || actionStrip.tight || (!toolbarEditor.profile ? window.width < Theme.space4XL * 20 : actionStrip.iconOnly)
                    checked: viewMenu.chainOpen
                    contentColor: checked ? Theme.onPrimaryContainer : Theme.onSurface
                    HicsMenu {
                        id: viewMenu
                        property bool telemetryPending: false
                        function showTelemetryWhenClosed() {
                            if (telemetryPending && !chainOpen) {
                                telemetryPending = false;
                                Qt.callLater(() => telemetryDialog.open());
                            }
                        }
                        onChainOpenChanged: showTelemetryWhenClosed()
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
                            onTriggered: viewMenu.chooseMode("icons")
                            text: qsTr("Icons")
                            symbol: "grid_view"
                            choice: true
                            firstChoice: true
                            objectName: "viewMode-icons"
                            checkable: true
                            checked: activeFileView.iconsActive && !activeFileView.compactGrid
                        }
                        HicsMenuItem {
                            onTriggered: viewMenu.chooseMode("compactGrid")
                            text: qsTr("Compact grid")
                            symbol: "view_column"
                            choice: true
                            objectName: "viewMode-compactGrid"
                            checkable: true
                            checked: activeFileView.compactGrid
                        }
                        HicsMenuItem {
                            onTriggered: viewMenu.chooseMode("list")
                            text: qsTr("List")
                            symbol: "view_list"
                            choice: true
                            objectName: "viewMode-list"
                            searchKeywords: qsTr("Details table")
                            checkable: true
                            checked: activeFileView.mode === "list" &&
                                     !activeFileView.providerActive
                        }
                        HicsMenuItem {
                            objectName: "viewMode-provider"
                            visible: !!activeFileView.provider
                            height: visible ? implicitHeight : 0
                            enabled: visible
                            text: activeFileView.provider?.title || ""
                            symbol: "view_list"
                            choice: true
                            checkable: true
                            checked: activeFileView.providerActive
                            onTriggered: viewMenu.chooseMode("provider")
                        }
                        HicsMenuItem {
                            onTriggered: viewMenu.chooseMode("columns")
                            text: qsTr("Columns")
                            symbol: "view_column"
                            choice: true
                            objectName: "viewMode-columns"
                            checkable: true
                            checked: activeFileView.columnsActive
                        }
                        HicsMenuItem {
                            onTriggered: viewMenu.chooseMode("gallery")
                            text: qsTr("Gallery")
                            symbol: "gallery_thumbnail"
                            choice: true
                            objectName: "viewMode-gallery"
                            checkable: true
                            checked: activeFileView.galleryActive
                        }
                        HicsMenuItem {
                            onTriggered: viewMenu.chooseMode("tree")
                            text: qsTr("Tree")
                            symbol: "account_tree"
                            choice: true
                            lastChoice: true
                            objectName: "viewMode-tree"
                            checkable: true
                            checked: activeFileView.treeActive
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
                            objectName: "viewOptionsMenu"
                            title: qsTr("View options")
                            HicsMenuItem {
                                onTriggered: {
                                    viewMenu.telemetryPending = true;
                                    viewMenu.showTelemetryWhenClosed();
                                }
                                objectName: "telemetryAction"
                                text: qsTr("Telemetry…")
                                symbol: "info"
                                enabled: hicsPreferences.ready && !hicsPreferences.busy
                            }
                            HicsMenuItem {
                                onTriggered: registry.dispatch("fullscreen")
                                objectName: "fullscreenAction"
                                text: window.visibility === Window.FullScreen ? qsTr(
                                                                                    "Exit full screen") :
                                                                                qsTr("Full screen")
                                symbol: "fullscreen"
                            }
                            HicsMenuItem {
                                onTriggered: registry.dispatch("spatialMode")
                                objectName: "spatialModeAction"
                                text: qsTr("Open folders in separate windows")
                                symbol: "open_in_new"
                                checkable: true
                                checked: window.spatialMode
                            }
                            HicsMenuItem {
                                onTriggered: activeFileView.activeDirectoryModel.rememberMode(
                                                 activeFileView.mode, true)
                                objectName: "defaultViewAction"
                                text: qsTr("Use this view by default")
                                symbol: "view_list"
                            }
                            HicsMenu {
                                objectName: "iconCaptionMenu"
                                title: qsTr("Second line under icons")
                                enabled: hicsPreferences.ready && !hicsPreferences.busy
                                Repeater {
                                    model: [qsTr("File or folder"), qsTr("File size"), qsTr("Modified"),
                                            qsTr("File type"), qsTr("Image dimensions"), qsTr("No second line")]
                                    delegate: MenuOption {
                                        required property int index
                                        required property string modelData
                                        objectName: "iconCaption" + index
                                        text: modelData
                                        checkable: true
                                        checked: hicsPreferences.iconCaption === index
                                        onTriggered: {
                                            hicsPreferences.requestIconCaption(index);
                                            checked = Qt.binding(() => hicsPreferences.iconCaption === index);
                                        }
                                    }
                                }
                            }
                            HicsMenu {
                                id: folderArtSettings
                                objectName: "folderArtMenu"
                                title: qsTr("Appearance of this folder")
                                enabled: window.activeFileView.zoomFolder.startsWith("file:///") && !folder.busy
                                Repeater {
                                    model: [qsTr("Primary color"), qsTr("Secondary color"),
                                            qsTr("Tertiary color"), qsTr("Neutral color"),
                                            qsTr("Folder icon"), qsTr("Folder with star"),
                                            qsTr("Open folder icon"), qsTr("Use selected image as cover"),
                                            qsTr("Reset folder appearance")]
                                    delegate: MenuOption {
                                        required property int index
                                        required property string modelData
                                        objectName: "folderArt" + index
                                        symbolColor: index < 4 ? [Theme.primary, Theme.secondary, Theme.tertiary, Theme.mOnSurface][index] : Theme.onSurfaceVariant
                                        text: modelData
                                        symbol: index < 5 ? "folder" : index === 5 ? "folder_special"
                                                : index === 6 ? "folder_open" : index === 7 ? "image" : "refresh"
                                        onTriggered: window.editFolderArt(index)
                                    }
                                }
                            }
                            HicsMenuItem {
                                onTriggered: gitInspector.showFor(window.activeFolder.canonicalLocation(
                                              window.activeFileView.activeLocation))
                                objectName: "gitInspectorAction"
                                text: qsTr("Git status…")
                                symbol: "account_tree"
                            }
                            HicsMenu {
                                objectName: "rowRulesMenu"
                                title: qsTr("Row highlighting")
                                enabled: hicsPreferences.ready && !hicsPreferences.busy
                                Repeater {
                                    model: [qsTr("Documents unchanged for 30 days"),
                                            qsTr("Documents unchanged for 90 days"),
                                            qsTr("Documents unchanged for 365 days"),
                                            qsTr("Files from 100 MiB"), qsTr("Files from 1 GiB"),
                                            qsTr("Files from 10 GiB"), qsTr("Execute permission")]
                                    delegate: MenuOption {
                                        required property int index
                                        required property string modelData
                                        function ruleMask() { return index < 3 ? 3 : index < 6 ? 12 : 16; }
                                        readonly property int valueBits: index < 3 ? index + 1
                                                                         : index < 6 ? (index - 2) * 4 : 16
                                        objectName: "rowRule" + index
                                        text: modelData
                                        checkable: true
                                        checked: (hicsPreferences.rowRules & ruleMask()) === valueBits
                                        onTriggered: {
                                            const old = hicsPreferences.rowRules;
                                            const next = (old & ruleMask()) === valueBits ? 0 : valueBits;
                                            hicsPreferences.requestRowRules((old & ~ruleMask()) | next);
                                            checked = Qt.binding(() => (hicsPreferences.rowRules & ruleMask()) === valueBits);
                                        }
                                    }
                                }
                            }
                            HicsMenu {
                                objectName: "folderPurposeMenu"
                                title: qsTr("Folder profile")
                                enabled: window.activeFileView.mode === "list" && !folder.busy
                                         && !folder.refreshing && !folder.sorting
                                Repeater {
                                    model: [qsTr("Default"), qsTr("Photos"), qsTr("Downloads"),
                                            qsTr("Code"), qsTr("Documents")]
                                    delegate: MenuOption {
                                        required property int index
                                        required property string modelData
                                        objectName: "folderPurpose" + index
                                        text: modelData
                                        checkable: true
                                        checked: window.activeFileView.viewPurpose === index
                                        onTriggered: {
                                            const view = window.activeFileView;
                                            if (view.activeDirectoryModel.choosePurpose(index))
                                                view.reloadColumnWidths();
                                            checked = Qt.binding(() => window.activeFileView.viewPurpose === index);
                                        }
                                    }
                                }
                            }
                            HicsMenuItem {
                                onTriggered: activeFileView.activeDirectoryModel.rememberMode(
                                                 activeFileView.mode, false)
                                objectName: "folderViewAction"
                                text: qsTr("Remember view for this folder")
                                symbol: "folder"
                            }
                            HicsMenuItem {
                                onTriggered: activeFileView.changeZoom(1)
                                objectName: "zoomInAction"
                                text: qsTr("Increase icon size")
                                symbol: "zoom_in"
                                enabled: activeFileView.zoomLevel < Theme.iconSizes.length - 1
                            }
                            HicsMenuItem {
                                onTriggered: activeFileView.changeZoom(-1)
                                text: qsTr("Decrease icon size")
                                symbol: "zoom_out"
                                enabled: activeFileView.zoomLevel > 0
                            }
                            HicsMenuItem {
                                onTriggered: activeFileView.resetZoom()
                                text: qsTr("Default icon size")
                                symbol: "restart_alt"
                                enabled: activeFileView.zoomLevel !== Theme.defaultZoom
                            }
                            MenuSeparator {}
                            HicsMenuItem {
                                onTriggered: registry.dispatch("hidden")
                                objectName: "showHiddenAction"
                                text: qsTr("Show hidden files")
                                symbol: "visibility"
                                enabled: !folder.sorting && !folder.refreshing
                                checkable: true
                                checked: folder.showHidden
                            }
                            HicsMenu {
                                objectName: "hideInViewMenu"
                                title: qsTr("Hide without renaming")
                                enabled: !folder.busy && !folder.refreshing && !folder.sorting
                                         && (folder.location.startsWith("/") || folder.location.startsWith("file:///"))
                                         && (folder.personalHidden || (!folder.showHidden && activeFileView.currentIndex >= 0))
                                HicsMenuItem {
                                    onTriggered: folder.hideInView(activeFileView.currentIndex, 1)
                                    objectName: "hideForVisit"
                                    text: qsTr("Hide current item until leaving this folder")
                                    enabled: !folder.showHidden && activeFileView.currentIndex >= 0
                                }
                                HicsMenuItem {
                                    onTriggered: folder.hideInView(activeFileView.currentIndex, 2)
                                    objectName: "hideForPane"
                                    text: qsTr("Hide current item in this pane for this session")
                                    enabled: !folder.showHidden && activeFileView.currentIndex >= 0
                                }
                                HicsMenuItem {
                                    onTriggered: folder.hideInView(-1, 0)
                                    objectName: "clearHiddenRules"
                                    text: qsTr("Clear my hiding rules for this folder")
                                    enabled: folder.personalHidden
                                }
                            }
                            HicsMenuItem {
                                onTriggered: Qt.callLater(() => propertyChooserLoader.ensure().open(
                                                                    ))
                                objectName: "propertyColumnAction"
                                text: qsTr("Property column…")
                                symbol: "view_column"
                                enabled: activeFileView.mode === "list"
                            }
                            HicsMenuItem {
                                onTriggered: activeFileView.toggleDetailColumn(1)
                                objectName: "ownerColumnAction"
                                text: qsTr("Owner column")
                                symbol: "person"
                                enabled: activeFileView.mode === "list"
                                checkable: true
                                checked: activeFileView.showOwners
                            }
                            HicsMenuItem {
                                onTriggered: activeFileView.toggleDetailColumn(2)
                                objectName: "targetColumnAction"
                                text: qsTr("Link target column")
                                symbol: "link"
                                enabled: activeFileView.mode === "list"
                                checkable: true
                                checked: activeFileView.showTargets
                            }
                            MenuSeparator {}
                            HicsMenu {
                                title: qsTr("Selection scrolling")
                                Repeater {
                                    model: [400, 800, 1200, 1600, 2000]
                                    delegate: MenuOption {
                                        required property int modelData
                                        onTriggered: {
                                            hicsPreferences.requestScrollLimit(modelData);
                                            checked = Qt.binding(() => hicsPreferences.scrollLimit
                                                                       === modelData);
                                        }
                                        //: %1 is a pixel measurement. Keep the unit separate.
                                        text: qsTr("%1 px/s").arg(modelData)
                                        checkable: true
                                        checked: hicsPreferences.scrollLimit === modelData
                                        enabled: hicsPreferences.ready && !hicsPreferences.busy
                                    }
                                }
                            }
                            HicsMenu {
                                title: qsTr("Open folders on drag")
                                Repeater {
                                    model: [600, 700, 800, 900]
                                    delegate: MenuOption {
                                        required property int modelData
                                        onTriggered: {
                                            hicsPreferences.requestDragOpenFolderMs(modelData);
                                            checked = Qt.binding(()
                                                                 => hicsPreferences.dragOpenFolderMs
                                                                    === modelData);
                                        }
                                        //: %1 is a delay in milliseconds. Keep the unit separate.
                                        text: qsTr("%1 ms").arg(modelData)
                                        checkable: true
                                        checked: hicsPreferences.dragOpenFolderMs === modelData
                                        enabled: hicsPreferences.ready && !hicsPreferences.busy
                                    }
                                }
                            }
                            HicsMenuItem {
                                onTriggered: {
                                    hicsPreferences.requestSingleClickOpen(
                                                !hicsPreferences.singleClickOpen);
                                    // MenuItem toggles optimistically; only a successful write commits policy.
                                    checked = Qt.binding(() => hicsPreferences.singleClickOpen);
                                }
                                objectName: "singleClickOpenAction"
                                text: qsTr("Open files and folders with one click")
                                symbol: "touch_app"
                                checkable: true
                                checked: hicsPreferences.singleClickOpen
                                enabled: hicsPreferences.ready && !hicsPreferences.busy
                            }
                            HicsMenuItem {
                                onTriggered: {
                                    hicsPreferences.requestSelectionBoxes(
                                                !hicsPreferences.selectionBoxes);
                                    // MenuItem toggles optimistically; only a successful write commits policy.
                                    checked = Qt.binding(() => hicsPreferences.selectionBoxes);
                                }
                                objectName: "selectionBoxesAction"
                                text: qsTr("Show selection checkboxes")
                                symbol: "check_box"
                                checkable: true
                                checked: hicsPreferences.selectionBoxes
                                enabled: hicsPreferences.ready && !hicsPreferences.busy
                            }
                            HicsMenuItem {
                                onTriggered: {
                                    hicsPreferences.requestAutoMountRemovable(
                                                !hicsPreferences.autoMountRemovable);
                                    checked = Qt.binding(() => hicsPreferences.autoMountRemovable);
                                }
                                objectName: "autoMountRemovableAction"
                                text: qsTr("Auto-mount removable drives in Files")
                                symbol: "storage"
                                checkable: true
                                checked: hicsPreferences.autoMountRemovable
                                enabled: hicsPreferences.ready && !hicsPreferences.busy
                            }
                            HicsMenuItem {
                                onTriggered: {
                                    hicsPreferences.requestHoverPreview(
                                                !hicsPreferences.hoverPreview);
                                    // MenuItem toggles optimistically; only a successful write commits policy.
                                    checked = Qt.binding(() => hicsPreferences.hoverPreview);
                                }
                                objectName: "hoverPreviewAction"
                                text: qsTr("Preview cached thumbnails on hover")
                                symbol: "visibility"
                                checkable: true
                                checked: hicsPreferences.hoverPreview
                                enabled: hicsPreferences.ready && !hicsPreferences.busy
                            }
                            HicsMenuItem {
                                onTriggered: {
                                    hicsPreferences.requestRenameSelectBasenameOnly(
                                                !hicsPreferences.renameSelectBasenameOnly);
                                    checked = Qt.binding(()
                                                         => hicsPreferences.renameSelectBasenameOnly);
                                }
                                objectName: "renameSelectBasenameOnlyAction"
                                text: qsTr("Select only the name when renaming files")
                                symbol: "edit"
                                checkable: true
                                checked: hicsPreferences.renameSelectBasenameOnly
                                enabled: hicsPreferences.ready && !hicsPreferences.busy
                            }
                            HicsMenuItem {
                                objectName: "settingsTransferAction"
                                text: qsTr("Transfer settings…")
                                symbol: "import_export"
                                enabled: hicsPreferences.ready && !hicsPreferences.busy
                                onTriggered: Qt.callLater(settingsTransfer.open)
                            }
                            HicsMenu {
                                objectName: "accessibilityMenu"
                                title: qsTr("Accessibility")
                                enabled: hicsPreferences.ready && !hicsPreferences.busy
                                HicsMenuItem {
                                    objectName: "qtAppearanceAction"
                                    text: qsTr("Use Qt system appearance")
                                    checkable: true
                                    checked: Theme.forceQtAppearance
                                    onTriggered: {
                                        hicsPreferences.requestQtAppearance(!Theme.forceQtAppearance);
                                        checked = Qt.binding(() => Theme.forceQtAppearance);
                                    }
                                }
                                HicsMenu {
                                    enabled: !Theme.forceQtAppearance
                                    objectName: "colorSchemeMenu"
                                    title: qsTr("Color scheme")
                                    Repeater {
                                        model: [qsTr("System"), qsTr("Light"), qsTr("Dark")]
                                        delegate: MenuOption {
                                            required property int index
                                            required property string modelData
                                            onTriggered: {
                                                hicsPreferences.requestThemeMode(index);
                                                checked = Qt.binding(() => Theme.themeMode
                                                                           === index);
                                            }
                                            objectName: "colorScheme" + index
                                            text: modelData
                                            checkable: true
                                            checked: Theme.themeMode === index
                                        }
                                    }
                                }
                                HicsMenu {
                                    objectName: "listThumbnailMenu"
                                    title: qsTr("List thumbnail size")
                                    Repeater {
                                        model: [0, 32, 48, 64]
                                        delegate: MenuOption {
                                            required property int modelData
                                            objectName: "listThumbnail" + modelData
                                            //: %1 is the side length of a list thumbnail in pixels.
                                            text: modelData > 0 ? qsTr("%1 px").arg(modelData) : qsTr("Automatic")
                                            checkable: true
                                            checked: hicsPreferences.listThumbnailSize === modelData
                                            onTriggered: {
                                                hicsPreferences.requestListThumbnailSize(modelData);
                                                checked = Qt.binding(() => hicsPreferences.listThumbnailSize === modelData);
                                            }
                                        }
                                    }
                                }
                                HicsMenuItem {
                                    onTriggered: registry.dispatch("toggleDensity")
                                    objectName: "compactRowsAction"
                                    text: window.densityActionText
                                }
                                HicsMenuItem {
                                    onTriggered: {
                                        hicsPreferences.requestReduceMotion(
                                                    !hicsPreferences.reduceMotion);
                                        checked = Qt.binding(() => hicsPreferences.reduceMotion);
                                    }
                                    objectName: "reduceMotionAction"
                                    text: qsTr("Reduce motion")
                                    symbol: "restart_alt"
                                    checkable: true
                                    checked: hicsPreferences.reduceMotion
                                    enabled: hicsPreferences.ready && !hicsPreferences.busy
                                }
                                HicsMenuItem {
                                    onTriggered: {
                                        hicsPreferences.requestHighContrast(
                                                    !hicsPreferences.highContrast);
                                        checked = Qt.binding(() => hicsPreferences.highContrast);
                                    }
                                    objectName: "highContrastAction"
                                    text: qsTr("High contrast")
                                    symbol: "visibility"
                                    checkable: true
                                    checked: hicsPreferences.highContrast
                                    enabled: hicsPreferences.ready && !hicsPreferences.busy
                                }
                                HicsMenu {
                                    objectName: "uiScaleMenu"
                                    title: qsTr("UI scale")
                                    enabled: hicsPreferences.ready && !hicsPreferences.busy
                                    Repeater {
                                        model: [100, 125, 150, 175, 200]
                                        delegate: MenuOption {
                                            required property int modelData
                                            onTriggered: {
                                                hicsPreferences.requestUiScale(modelData);
                                                checked = Qt.binding(() => hicsPreferences.uiScale
                                                                           === modelData);
                                            }
                                            objectName: "uiScale-" + modelData
                                            //: %1 is a percentage without the percent sign.
                                            text: qsTr("%1%").arg(modelData)
                                            checkable: true
                                            checked: hicsPreferences.uiScale === modelData
                                            enabled: hicsPreferences.ready && !hicsPreferences.busy
                                        }
                                    }
                                }
                            }
                            HicsMenuItem {
                                onTriggered: registry.dispatch("vim")
                                objectName: "vimModeAction"
                                text: window.vimMode ? qsTr("Disable Vim mode") : qsTr(
                                                           "Enable Vim mode")
                                symbol: "edit"
                            }
                        }
                    }
                }
                Item {
                    readonly property string text: sortButton.text
                    objectName: "sortSlot"
                    readonly property bool inNavigation: navigationStripItem.slots.includes(objectName)
                    parent: inNavigation ? navigationStripItem : actionStrip
                    Layout.row: 0
                    Layout.column: 2 + navigationStripItem.slots.indexOf(objectName)
                    x: inNavigation ? 0 : actionStrip.position(this)
                    visible: inNavigation ? true : actionStrip.commands.includes(this) && !actionStrip.overflow.includes(this)
                    implicitWidth: Math.max(Theme.touchTargetSize, actionStrip.constrained ? 0 : Theme.scaled(48), sortButton.implicitWidth)
                    implicitHeight: Theme.toolbarHeight
                    ToolbarButton {
                        id: sortButton
                        horizontalPadding: actionStrip.constrained ? Theme.rowGap : Theme.medium
                        onClicked: window.openSortMenu()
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
                        compact: parent.inNavigation || actionStrip.iconOnly
                        enabled: !folder.busy
                        Loader {
                            id: sortMenuLoader
                            active: false
                            sourceComponent: HicsMenu {
                                parent: sortButton
                                objectName: "sortMenu"
                                enabled: !folder.refreshing
                                palette.window: Theme.surfaceContainerHigh
                                palette.windowText: Theme.mOnSurface
                                palette.text: Theme.mOnSurface
                                palette.highlight: Theme.primaryContainer
                                palette.highlightedText: Theme.mOnSurface
                                font.family: Theme.fontFamily
                                // Chrome and M03 transitions come from HicsMenu (blob membrane).
                                HicsMenuItem {
                                    onTriggered: {
                                        activeFileView.forceActiveFocus();
                                        folder.toggleSort();
                                    }
                                    text: folder.sortDescending ? qsTr("Ascending") : qsTr(
                                                                      "Descending")
                                }
                                MenuSeparator {}
                                HicsMenuItem {
                                    onTriggered: {
                                        activeFileView.forceActiveFocus();
                                        folder.sortBy(0, folder.sortDescending);
                                    }
                                    text: qsTr("Name")
                                    checkable: true
                                    checked: folder.sortField === 0
                                }
                                HicsMenuItem {
                                    onTriggered: {
                                        activeFileView.forceActiveFocus();
                                        folder.sortBy(1, folder.sortDescending);
                                    }
                                    text: qsTr("Size")
                                    checkable: true
                                    checked: folder.sortField === 1
                                }
                                HicsMenuItem {
                                    onTriggered: {
                                        activeFileView.forceActiveFocus();
                                        folder.sortBy(3, folder.sortDescending);
                                    }
                                    objectName: "sortAllocated"
                                    text: qsTr("On disk")
                                    checkable: true
                                    checked: folder.sortField === 3
                                }
                                HicsMenuItem {
                                    onTriggered: {
                                        activeFileView.forceActiveFocus();
                                        folder.sortBy(2, folder.sortDescending);
                                    }
                                    text: qsTr("Modified")
                                    checkable: true
                                    checked: folder.sortField === 2
                                }
                                HicsMenuItem {
                                    objectName: "sortTypeDateName"
                                    text: qsTr("Type → newest → name")
                                    checkable: true
                                    checked: folder.groupField === 9 && folder.sortField === 2
                                             && folder.sortDescending && folder.secondarySort === 1
                                    onTriggered: folder.sortTypeDateName()
                                }
                                MenuSeparator {}
                                GroupMenu {
                                    objectName: "groupByMenu"
                                }
                                HicsMenuItem {
                                    onTriggered: {
                                        activeFileView.forceActiveFocus();
                                        folder.setFoldersFirst(folder.mixDirectories);
                                    }
                                    objectName: "foldersFirstAction"
                                    text: qsTr("Folders first")
                                    checkable: true
                                    checked: !folder.mixDirectories
                                }
                            }
                        }
                    }
                    ToolbarButton {
                        onClicked: {
                            folder.cancelSort();
                            activeFileView.forceActiveFocus();
                        }
                        anchors.fill: parent
                        objectName: "cancelSortButton"
                        visible: folder.sorting
                        text: qsTr("Clear sorting")
                        symbol: "close"
                        compact: true
                    }
                }
                PinnedCommand {
                    id: openMenuButton
                    onClicked: openMenu.open()
                    text: qsTr("Open", "verb")
                    symbol: "open_in_new"

                    objectName: "openMenuButton"
                    enabled: !folder.busy && !activation.preparing && !activation.portalBusy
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
                            onTriggered: window.activateRow(activeFileView.currentIndex, false)
                            enabled: activeFileView.currentIndex >= 0
                            symbol: "open_in_new"
                            text: qsTr("Open", "verb")
                        }
                        HicsMenuItem {
                            onTriggered: window.activateRow(activeFileView.currentIndex, true)
                            enabled: activeFileView.currentIndex >= 0
                            symbol: "apps"
                            text: qsTr("Open with…")
                        }
                        HicsMenuItem {
                            onTriggered: shareDialog.showFor(activeFileView, activeFileView.currentIndex)
                            enabled: activeFileView.currentIndex >= 0
                            symbol: "share"
                            text: qsTr("Send to…")
                        }
                        HicsMenuItem {
                            onTriggered: registry.dispatch("externalFile")
                            objectName: "externalFileAction"
                            symbol: "file_open"
                            text: qsTr("Choose external file…")
                        }
                        HicsMenuItem {
                            onTriggered: registry.dispatch("externalFolder")
                            objectName: "externalFolderAction"
                            symbol: "folder"
                            text: qsTr("Choose external folder…")
                        }
                    }
                }
                component StripCommand: ToolbarButton {
                    required property int collapseOrder
                    property bool inContext: true
                    readonly property bool inNavigation: navigationStripItem.slots.includes(objectName)
                    parent: inNavigation ? navigationStripItem : actionStrip
                    Layout.row: 0
                    Layout.column: 2 + navigationStripItem.slots.indexOf(objectName)
                    x: inNavigation ? 0 : actionStrip.position(this)
                    visible: inNavigation ? inContext : actionStrip.commands.includes(this) && !actionStrip.overflow.includes(this)
                    compact: inNavigation || !toolbarEditor.layout.labels
                }
                StripCommand {
                    onClicked: registry.dispatch("copy")
                    collapseOrder: activeFileView.selectionCount > 0 ? 11 : -2
                    objectName: "copyFilesButton"
                    text: qsTr("Copy")
                    symbol: "content_copy"
                    enabled: activeFileView.selectionCount > 0 && !folder.busy
                }
                StripCommand {
                    onClicked: registry.dispatch("copyTo")
                    collapseOrder: 2
                    objectName: "copyToButton"
                    text: qsTr("Copy to…")
                    symbol: "file_copy"
                    enabled: activeFileView.selectionCount > 0 && !folder.busy
                }
                StripCommand {
                    onClicked: window.pasteFiles(window.activeFileView)
                    collapseOrder: window.canPasteFiles ? 10 : -1
                    objectName: "pasteFilesButton"
                    text: qsTr("Paste")
                    symbol: "content_paste"
                    enabled: !folder.volumeReadOnly && window.canPasteFiles && !folder.busy &&
                             !folder.trashing
                }
                StripCommand {
                    onClicked: window.showMoveDialog()
                    collapseOrder: 3
                    objectName: "moveToButton"
                    text: qsTr("Move to…")
                    symbol: "drive_file_move"
                    enabled: !folder.volumeReadOnly && activeFileView.selectionCount > 0 &&
                             !folder.busy && !folder.trashing
                }
                StripCommand {
                    onClicked: registry.dispatch("rename")
                    collapseOrder: 8
                    objectName: "renameButton"
                    text: qsTr("Rename")
                    symbol: "edit"
                    enabled: !folder.volumeReadOnly && !folder.busy && !folder.creatingDirectory
                             && activeFileView.selectionCount > 0
                }
                StripCommand {
                    onClicked: registry.dispatch("newFolder")
                    collapseOrder: 12
                    objectName: "newFolderButton"
                    text: qsTr("Create folder")
                    symbol: "create_new_folder"
                    enabled: !folder.volumeReadOnly && !folder.busy && !folder.creatingDirectory
                }
                StripCommand {
                    onClicked: registry.dispatch("newFile")
                    collapseOrder: 1
                    objectName: "newFileButton"
                    text: qsTr("Create file")
                    symbol: "note_add"
                    enabled: !folder.volumeReadOnly && !folder.busy && !folder.creatingDirectory
                }
                StripCommand {
                    onClicked: registry.dispatch("search")
                    collapseOrder: 13
                    objectName: "globalSearchButton"
                    text: qsTr("Find in subfolders")
                    symbol: "search"
                    enabled: !window.anyModalOpen && !activeFileView.newFolderEditing
                }
                StripCommand {
                    onClicked: filterBar.open()
                    collapseOrder: 4
                    checked: filterBar.visible
                    objectName: "filterButton"
                    text: qsTr("Filter this folder")
                    symbol: "filter_alt"
                }
                StripCommand {
                    onClicked: registry.dispatch("split")
                    collapseOrder: 7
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

                    checked: window.splitOpen
                }
                StripCommand {
                    onClicked: registry.dispatch("pairNavigation")
                    collapseOrder: 12
                    inContext: window.splitOpen
                    objectName: "pairNavigationButton"
                    text: pairedNavigation.commandText
                    symbol: "link"
                    enabled: pairedNavigation.linked || pairedNavigation.available
                    checked: pairedNavigation.linked
                }
                StripCommand {
                    onClicked: window.sendToOtherPanel()
                    collapseOrder: 6
                    objectName: "copyToOtherPanelButton"
                    //: %1 identifies the affected pane.
                    text: qsTr("Copy to other panel: %1").arg(window.otherFileView
                                                              ? window.otherFileView.activeLocation :
                                                                "")
                    symbol: "file_copy"

                    inContext: window.splitOpen
                    enabled: activeFileView.selectionCount > 0 && !folder.busy
                             && window.otherFileView &&
                             !window.otherFileView.activeDirectoryModel.busy
                             && window.otherFileView.activeDirectoryModel.location.length > 0 &&
                             !window.anyModalOpen
                }
                StripCommand {
                    onClicked: window.showProperties()
                    collapseOrder: 5
                    objectName: "propertiesButton"
                    text: qsTr("Properties")
                    symbol: "info"
                    enabled: (activeFileView.treeActive ? activeFileView.treeCurrentUri.length > 0 :
                                                          activeFileView.currentIndex >= 0
                                                          && activeFileView.currentIndex
                                                          < folder.count) && !folder.busy
                }
                PinnedCommand {
                    onClicked: collection.open()
                    objectName: "collectionButton"
                    //: %1 is the number of references in the collection.
                    text: qsTr("Temporary collection (%1)").arg(collection.records.length)
                    symbol: "inventory_2"

                    checked: collectionDrop.containsDrag || collection.records.length > 0
                    DropArea {
                        id: collectionDrop
                        onEntered: drag => drag.accepted = !collection.checking &&
                                   drag.formats.includes("text/uri-list") && !!(drag.supportedActions & Qt.CopyAction)
                        onDropped: drop => collection.acceptDrop(drop)
                        anchors.fill: parent
                    }
                }
                PinnedCommand {
                    id: trashTarget
                    onClicked: trashPanel.open()
                    objectName: "trashButton"
                    text: qsTr("Trash")
                    symbol: "delete"

                    DropArea {
                        onEntered: drag => {
                            drag.accepted = !window.dragCopyOnly && !!(drag.supportedActions
                                                                       & Qt.CopyAction) &&
                                    !drag.formats.includes("application/x-hics-archive-lease");
                        }
                        onDropped: drop => {
                            drop.accepted = false;
                            const origin = window.dropOrigin();
                            const model = origin ? origin.model :
                                                   window.activeFileView.activeDirectoryModel;
                            if (window.dragCopyOnly || drop.formats.includes(
                                        "application/vnd.portal.filetransfer")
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
                                                                               origin,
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
                        anchors.fill: parent
                        keys: ["text/uri-list"]
                        enabled: !window.dragCopyOnly && !window.anyModalOpen
                                 && window.dropQueue.length < 8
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
                StripCommand {
                    onClicked: recoveryDialog.open()
                    collapseOrder: 0
                    objectName: "recoveryButton"
                    text: qsTr("Operation journal")
                    symbol: "history"
                }
                StripCommand {
                    onClicked: registry.dispatch("refresh")
                    collapseOrder: 9
                    objectName: "refreshFilesButton"
                    text: qsTr("Refresh")
                    symbol: "refresh"
                }
                Repeater {
                    model: toolbarEditor.extras
                    delegate: StripCommand {
                        required property string modelData
                        readonly property var command: registry.actions.find(a => a.code === modelData.slice(1))
                        onClicked: registry.dispatch(modelData.slice(1))
                        collapseOrder: 1
                        inContext: !!command
                        objectName: modelData
                        text: command?.title ?? ""
                        symbol: command?.symbol || "list"
                        enabled: !!command && !command.reason
                    }
                }
                ToolbarButton {
                    id: moreActions
                    horizontalPadding: actionStrip.constrained ? Theme.rowGap : Theme.medium
                    onClicked: moreMenu.popup(moreActions, mirrored ? 0 : width - moreMenu.width, height)
                    objectName: "toolbarMore"
                    x: actionStrip.position(this)
                    symbol: "more_horiz"
                    text: qsTr("More actions")
                    compact: true
                    visible: actionStrip.overflow.length > 0
                    HicsMenu {
                        id: moreMenu
                        property ToolbarButton pending: null
                        onClosed: {
                            const command = pending
                            pending = null
                            if (command && command.enabled && command.inContext) command.clicked()
                        }
                        objectName: "toolbarMoreMenu"
                        Instantiator {
                            onObjectAdded: (index, item) => moreMenu.insertAction(index, item)
                            onObjectRemoved: (index, item) => moreMenu.removeAction(item)
                            model: actionStrip.overflow
                            delegate: Action {
                                required property var modelData
                                onTriggered: {
                                    moreMenu.pending = modelData
                                    moreMenu.close()
                                }
                                objectName: "more-" + modelData.objectName
                                text: modelData.text
                                enabled: modelData.enabled
                                checked: modelData.checked
                            }
                        }
                    }
                }
            }
        }
    }
    Connections {
        function onModeChanged() {
            Qt.callLater(window.persistTabs);
        }
        function onZoomLevelChanged() {
            Qt.callLater(window.persistTabs);
        }
        target: view
    }
    HicsMenu {
        id: tabMenu
        property int row: -1
        readonly property string transferError: qsTr(
                                                    "Tab unavailable. Copy a local tab again in the other window.")
        function policies() {
            return window.tabLocations.map((_, i) => window.jumpLists[i]?.policy ?? 0);
        }
        function closable(index) {
            return !(window.jumpLists[index]?.policy & 1) && !window.folder.creatingDirectory
                    && (window.closingWindow || window.tabsReady);
        }
        function togglePolicy(bit) {
            if (!window.tabsReady || row < 0 || row >= window.tabLocations.length)
                return;
            const log = window.trail(row);
            log.policy = (log.policy ?? 0) ^ bit;
            window.jumpLists = window.jumpLists.slice();
            if (row === window.activeTab)
                primaryFolder.setTabRootLocked(!!(log.policy & 2));
            window.persistTabs();
        }
        function copyForWindow(index) {
            const location = window.tabLocations[index];
            const uri = location ? primaryFolder.localDestination(location) : "";
            if (!uri.length || !uri.startsWith(primaryFolder.rootLocation()) || !Format.copyTab(
                        window, uri)) {
                tabNotice.show(qsTr("Cannot copy this tab. Choose a local folder."));
                return;
            }
            tabNotice.show(qsTr(
                               "Tab copied. Paste it in another Files window within two minutes."));
        }
        function pasteFromWindow() {
            if (!Format.pasteTab(window))
                tabNotice.show(transferError);
        }
        objectName: "locationTabMenu"
        HicsMenuItem {
            onTriggered: tabMenu.togglePolicy(1)
            objectName: "pinLocationTab"
            enabled: window.tabsReady
            text: (window.jumpLists[tabMenu.row]?.policy & 1) ? qsTr("Unpin tab") : qsTr("Pin tab")
        }
        HicsMenuItem {
            onTriggered: tabMenu.togglePolicy(2)
            objectName: "lockLocationTab"
            enabled: window.tabsReady
            text: (window.jumpLists[tabMenu.row]?.policy & 2) ? qsTr("Unlock tab path") : qsTr("Lock tab path")
        }
        HicsMenuItem {
            onTriggered: window.arrangeTabs("others", tabMenu.row)
            objectName: "closeOtherLocationTabs"
            enabled: window.tabsReady && tabMenu.policies().some((value, i) => i !== tabMenu.row && !(value & 1))
            text: qsTr("Close other tabs")
        }
        HicsMenuItem {
            onTriggered: window.arrangeTabs("duplicate", tabMenu.row)
            objectName: "duplicateLocationTab"
            enabled: window.tabsReady
            text: qsTr("Duplicate tab")
        }
        HicsMenuItem {
            onTriggered: window.arrangeTabs("left", tabMenu.row)
            text: qsTr("Close tabs to the left")
            enabled: window.tabsReady && tabMenu.row > 0
        }
        HicsMenuItem {
            onTriggered: window.arrangeTabs("right", tabMenu.row)
            text: qsTr("Close tabs to the right")
            enabled: window.tabsReady && tabMenu.row + 1 < window.tabLocations.length
        }
        HicsMenuItem {
            onTriggered: window.arrangeTabs("move", tabMenu.row, tabMenu.row - 1)
            text: qsTr("Move tab left")
            enabled: window.tabsReady && tabMenu.row > 0
        }
        HicsMenuItem {
            onTriggered: window.arrangeTabs("move", tabMenu.row, tabMenu.row + 1)
            text: qsTr("Move tab right")
            enabled: window.tabsReady && tabMenu.row + 1 < window.tabLocations.length
        }
        HicsMenuItem {
            onTriggered: window.arrangeTabs("close", tabMenu.row)
            enabled: tabMenu.closable(tabMenu.row)
            text: qsTr("Close")
        }
        HicsMenuItem {
            onTriggered: tabMenu.copyForWindow(tabMenu.row)
            text: qsTr("Copy tab for another window")
            enabled: window.canReceiveTab
        }
        HicsMenuItem {
            onTriggered: tabMenu.pasteFromWindow()
            text: qsTr("Paste tab from another window")
            enabled: window.canReceiveTab
        }
    }
    HicsMenu {
        id: historyMenu
        property var items: []
        property int currentAt: -1
        property Item sourcePane: null
        property var sourceModel: null
        property int sourceTab: -1
        property bool columns: false

        function snapshot(pane) {
            if (pane.columnsActive)
                return {
                    items: pane.columnsHistory.slice(),
                    at: pane.columnsHistoryIndex
                };
            return JSON.parse(pane.activeDirectoryModel.historyJson());
        }
        function choose(index) {
            const pane = sourcePane;
            if (!pane || pane !== window.activeFileView || sourceTab !== window.activeTab ||
                    !sourceModel || sourceModel !== window.activeFolder || sourceModel.busy
                    || sourceModel.refreshing || pane.columnsActive !== columns || index
                    === currentAt || index < 0 || index >= items.length)
                return;
            // A tab switch, a new branch or eviction may have reused this index.
            const live = snapshot(pane);
            if (live.at !== currentAt || live.items.length !== items.length || !items.every((uri,
                                                                                             i) => uri
                                                                                                   === live.items[i]))
                return;
            if (columns)
                pane.navigateHistory(index - currentAt);
            else
                sourceModel.goHistory(index);
        }
        onAboutToShow: currentIndex = currentAt
        onOpened: {
            if (currentIndex < 0)
                currentIndex = currentAt;
            if (currentIndex >= 0)
                contentItem.positionViewAtIndex(currentIndex, ListView.Contain);
        }
        onClosed: Qt.callLater(() => {
            if (historyMenu.visible)
                return;
            const pane = historyMenu.sourcePane;
            historyMenu.sourcePane = null;
            historyMenu.sourceModel = null;
            historyMenu.items = [];
            historyMenu.currentAt = -1;
            if (pane && pane === window.activeFileView && pane.activeFocus && !window.anyModalOpen
                    && !pane.newFolderEditing && !pane.renamingEntry)
                pane.focusContent();
        })
        objectName: "historyMenu"
        title: qsTr("Navigation history")
        exitFocusTarget: sourcePane
        Instantiator {
            model: historyMenu.items
            onObjectAdded: (index, object) => historyMenu.insertItem(index, object)
            onObjectRemoved: (index, object) => historyMenu.removeItem(object)
            delegate: MenuItem {
                id: visit
                required property int index
                required property string modelData
                onTriggered: window.showHistory(index)
                objectName: "historyEntry-" + index
                text: Format.displayPath(modelData)
                checked: index === historyMenu.currentAt
                Accessible.role: Accessible.MenuItem
                Accessible.name: text
                Accessible.checkable: true
                Accessible.checked: checked
                hoverEnabled: true
                indicator: null
                arrow: null
                padding: Theme.padM
                horizontalPadding: Theme.padL
                font.family: Theme.fontFamily
                font.pointSize: Theme.menuTextPointSize
                implicitWidth: implicitContentWidth + leftPadding + rightPadding
                implicitHeight: Math.max(Theme.touchTargetSize, Theme.space4XL,
                                         implicitContentHeight + topPadding + bottomPadding)
                background: MenuPlate {
                    control: visit
                }
                contentItem: RowLayout {
                    spacing: Theme.spaceM
                    MaterialIcon {
                        symbol: visit.checked ? "check" : "history"
                        font.pixelSize: Theme.iconSizes[1]
                        color: visit.checked ? Theme.onTertiaryContainer : Theme.onSurfaceVariant
                    }
                    Text {
                        Layout.fillWidth: true
                        Layout.minimumWidth: 0
                        text: visit.text
                        textFormat: Text.PlainText
                        font: visit.font
                        color: visit.checked ? Theme.onTertiaryContainer : Theme.onSurface
                        elide: Text.ElideMiddle
                    }
                }
            }
        }
    }
    // Even a non-interruptible backend must get a best-effort checkpoint.
    Timer {
        id: sleepCopyLimit
        onTriggered: window.startSleepCheckpoint()
        interval: 1200
    }
    Connections {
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
            operations.suspendExtras();
            window.sleepCheckpointPending = cycle;
            if (window.sleepCopyReady)
                window.startSleepCheckpoint();
            else
                sleepCopyLimit.restart();
        }
        function onResumed() {
            window.sleepCheckpointPending = 0;
            sleepCopyLimit.stop();
            operations.resumeExtras();
            searchDialog.resumeIdle();
            primaryFolder.setThumbnailPaused(false);
            const job = copyDialog.reportJob;
            if (window.sleepPausedCopy && job.busy && job.pauseRequested)
                job.requestPause(false);
            window.sleepPausedCopy = false;
            primaryFolder.refresh();
            primaryFolder.refreshVolumeSpace();
            placesModel.refresh();
            window.storageDialogRef?.revalidateMounts();
        }
        target: sleepMonitor
    }
    ChecksumDialog {
        id: checksums
        objectName: "checksums"
    }
    DiskUsage {
        id: diskUsage
        onReveal: (pane, hit) => {
            if (pane && pane === window.activeFileView) {
                if (filterBar.visible)
                    filterBar.close();
                pane.revealSearchHit(hit);
            }
        }
        objectName: "diskUsage"
    }
    CompareFolders {
        id: compareFolders
        onTrashPrepared: sources => window.activeFolder.trashTreeSources(sources)
        onPrepared: requests => {
            copyDialog.beginUpdate(requests);
        }
        canUpdate: window.transferJobsIdle && !pasteJob.prepared && !copyDialog.visible && !copyDialog.minimized
        objectName: "compareFolders"
    }
    PlacesModel {
        id: placesModel
        property var collapsedBookmarkGroups: []
        property var previousVolumes: []
        property string missingVolume: ""
        function containsLocation(root, uri) {
            return root.length > 0 && (uri === root || uri.startsWith(root + "/"));
        }
        function savedName(uri) {
            if (!uri || !uri.startsWith("search:///.hics-saved/"))
                return "";
            const row = JSON.parse(entries || "[]").find(item => item.kind === "saved" && item.uri
                                                                 === uri);
            return row ? row.label : qsTr("Saved search");
        }
        readonly property list<string> pinnedUris: JSON.parse(entries || "[]").filter(row => !
                                                                                             !row.bookmarkId).map(
                                                       row => row.uri)
        readonly property string tagFolder: ready && (collapsed & 8) && (widePlaces.visible
                                                                         || placesDrawer.visible)
                                            ? widePlaces.currentUri : ""
        readonly property bool tagHidden: !!window.activeFolder?.showHidden
        function refreshTags() {
            scanTags(tagFolder, tagHidden);
        }
        onVolumesChanged: {
            const next = JSON.parse(volumes || "[]");
            const removed = previousVolumes.find(v => containsLocation(v.uri, widePlaces.currentUri)
                && !next.some(n => n.uri === v.uri));
            if (removed)
                missingVolume = removed.uri;
            else if (next.some(n => n.uri === missingVolume))
                missingVolume = "";
            previousVolumes = next;
            window.storageDialogRef?.revalidateMounts();
        }
        onTagFolderChanged: Qt.callLater(refreshTags)
        onTagHiddenChanged: if (tagFolder.length)
                                Qt.callLater(refreshTags)
        objectName: "placesModel"
    }
    QtObject {
        id: sidePreview
        property bool shown: false
        readonly property bool below: window.width < Theme.scaled(window.splitOpen ? 1250 : 980)
                                      && !(window.splitOpen && window.height < Theme.scaled(720))
        function focusPanel() {
            const panel = below ? previewBelow.item : previewRight.item;
            if (panel)
                panel.focusPreview();
        }
        function toggle() {
            shown = !shown;
            window.activeFileView.focusContent();
        }
    }
    Component {
        id: sidePreviewComponent
        FocusScope {
            id: side
            function focusPreview(): void {
                const target = scroll.visible && sideText.length ? sideText : side;
                target.forceActiveFocus(Qt.ShortcutFocusReason);
            }
            readonly property bool shortPanel: height < Theme.scaled(148)
            readonly property var pane: window.activeFileView
            readonly property var model: window.activeFolder
            readonly property int row: window.speechIndex
            readonly property var node: pane?.readyTreeItem?.rows[row] ?? null
            property string name: ""
            property string uri: ""
            property string identity: ""
            property bool directory: false
            property bool scheduled: false

            function invalidate() {
                if (scheduled)
                    return;
                scheduled = true;
                Qt.callLater(updateEntry);
            }
            function updateEntry() {
                scheduled = false;
                const valid = pane && model && !pane.switching && !model.busy && row >= 0 && (
                          pane.treeActive ? !!node : row < model.count);
                const next = !valid ? "" : pane.treeActive ? node.uri : model.rowUri(row);
                const stamp = !valid ? "" : pane.treeActive ? node.sourceSnapshot : model.rowSourceSnapshot(
                                                                  row);
                if (next === uri && identity === stamp)
                    return;
                decoder.cancel();
                scroll.contentItem.contentY = 0;
                identity = stamp;
                uri = next;
                name = !valid ? "" : pane.treeActive ? node.name : model.rowName(row);
                directory = valid && (pane.treeActive ? node.directory : model.isDirectoryRow(row));
                if (uri.length && !directory && identity.length)
                    decoder.inspect(uri);
            }

            onPaneChanged: invalidate()
            onModelChanged: invalidate()
            onRowChanged: invalidate()
            onNodeChanged: invalidate()
            Component.onCompleted: invalidate()
            Component.onDestruction: decoder.cancel()
            Keys.onEscapePressed: event => {
                if (!event.modifiers) {
                    event.accepted = true;
                    window.activeFileView.focusContent();
                }
            }
            objectName: "sidePreviewPanel"
            Connections {
                function onDataChanged() {
                    side.invalidate();
                }
                function onModelReset() {
                    side.invalidate();
                }
                function onRowsInserted() {
                    side.invalidate();
                }
                function onRowsRemoved() {
                    side.invalidate();
                }
                function onLayoutChanged() {
                    side.invalidate();
                }
                function onBusyChanged() {
                    side.invalidate();
                }
                function onRefreshingChanged() {
                    side.invalidate();
                }
                function onSortingChanged() {
                    side.invalidate();
                }
                function onFilterStateChanged() {
                    side.invalidate();
                }
                function onLocationChanged() {
                    side.invalidate();
                }
                target: side.model
            }
            Connections {
                function onSwitchingChanged() {
                    side.invalidate();
                }
                target: side.pane
            }
            PreviewModel {
                id: decoder
                objectName: "sidePreviewModel"
            }
            Rectangle {
                anchors.fill: parent
                anchors.margins: side.shortPanel ? Theme.spaceXS : Theme.spaceS
                radius: Theme.radiusLarge
                color: Theme.mSurfaceContainer
                border.width: side.activeFocus ? 2 : 1
                border.color: side.activeFocus ? Theme.focusRingColor : Theme.mOutlineVariant
                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: side.shortPanel ? Theme.spaceXS : Theme.spaceM
                    spacing: side.shortPanel ? 0 : Theme.spaceS
                    RowLayout {
                        Layout.fillWidth: true
                        Label {
                            objectName: "sidePreviewName"
                            Layout.fillWidth: true
                            Layout.minimumWidth: 0
                            text: side.name || qsTr("Preview panel")
                            textFormat: Text.PlainText
                            elide: Text.ElideMiddle
                            color: Theme.mOnSurface
                        }
                        ToolbarButton {
                            onClicked: registry.dispatch("sidePreview")
                            objectName: "closeSidePreview"
                            compact: true
                            text: qsTranslate("QuickView", "Close")
                            symbol: "close"
                        }
                    }
                    Item {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        Layout.minimumHeight: 0
                        clip: true
                        Image {
                            id: picture
                            anchors.fill: parent
                            visible: !side.scheduled && !decoder.busy && decoder.kind === "image"
                            source: visible ? decoder.imageSource : ""
                            fillMode: Image.PreserveAspectFit
                            asynchronous: true
                            cache: false
                            Accessible.role: Accessible.Graphic
                            Accessible.name: side.name
                        }
                        ScrollView {
                            id: scroll
                            anchors.fill: parent
                            visible: !side.scheduled && !decoder.busy && decoder.kind === "text"
                            contentWidth: availableWidth
                            clip: true
                            TextArea {
                                id: sideText
                                readOnly: true
                                selectByMouse: true
                                persistentSelection: true
                                ContextMenu.menu: ReadOnlyTextMenu { editor: sideText }
                                Accessible.name: side.name
                                background: null
                                padding: 0
                                selectionColor: Theme.primaryContainer
                                selectedTextColor: Theme.onPrimaryContainer
                                objectName: "sidePreviewText"
                                width: scroll.availableWidth
                                text: scroll.visible ? decoder.text : ""
                                textFormat: Text.PlainText
                                wrapMode: Text.Wrap
                                color: Theme.mOnSurface
                            }
                        }
                        Label {
                            anchors.centerIn: parent
                            width: parent.width
                            maximumLineCount: Math.max(1, Math.floor(parent.height / Theme.scaled(20)))
                            elide: Text.ElideRight
                            visible: !scroll.visible && (!picture.visible || picture.status
                                                         !== Image.Ready)
                            text: !side.uri ? qsTranslate("GalleryView",
                                                          "Choose a file to preview.") :
                                              side.directory ? qsTranslate("FileDelegate",
                                                                           "Folder") :
                                                               side.scheduled || decoder.busy
                                                               || picture.status === Image.Loading
                                                               ? qsTranslate("GalleryView",
                                                                             "Preparing preview…") :
                                                                 decoder.kind === "error"
                                                                 || picture.status === Image.Error
                                                                 ? qsTranslate("GalleryView",
                                                                               "The preview could not be prepared.") :
                                                                   qsTranslate("GalleryView",
                                                                               "No preview is available for this type. Open the file to view it.")
                            horizontalAlignment: Text.AlignHCenter
                            wrapMode: Text.Wrap
                            color: Theme.mOnSurfaceVariant
                        }
                    }
                }
            }
        }
    }
    readonly property PlacesSidebar narrowPlacesSidebar: drawerContent.item
    Drawer {
        id: placesDrawer
        property var pendingPlacePaste: null
        onAboutToShow: pendingPlacePaste = null
        onOpened: narrowPlacesSidebar.focusSidebar()
        onClosed: {
            const request = pendingPlacePaste;
            pendingPlacePaste = null;
            if (!request || !window.narrowPlaces || request.view !== window.activeFileView
                    || request.location !== window.activeFileView.activeLocation)
                return;
            const index = narrowPlacesSidebar.positionOf(request.id);
            if (index < 0)
                return;
            const list = narrowPlacesSidebar?.navigationItem;
            const row = list.model.get(index);
            if (row.uri === request.uri)
                list.pastePlace(row, true);
        }
        Connections {
            target: narrowPlacesSidebar?.navigationItem ?? null
            function onPasteAfterClose(request) {
                if (!placesDrawer.opened || placesDrawer.pendingPlacePaste)
                    return;
                placesDrawer.pendingPlacePaste = request;
                placesDrawer.close();
            }
        }
        onAboutToHide: narrowPlacesSidebar?.cancelPaste()
        objectName: "placesDrawer"
        edge: window.mirrored ? Qt.RightEdge : Qt.LeftEdge
        width: Math.min(Theme.space2XL * 10, window.width - Theme.space3XL)
        height: window.height
        modal: true
        interactive: window.narrowPlaces && !window.activeFileView.newFolderEditing &&
                     !narrowPlacesSidebar?.bookmarkPointerDown && !narrowPlacesSidebar
                     ?.reorderActive
        closePolicy: narrowPlacesSidebar?.reorderActive || placesModel.editingBookmarks
                     ? Popup.NoAutoClose : Popup.CloseOnEscape | Popup.CloseOnPressOutside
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
        Loader {
            id: drawerContent
            anchors.fill: parent
            focus: true
            active: window.narrowPlaces
            // Retain search and editing state after the first compact layout.
            onLoaded: active = true
            sourceComponent: PlacesSidebar {
                presentation: windowProfiles.layout?.places ?? -1
                onTagHit: hit => {
                    if (hit.parentUri !== currentUri)
                        return;
                    placesDrawer.close();
                    searchDialog.reveal(window.activeFileView, hit);
                }
                onStorageRequested: {
                    placesDrawer.close();
                    window.ensureStorageDialog().showFor(window.activeFileView);
                }
                onTrashRequested: {
                    placesDrawer.close();
                    trashPanel.open();
                }
                onRecentRequested: {
                    placesDrawer.close();
                    searchDialog.showRecent(window.activeFileView);
                }
                onNavigateRequested: uri => window.navigatePlace(uri)
                onNewTabRequested: uri => window.openPlaceInNewTab(uri)
                objectName: "narrowPlacesSidebar"
                places: placesModel
                currentUri: window.activeFolder.canonicalLocation(
                                window.activeFileView.activeLocation)
                currentLocation: window.activeFileView.activeLocation
                returnFocusItem: window.activeFileView
                Shortcut {
                    onActivated: placesModel.cancelBookmarkEdit()
                    sequence: "Escape"
                    autoRepeat: false
                    enabled: placesDrawer.visible && !window.otherModalOpen
                             && placesModel.editingBookmarks && !narrowPlacesSidebar.menuOpen &&
                             !narrowPlacesSidebar.searchComposing
                }
                // Scope the shortcut to the popup. A focused delegate may be recycled
                // during model changes, so key bubbling alone cannot own dismissal.
                Shortcut {
                    onActivated: placesDrawer.close()
                    sequences: window.keysFor("places", window.placesKeys)
                    autoRepeat: false
                    enabled: placesDrawer.visible && !window.otherModalOpen &&
                             !window.activeFileView.newFolderEditing && !narrowPlacesSidebar
                             ?.reorderActive
                }
            }
        }
    }
    Connections {
        function onAboutToQuit() {
            window.persistGeometry();
        }
        target: Qt.application
    }
    Connections {
        function onBusyChanged() {
            if (window.folder.busy)
                cursorSpeech.stop();
            else
                Qt.callLater(window.speakFolder);
        }
        target: window.folder
    }
    Timer {
        id: cursorSpeech
        property FileView owner
        property string location
        property int index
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
            const summary = qsTr("Selected: %1 of %Ln", "", owner.entryCount).arg(Format.number(
                                                                                      owner.selectionCount));
            window.announce(Format.pair(qsTr("%1. %2"), description, summary), false);
        }
        interval: 120
    }
    Timer {
        id: copyFinishedSpeech
        // Orca discards a second Announcement from one application within 100 ms.
        // A two-file copy can finish in about 70 ms, so keep the polite completion
        // after the start announcement instead of losing it at the screen reader.
        interval: 200
        onTriggered: {
            const report = copyDialog.report;
            if (copyDialog.reportJob.busy || !window.copySpeechSpoken.length
                    || window.copySpeechSpoken === "done" || ![3, 4, 5].includes(report.phase))
                return;
            window.copySpeechSpoken = "done";
            const completed = report.phase === 3;
            const message = completed ? window.progressMessage("done", report.processed,
                                                               report.total, report.failed,
                                                               report.error) : copyDialog.phaseText;
            window.announce(message, report.phase === 5 || report.failed > 0);
        }
    }
    Connections {
        // Busy can fall before the final snapshot arrives; announce completion
        // once the terminal phase is actually visible, not at the busy edge only.
        function maybeCopyFinished() {
            if (copyDialog.reportJob.busy || !window.copySpeechSpoken.length
                    || window.copySpeechSpoken === "done" || ![3, 4, 5].includes(
                        copyDialog.report.phase))
                return;
            if (!copyFinishedSpeech.running)
                copyFinishedSpeech.restart();
        }
        function onBusyChanged() {
            Qt.callLater(window.publishDesktopProgress);
            const report = copyDialog.report;
            if (copyDialog.reportJob.busy) {
                copyFinishedSpeech.stop();
                desktopProgress.invalidateCompletion();
                window.pendingMoveNotice = null;
                window.completionTarget = null;
                window.confirmNotificationUndo = false;
                window.copySpeechSpoken = "start";
                const count = report.total || (report.phase === 1 ? copyDialog.pasteSourceCount :
                                                                    0);


                window.announce(window.progressMessage("start", 0, count, 0, ""), false);
            } else {
                window.sleepPausedCopy = false;
                maybeCopyFinished();
            }
        }
        function onSnapshotChanged() {
            Qt.callLater(window.publishDesktopProgress);
            Qt.callLater(maybeCopyFinished);
            if (!window.verboseProgress || !window.copySpeechSpoken.length
                    || window.copySpeechSpoken === "done" || !copyDialog.reportJob.busy)
                return;
            const report = copyDialog.report;
            const stage = window.progressMilestone(report.processed, report.total);
            if (report.phase === 2 && stage.length && stage !== window.copySpeechSpoken) {
                window.copySpeechSpoken = stage;
                window.announce(window.progressMessage(stage, report.processed, report.total, 0, ""),
                                false);
            }
        }
        target: copyDialog.reportJob
    }
    Connections {
        function onSnapshotChanged() {
            Qt.callLater(window.publishProgress);
            Qt.callLater(window.publishDesktopProgress);
        }
        function onBusyChanged() {
            Qt.callLater(window.publishProgress);
            Qt.callLater(window.publishDesktopProgress);
            if (pasteJob.busy)
                window.announcedPasteStage = "";
            else
                batchRenameModel.restoreUndo();
        }
        target: pasteJob
    }
    Connections {
        function onErrorChanged() {
            window.announceError(folder.error);
        }
        target: folder
    }
    Connections {
        function onFilesCopiedToClipboard(count) {
            //: %n is the number of items successfully published to the file clipboard.
            window.announce(qsTr("Copied %n items to the clipboard", "", count), false);
        }
        function onClipboardErrorChanged() {
            window.announceError(folder.clipboardError);
        }
        target: folder
    }
    Connections {
        function onPreparationErrorChanged() {
            window.announceError(activation.preparationError);
        }
        function onPortalErrorChanged() {
            portalDetails.checked = false;
            if (activation.portalError.length)
                window.announceError(qsTr("The system could not open the file. Check the default application and access permissions."));
        }
        target: activation
    }
    Connections {
        function onOpened() {
            window.announceOpened(properties.accessibleName, false);
        }
        target: properties
    }
    Connections {
        function onOpened() {
            window.announceOpened(properties.annotationDialog.accessibleName, false);
        }
        target: properties.annotationDialog
    }
    Connections {
        target: properties.annotationDialog?.metadata ?? null
        function onAnnotationStatusChanged() {
            if (target.annotationStatus === 2 && placesModel.tagFolder.length)
                Qt.callLater(placesModel.refreshTags);
        }
    }
    Connections {
        function onOpened() {
            window.announceOpened(properties.aclDialog.accessibleName, false);
        }
        target: properties.aclDialog
    }
    Connections {
        function onOpened() {
            window.announceOpened(riskDialog.accessibleName, true);
        }
        target: riskDialog
    }
    Connections {
        function onOpened() {
            window.announceOpened(permanentDelete.accessibleName, false);
        }
        target: permanentDelete
    }
    Connections {
        function onOpened() {
            window.announceOpened(recoveryDialog.accessibleName, false);
        }
        target: recoveryDialog
    }
    Connections {
        function onOpened() {
            window.announceOpened(copyDialog.accessibleName, false);
        }
        target: copyDialog
    }
    Connections {
        function onOpened() {
            window.announceOpened(copyReport.accessibleName, false);
        }
        target: copyReport
    }
    Connections {
        function onOpened() {
            window.announceOpened(moveDialog.accessibleName, false);
        }
        target: moveDialog
    }
    Connections {
        function onOpened() {
            window.announceOpened(quickView.accessibleName, false);
        }
        target: quickView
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
        objectName: "a11yProgress"
        visible: false
    }
    /// The window's error channel, as a dialog failure would use it: the text is
    /// translated here and announced Assertive, and reported back for the probe.
    Item {
        id: a11yFailure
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
        objectName: "a11yFailure"
        visible: false
    }
    Connections {
        function onCompletionNotice() {
            const folder = batchRenameDialog?.sourceFolder ?? "";
            window.pendingMoveNotice = null;
            window.completionTarget = {
                folder: folder,
                receipt: batchRenameModel.undoReceipt()
            };
            desktopProgress.complete(window.title, qsTr("File operations"), qsTr("Open folder"),
                                     qsTranslate("ExtractionPanel", "Undo"),
                                     batchRenameModel.canUndo);
        }
        target: batchUndoBar
    }
    Connections {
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
                if (undo || trashModel.busy || trashPanel.batchRunning || trashPanel.confirming || copyDialog.visible
                        || copyReportLoader.showing || batchRenameDialogLoader.showing
                        || pasteJob.busy)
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
                if (copyDialog.visible || copyReportLoader.showing
                        || batchRenameDialogLoader.showing || pasteJob.busy)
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
                if (copyDialog.visible || copyReportLoader.showing || !route.receipt
                        || batchRenameModel.undoReceipt() !== route.receipt || (
                            batchRenameDialogLoader.showing && batchRenameDialog.report.outcome
                            !== "applied"))
                    return;
            } else if (batchRenameDialogLoader.showing)
                return;
            activation.presentDesktopRequest(window, "");
            if (rename) {
                if (batchRenameDialogLoader.showing)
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
                if (copyReportLoader.showing) {
                    copyReport.showResults = false;
                    copyReport.undoArmed = true;
                } else {
                    window.confirmNotificationUndo = true;
                    if (copyDialog.visible) {
                        window.pendingCopyReport = true;
                        copyDialog.close();
                    } else
                        copyReportLoader.ensure().open();
                }
            } else {
                if (copyDialog.visible)
                    copyDialog.close();
                if (copyReportLoader.showing)
                    copyReport.close();
                Qt.callLater(() => window.activeFileView.navigateTo(target));
            }
        }
        target: desktopProgress
    }
    RecoveryDialog {
        id: recoveryDialog
        onSourceRestored: operationId => {
            if (operationId.length && trashErrorBanner.reviewOp === operationId)
                trashErrorBanner.visible = false;
        }
        onAboutToShow: {
            returnFocusItem = window.activeFileView;
            trashErrorBanner.retireReviewNotice();
        }
        onAboutToHide: copyDialog.reportJob.cancelReportLoad()
        onCancelCopyReportLoadRequested: copyDialog.reportJob.cancelReportLoad()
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
        pathResolver: primaryFolder
        returnFocusItem: window.activeFileView
        hasCopyReport: copyDialog.reportJob.hasReport
        restoringCopyReport: copyDialog.reportJob.restoringReport
        canLoadCopyReport: !copyDialog.reportJob.busy && !copyDialog.reportJob.savingReport
        copyReportLoadStatus: copyDialog.reportJob.reportStatus
        copyReportLoadError: copyDialog.reportJob.reportError
    }
    // Create the popup synchronously on the first command. Keep the instance
    // for subsequent opens, including its focus and signal connections.
    component DialogHost: Loader {
        readonly property bool showing: item?.visible ?? false
        active: false
        function ensure() {
            active = true;
            return item;
        }
    }
    readonly property CopyReportDialog copyReport: copyReportLoader.item
    DialogHost {
        id: copyReportLoader
        objectName: "copyReportLoader"
        sourceComponent: CopyReportDialog {
            onOpened: {
                if (window.confirmNotificationUndo && copyJob.canUndo)
                    undoArmed = true;
                window.confirmNotificationUndo = false;
            }
            onAboutToShow: returnFocusItem = window.activeFileView
            onShowDirectory: directory => {
                window.pendingReportDirectory = directory;
                window.pendingReportView = returnFocusItem;
                copyReport.close();
            }
            onClosed: window.openPendingReportDirectory()
            copyJob: copyDialog.reportJob
            returnFocusItem: window.activeFileView
        }
    }
    DialogHost {
        id: propertyChooserLoader
        objectName: "propertyChooserLoader"
        sourceComponent: PropertyColumnDialog {
            onOpened: window.announceOpened(accessibleName, false)
            objectName: "propertyChooser"
            pane: window.activeFileView
        }
    }
    PropertiesDialog {
        id: properties
        onCloudCopy: (owner, source, target) => operations.startFor(owner, source, target)
        returnFocusItem: window.activeFileView
    }
    TrashModel {
        id: trashModel
        onRestored: folder => {
            if (trashPanel.batchRunning)
                return;
            window.completionTarget = {
                folder: folder,
                restored: true
            };
            desktopProgress.complete(window.title, qsTr("Restored from trash"), qsTr("Open folder"),
                                     "", false);
        }
        onBusyChanged: if (!busy)
                           batchRenameModel.restoreUndo()
        objectName: "trashModel"
    }
    HM.MotionHost {
        id: windowMotionStage
        parent: Overlay.overlay
        anchors.fill: parent
        z: quickView.z + 1
        policy: Motion.reduced ? HM.MotionPolicy.Off : HM.MotionPolicy.Full
    }
    // Qt owns modal stacking, focus and exit. Each layer has its own channel
    // so closing the permissions editor never replays the parent entrance.
    component DialogArrival: Binding {
        id: arrival
        required property Dialog surface
        readonly property HM.MotionValue progress: HM.MotionValue {
            profile: HM.MotionProfile.Compact
            target: arrival.surface?.visible ? 1 : 0
        }
        Component.onCompleted: windowMotionStage.track(progress)
        target: surface
        property: "scale"
        when: !!surface && surface.visible
        value: 0.975 + 0.025 * progress.value
    }
    DialogArrival {
        surface: properties
    }
    DialogArrival {
        surface: properties.aclDialog
    }
    DialogArrival {
        surface: window.batchRenameDialog
    }
    QuickView {
        id: quickView
        motionStage: windowMotionStage
        onOpenRequested: (uri, name) => window.activateUriWithGesture(
                                            window.activeFileView.activeDirectoryModel, uri, name,
                                            false, true)
        onClosed: {
            if (searchDialog.visible)
                searchDialog.focusResults();
            else
                window.finishPreviewTab();
        }
        onAboutToShow: returnFocusItem = searchDialog.visible ? null : window.activeFileView
        returnFocusItem: window.activeFileView
    }
    FilePicker {
        id: pastePicker
        objectName: "pastePicker"
        controlPrefix: "pasteFolder"
        localOnly: true
        category: "paste"
        mode: FilePicker.SelectFolder
        accessibleName: qsTr("Paste into folder")
        confirmText: qsTranslate("FileView", "Paste")
        property string targetUri: ""
        property var sourceModel: null
        function choose(owner) {
            if (!owner?.pasteEnabled || !window.canPasteFiles)
                return;
            returnFocusItem = owner;
            sourceModel = owner.activeDirectoryModel;
            startDirectory = sourceModel.canonicalLocation(owner.activeLocation);
            targetUri = "";
            open();
        }
        onOpened: window.announceOpened(accessibleName, false)
        onPicked: (uris, sources) => targetUri = uris[0]
        onClosed: {
            const owner = returnFocusItem;
            const target = targetUri;
            targetUri = "";
            if (!target)
                return;
            if (!owner || owner !== window.activeFileView || !sourceModel
                    || owner.activeDirectoryModel !== sourceModel || sourceModel.busy
                    || sourceModel.canonicalLocation(owner.activeLocation) !== startDirectory ||
                    !owner.pasteEnabled || !window.canPasteFiles) {
                trashErrorBanner.show(qsTr("The destination is unavailable."));
                return;
            }
            window.beginTransfer(owner, "", target, -1, "");
        }
    }
    DialogHost {
        id: copyToLoader
        sourceComponent: FilePicker {
            id: copyToPicker
            property string sourcesJson: ""
            readonly property bool sameDirectory: !!currentUri && currentUri === startDirectory
            objectName: "copyToPicker"
            controlPrefix: "copyTo"
            category: "copyTo"
            localOnly: true
            mode: FilePicker.SelectFolder
            accessibleName: qsTr("Copy to…")
            confirmText: sameDirectory ? qsTr("Create copies here") : qsTr("Copy here")
            onPicked: (uris, sources) => {
                if (!opened || uris.length !== 1 || uris[0] !== currentUri || !returnFocusItem)
                    return;
                const view = returnFocusItem;
                returnFocusItem = null;
                operations.startFor(view, sourcesJson, destination.location, sameDirectory);
            }
        }
    }
    readonly property MoveDialog moveDialog: moveDialogLoader.item
    DialogHost {
        id: moveDialogLoader
        objectName: "moveDialogLoader"
        sourceComponent: MoveDialog {
            property var ownerModel: null
            writeAllowed: !!ownerModel && !ownerModel.volumeReadOnly
            onMoveRequested: (directory, sources) => {
                if (ownerModel && !ownerModel.volumeReadOnly)
                    ownerModel.moveSourcesTo(sources, directory);
                else
                    trashErrorBanner.show(qsTr(
                                              "The selection could not be captured. Select the files again."));
            }
            returnFocusItem: window.activeFileView
        }
    }
    TrashPanel {
        id: trashPanel
        Shortcut {
            onActivated: registry.dispatch("clearTrash")
            sequences: clearTrashKey.sequences
            autoRepeat: false
            enabled: trashPanel.opened && !trashPanel.clearTrashReason.length
        }
        dispatcher: registry
        onListingReady: (count, error) => {
            const summary = error || qsTranslate("FileView", "%n entries", "", count);
            window.announceOpened(Format.pair(qsTr("%2. %1"), summary, accessibleName), !!error);
        }
        onAboutToShow: returnFocusItem = window.activeFileView
        onOpenOriginal: original => {
            if (returnFocusItem)
                returnFocusItem.navigateTo(original);
        }
        returnFocusItem: window.activeFileView
    }
    Dialog {
        id: tarDialog
        property bool checkZip: false
        property bool stopping: false
        property var owner: null
        property string sources: ""
        property string filename: ""
        property bool running: false
        property string notice: ""
        property bool adding: false
        property bool fromCollection: false
        property string estimate: ""
        property bool encrypted: false
        property int compression: 6
        readonly property string summary: encrypted && owner ? owner.aesSummary : ""
        readonly property bool validSecret: !encrypted || (summary.includes(":") && aesPassword.length > 0 && aesPassword.text
                                                           === aesConfirm.text &&
                                                           !aesPassword.blocked &&
                                                           !aesConfirm.blocked)
        function dismissNotice() {
            notice = "";
            if (window.completionTarget?.tar) {
                window.completionTarget = null;
                desktopProgress.invalidateCompletion();
            }
        }
        function prepare(useAes = false, add = false, collected = "") {
            if (running || !window.folder)
                return;
            dismissNotice();
            const snapshot = collected || window.activeFileView.selectionSourcesJson();
            const names = JSON.parse(window.folder.sourceNamesJson(snapshot) || "[]");
            if (!names.length) {
                notice = qsTr("Select local files in one folder.");
                return;
            }
            const target = add ? window.folder.archiveAddTarget(snapshot) : -1;
            if (add && (names.length !== 2 || target < 0)) {
                notice = qsTr(
                            "Select one .zip or .tar archive and one regular file in the same folder.");
                return;
            }
            owner = window.folder;
            sources = snapshot;
            encrypted = useAes;
            compression = 6;
            if (encrypted)
                owner.previewAes(snapshot);
            adding = add;
            fromCollection = !!collected;
            estimate = add ? Format.dataSizeText(window.activeFileView.selectionSizeBytes || "0") :
                             "";
            //: %1 is the selected source name and %2 the archive to rewrite.
            filename = fromCollection ? "Collection.tar" : add ? qsTr("Add %1 to %2").replace(/%[12]/g, token => names[token === "%1"
                                                                                   ? 1 - target :
                                                                                     target]) :
                             names[0] + (encrypted ? ".zip" : ".tar");
            checkZip = useAes || (add && names[target].toLowerCase().endsWith(".zip"))
            zipReview.inspect(checkZip ? snapshot : "", add ? "zip-add-" + target : "zip")
            open();
        }
        onOpened: (encrypted ? aesPassword : tarCancel).forceActiveFocus()
        onClosed: window.activeFileView.forceActiveFocus()
        function submit() {
            if (running || !validSecret || !opened || (checkZip && !zipReview.ready))
                return;
            if (adding) {
                running = !!owner && owner === window.folder && owner.addToArchive(sources);
                notice = running ? qsTr("Adding one file…") : qsTr(
                                       "The selection changed. Select the files again.");
                accept();
                return;
            }
            running = !!owner && (encrypted ? owner.createAesZip(sources, aesPassword.text, compression) :
                                              fromCollection ? owner.createCollectionTar(sources) : owner.createTar(sources));
            notice = running ? (encrypted ? qsTr("Creating encrypted ZIP…") : qsTr(
                                                "Creating TAR…")) : qsTr(
                                   "Select local files in one folder.");
            accept();
        }
        onAboutToHide: {
            if (encrypted && owner)
                owner.previewAes("");
            aesPassword.resetSecret();
            aesConfirm.resetSecret();
        }
        objectName: "tarDialog"
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(520, parent ? parent.width - Theme.space2XL : 520)
        modal: true
        focus: true
        padding: Theme.space2XL
        background: Rectangle {
            radius: Theme.blobLargeRadius
            color: Theme.surfaceContainerHigh
        }
        contentItem: ColumnLayout {
            objectName: "tarOptions"
            spacing: Theme.spaceM
            Label {
                Layout.fillWidth: true
                text: tarDialog.adding ? qsTr("Add file to existing archive…") :
                                         tarDialog.encrypted ? qsTr("Create ZIP with AES-256") :
                                                               qsTr("Create TAR archive")
                color: Theme.mOnSurface
                font.pixelSize: Theme.fontLarge
                wrapMode: Text.Wrap
            }
            Label {
                objectName: "archiveOutputDirectory"
                Layout.fillWidth: true
                //: %1 is the local directory where the archive will be written.
                text: qsTr("Destination folder: %1").arg(tarDialog.owner ? Format.displayPath(tarDialog.owner.location) : "")
                textFormat: Text.PlainText
                color: Theme.onSurfaceVariant
                elide: Text.ElideMiddle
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
                //: %1 is the combined size of the selected file and archive.
                text: tarDialog.adding ? qsTr(
                                             "The archive will be rewritten. Selected data: %1. Existing entries are kept.").arg(
                                             tarDialog.estimate) : tarDialog.encrypted ? qsTr(
                                                                                             "File contents are encrypted. File and folder names remain visible. Existing files are kept.") :
                                                                                         qsTr("Regular files and empty folders only. Existing files are kept.")
                wrapMode: Text.Wrap
                color: Theme.onSurfaceVariant
            }
            NameReview {
                id: zipReview
                Layout.fillWidth: true
                visible: tarDialog.checkZip
            }
            Label {
                objectName: "aesEstimate"
                Layout.fillWidth: true
                visible: tarDialog.encrypted
                wrapMode: Text.Wrap
                color: tarDialog.summary === "error" ? Theme.error : Theme.onSurfaceVariant
                text: !tarDialog.summary ? qsTr("Counting files and folders…") :
                      tarDialog.summary === "error" ? qsTr("Cannot prepare the tree. Include at least one file and check access.") :
                      //: %1 is the total entry count and %2 the input size.
                      qsTr("%1 entries · Before compression %2").arg(tarDialog.summary.split(":")[0]).arg(
                          Format.dataSizeText(tarDialog.summary.split(":")[1]))
            }
            RowLayout {
                Layout.fillWidth: true
                visible: tarDialog.encrypted
                ToolbarButton {
                    onClicked: --tarDialog.compression
                    objectName: "aesLower"
                    enabled: tarDialog.compression > 0
                    symbol: "remove"
                    compact: true
                    text: qsTr("Less compression")
                }
                Label {
                    objectName: "aesLevel"
                    Layout.fillWidth: true
                    color: Theme.onSurface
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.Wrap
                    text: !tarDialog.compression ? qsTr("Store without compression") :
                          //: %1 is a compression level from 1 to 9.
                          qsTr("Deflate · Level %1").arg(tarDialog.compression)
                }
                ToolbarButton {
                    onClicked: ++tarDialog.compression
                    objectName: "aesHigher"
                    enabled: tarDialog.compression < 9
                    symbol: "add"
                    compact: true
                    text: qsTr("More compression")
                }
            }
            ArchiveSecret {
                id: aesPassword
                objectName: "aesPassword"
                visible: tarDialog.encrypted
                onAccepted: aesConfirm.forceActiveFocus()
            }
            ArchiveSecret {
                id: aesConfirm
                objectName: "aesConfirmPassword"
                visible: tarDialog.encrypted
                placeholderText: qsTr("Repeat password")
                onAccepted: tarDialog.submit()
            }
            TextPasteStatus {
                busy: aesPassword.pasting || aesConfirm.pasting
                failed: aesPassword.pasteFailed || aesConfirm.pasteFailed
            }
            Label {
                Layout.fillWidth: true
                visible: tarDialog.encrypted && !!aesConfirm.length && aesConfirm.text
                         !== aesPassword.text
                text: qsTr("Passwords do not match.")
                color: Theme.error
                wrapMode: Text.Wrap
                Accessible.role: Accessible.AlertMessage
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                ToolbarButton {
                    id: tarCancel
                    onClicked: tarDialog.reject()
                    objectName: "tarCancel"
                    text: qsTr("Cancel")
                }
                ToolbarButton {
                    onClicked: tarDialog.submit()
                    enabled: tarDialog.validSecret && (!tarDialog.checkZip || zipReview.ready)
                    objectName: "tarConfirm"
                    text: tarDialog.adding ? qsTr("Add file") : qsTr("Create")
                    symbol: "check"
                }
            }
        }
        Connections {
            function onTarFinished(status, folder) {
                tarDialog.running = false;
                tarDialog.stopping = false;
                if (tarDialog.adding) {
                    if (status === 0)
                        tarDialog.notice = qsTr("File added to archive.");
                    else if (status === 3)
                        tarDialog.notice = qsTr("Adding the file was cancelled.");
                    else if (status === 4)
                        tarDialog.notice = qsTr(
                                    "A file with this name is already in the archive. Nothing was replaced.");
                    else
                        tarDialog.notice = qsTr(
                                    "Could not confirm the addition. Check the archive, file name and permissions.");
                } else
                    tarDialog.notice = status === 0 ? (tarDialog.encrypted ? qsTr(
                                                                                 "Encrypted ZIP created.") :
                                                                             qsTr("TAR archive created.")) :
                                                      status === 2 ? qsTr(
                                                                         "Archive or temporary file already exists.") :
                                                                     status === 3 ? qsTr(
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
            target: tarDialog.owner
        }
    }
    readonly property PermanentDeleteDialog permanentDelete: permanentDeleteLoader.item
    DialogHost {
        id: permanentDeleteLoader
        objectName: "permanentDeleteLoader"
        sourceComponent: PermanentDeleteDialog {
            property var ownerModel: null
            writeAllowed: !!ownerModel && !ownerModel.volumeReadOnly
            property bool treeSources: false
            onConfirmed: sources => {
                if (ownerModel && !ownerModel.volumeReadOnly) {
                    if (treeSources)
                        ownerModel.deleteTreeSourcesPermanently(sources);
                    else
                        ownerModel.deleteSourcesPermanently(sources);
                } else
                    trashErrorBanner.show(qsTr(
                                              "The selection could not be captured. Select the files again."));
            }
            returnFocusItem: window.activeFileView
        }
    }
    OperationCenter {
        id: operations
        onPublished: directory => window.refreshPublishedFolder(directory)
        primary: copyDialog
        motionStage: windowMotionStage
        pane: window.activeFileView
        peer: window.otherFileView ? window.otherFileView.activeLocation : ""
        locations: window.tabLocations
        places: placesModel.entries
    }
    Dialog {
        id: updateReport
        objectName: "folderUpdateReport"
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(Theme.scaled(740), (parent?.width || 0) - Theme.spaceL)
        height: Math.min(Theme.scaled(580), (parent?.height || 0) - Theme.spaceL)
        padding: Theme.spaceL
        modal: true
        focus: true
        onOpened: {
            groups.currentIndex = 0;
            groups.forceActiveFocus();
        }
        background: Rectangle {
            color: Theme.surfaceContainerHigh
            radius: Theme.radiusLarge
            border.width: 1
            border.color: Theme.outline
        }
        contentItem: ColumnLayout {
            Label {
                Layout.fillWidth: true
                color: Theme.onSurface
                text: copyDialog.updateSummaryText
                font.bold: true
                wrapMode: Text.Wrap
            }
            ListView {
                id: groups
                objectName: "folderUpdateGroups"
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                model: updateReport.visible ? copyDialog.updateHistory : null
                ScrollBar.vertical: ScrollBar {}
                delegate: ItemDelegate {
                    required property var modelData
                    required property int index
                    width: groups.width - Theme.spaceL
                    highlighted: groups.currentIndex === index
                    onClicked: groups.currentIndex = index
                    text: Format.displayPath(modelData.path) + "\n" + modelData.result
                    Accessible.name: text
                    background: Rectangle {
                        radius: Theme.radiusSmall
                        color: parent.highlighted ? Theme.primaryContainer : Theme.surfaceContainerHigh
                    }
                    contentItem: Label {
                        text: parent.text
                        color: parent.highlighted ? Theme.onPrimaryContainer : Theme.onSurface
                        textFormat: Text.PlainText
                        wrapMode: Text.WrapAnywhere
                    }
                }
            }
            Flow {
                Layout.fillWidth: true
                Layout.preferredHeight: implicitHeight
                ToolbarButton {
                    text: qsTr("Last group details")
                    visible: copyDialog.reportJob.hasReport
                    onClicked: {
                        updateReport.close();
                        window.pendingCopyReport = true;
                        copyDialog.close();
                    }
                }
                ToolbarButton {
                    text: qsTr("Close")
                    onClicked: updateReport.close()
                }
            }
        }
    }
    CopyDialog {
        id: copyDialog
        property var updateQueue: []
        property var updateHistory: []
        property int updateGroups: 0
        property int updateDone: 0
        property int updateCopied: 0
        property bool updateStopped: false
        property int updateEpoch: 0
        property bool updateReady: false
        updateSummaryText: {
            if (!updateGroups)
                return "";
            //: %1 completed groups, %2 planned groups, %3 copied objects.
            const counts = qsTr("Left to right · Groups %1/%2 · Copied %3").arg(updateDone)
                            .arg(updateGroups).arg(updateCopied);
            //: %1 summarizes the completed groups and copies.
            return updateStopped ? qsTr("Update stopped · %1").arg(counts) : counts;
        }
        function beginUpdate(requests) {
            if (!requests.length || visible || minimized || !window.transferJobsIdle)
                return;
            updateEpoch++;
            updateHistory = requests.map(part => ({path: part.target, result: qsTr("Not started")}));
            updateGroups = requests.length;
            updateDone = 0;
            updateCopied = 0;
            updateStopped = false;
            updateQueue = requests;
            nextUpdate();
        }
        function nextUpdate() {
            updateReady = false;
            const part = updateQueue[updateDone];
            if (!part || !window.transferJobsIdle || pasteJob.prepared || minimized ||
                    !startPaste(part.sources, part.target, part.frozen, false)) {
                updateStopped = true;
                updateQueue = [];
                return;
            }
            reportJob.updateGuard = part.guard;
        }
        function finishUpdateGroup() {
            if (!updateQueue.length || reportJob.busy || report.phase === 6)
                return;
            updateCopied += report.copied || 0;
            //: %1 operation status, %2 copies, %3 skips, %4 errors, %5 warnings.
            updateHistory[updateDone].result = qsTr("%1 · Copied %2 · Skipped %3 · Errors %4 · Warnings %5")
                .arg(phaseText).arg(report.copied || 0).arg(report.skipped || 0)
                .arg(report.errors ?? report.failed ?? 0).arg(report.warnings || 0);
            if (report.phase !== 3 || report.failed || report.skipped || report.warnings ||
                    report.processed !== report.total || report.unprocessed || cancelling) {
                updateStopped = true;
                updateQueue = [];
                return;
            }
            updateDone++;
            if (updateDone === updateGroups) {
                updateQueue = [];
                return;
            }
            // Let the engine publish the current entries before resetting its report.
            updateReady = true;
            const epoch = updateEpoch;
            Qt.callLater(() => {
                if (epoch === updateEpoch && visible && updateReady && updateQueue.length)
                    nextUpdate();
            });
        }
        Connections {
            target: copyDialog.reportJob
            function onBusyChanged() {
                if (!copyDialog.reportJob.busy)
                    copyDialog.finishUpdateGroup();
            }
        }
        onOpened: {
            if (updateReady && updateQueue.length && !reportJob.busy)
                nextUpdate();
        }
        onAboutToHide: {
            if (reportJob.busy)
                return;
            updateHistory = [];
            updateReady = false;
            updateEpoch++;
            updateQueue = [];
            updateGroups = 0;
            updateStopped = false;
        }
        onClosed: window.openPendingCopyReport()
        peerLocation: window.otherFileView ? window.otherFileView.activeLocation : ""
        openLocations: window.tabLocations
        placeEntries: placesModel.entries
        onRevealPublished: (directory, sources) => {
            const target = window.activeFileView;
            if (!target.navigateTo(directory))
                return;
            copyDialog.close();
            target.stagePublished(directory, sources);
        }
        onMoveDecision: proceed => pasteJob.resolveMove(proceed)
        onEntriesPublished: (directory, sources) => {
            const ticket = copyDialog.automaticPaste;
            window.activeFileView.stagePublishedWithCallback(directory, sources, () => {
                if (ticket && ticket.view === window.activeFileView)
                    copyDialog.finishPaste(ticket);
            });
            if (report.phase === 3 && !report.failed && !updateQueue.length && !updateStopped) {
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
            if (updateFinished) {
                updateReport.open();
                return;
            }
            window.pendingCopyReport = true;
            copyDialog.close();
        }
        returnFocusItem: window.activeFileView
    }
    // A link beside its original intentionally shares the parent. It is not
    // a drop onto the same folder and must not consume clipboard or drag state.
    PasteJob {
        id: linkHere
        property Item owner: null
        readonly property bool available: !owner && !!window.folder && window.pasteJobsIdle &&
                                          !window.pasteView && !pasteJob.prepared &&
                                          !window.dropQueue.length && !copyDialog.visible
                                          && copyDialog.choosingTarget
                                          && activeFileView.writableLocation
                                          && activeFileView.localTemplateTarget
                                          && activeFileView.selectionCount > 0 &&
                                          !activeFileView.switching &&
                                          !activeFileView.newFolderEditing &&
                                          !folder.creatingDirectory && !folder.trashing &&
                                          !folder.refreshing && !folder.busy
        function create() {
            if (!available || window.anyModalOpen)
                return;
            const uri = folder.canonicalLocation(activeFileView.activeLocation);
            const pinned = activeFileView.selectionSourcesJson();
            const items = JSON.parse(pinned || "[]");
            if (!uri || items.length !== activeFileView.selectionCount || !items.every(item
                                                                                       => item.identity
                                                                                          && item.uri)) {
                trashErrorBanner.show(qsTr(
                                          "The selection could not be captured. Select the files again."));
                return;
            }
            owner = activeFileView;
            inspectDrop(uri, items.map(item => item.uri).join("\r\n") + "\r\n", pinned);
        }
        onDropChecked: (uri, capture, readOnly, sources, same) => {
            const view = owner;
            owner = null;
            if (!view || view !== activeFileView || !available || window.anyModalOpen || readOnly ||
                    !capture || !sources || folder.canonicalLocation(view.activeLocation) !== uri) {
                trashErrorBanner.show(qsTr("The destination is unavailable."));
                return;
            }
            // The original already occupies its name. Reserve a free sibling
            // through the normal guarded link batch, including report and Undo.
            copyDialog.returnFocusItem = view;
            copyDialog.showFor(sources, uri, true);
            copyDialog.frozenTarget = capture;
            copyDialog.linkMode = true;
            copyDialog.reportJob.startFrozen(sources, uri, capture, "link", false, true);
        }
    }
    // A drag hover cancels the last pointer probe. Keep the keyboard probe independent
    // and reserve its FIFO slot before observing the destination asynchronously.
    PasteJob {
        id: panelDrop
        property int pending: 0
        readonly property bool copyOnly: folder.location.startsWith("search://") ||
                                         !activeFileView.writableLocation
        readonly property bool available: !pending && window.dropQueue.length < 8 && !!window.otherFileView
                                          && window.otherFileView.writableLocation
                                          && window.otherFileView.localTemplateTarget &&
                                          !window.otherFileView.newFolderEditing &&
                                          !window.otherFileView.activeDirectoryModel.busy &&
                                          !window.otherFileView.activeDirectoryModel.refreshing &&
                                          !window.otherFileView.activeDirectoryModel.trashing
                                          && activeFileView.selectionCount > 0 && !folder.busy &&
                                          !folder.refreshing && !activeFileView.switching &&
                                          !activeFileView.newFolderEditing
        function cancelQueue() {
            pending = 0;
            inspectDrop("", "", "");
            window.dropQueue = [];
            pasteJob.cancelDrops();
        }
        function enqueue(mode) {
            if (!available || window.anyModalOpen || !["copy", "move", "link"].includes(mode))
                return;
            const target = window.otherFileView;
            const model = target.activeDirectoryModel;
            const uri = model.canonicalLocation(target.activeLocation);
            // Search projections offer URIs only. Let inspectDrop observe them afresh,
            // without granting the transfer authority of the backing directory.
            const search = folder.location.startsWith("search://");
            const pinned = search ? "" : activeFileView.selectionSourcesJson();
            const items = JSON.parse((search ? folder.selectedUrisJson() : pinned) || "[]");
            const raw = (search ? items : items.map(item => item.uri)).join("\r\n") + "\r\n";
            const accepted = model.dropSources(raw, uri, "", "", false);
            if (!accepted || !items.length || items.length !== activeFileView.selectionCount || (
                        !search && !items.every(item => item.identity)) || (mode !== "copy"
                                                                            && copyOnly)) {
                trashErrorBanner.show(qsTr(
                                          "The selection could not be captured. Select the files again."));
                return;
            }
            pending = ++window.dropSerial;
            const origin = mode === "move" ? {
                                                 model: folder,
                                                 location: folder.location
                                             } : null;
            window.dropQueue = window.dropQueue.concat([
                                                           {
                                                               request: pending,
                                                               uri,
                                                               mode,
                                                               origin,
                                                               capture: "",
                                                               frozen: null,
                                                               target,
                                                               accepted
                                                           }
                                                       ]);
            inspectDrop(uri, raw, pinned);
        }
        onDropChecked: (uri, capture, readOnly, sources, same) => {
            const item = window.dropQueue.find(entry => entry.request === pending);
            pending = 0;
            if (!item)
                return;
            item.capture = capture;
            item.frozen = !readOnly && capture && uri === item.uri ? sources : "";
            Qt.callLater(window.drainDrops);
            const view = item.target;
            if (item.frozen && view && view.activeDirectoryModel.canonicalLocation(
                        view.activeLocation) === uri)
                view.directoryModel.probeDropMime(item.accepted);
            item.target = null;
            item.accepted = "";
        }
    }
    PasteJob {
        id: pasteJob
        onDropFrozen: (request, frozen) => {
            const item = window.dropQueue.find(entry => entry.request === request);
            if (item) {
                item.frozen = frozen;
                Qt.callLater(window.drainDrops);
            }
        }
        onDropChecked: (uri, capture, readOnly, sources, same, returning) => {
            if (window.dropReceiver)
                window.dropReceiver.checked(uri, capture, readOnly, sources, same, returning);
        }
        onPreparedForRead: {
            if (!window.pasteView?.writableLocation || window.pasteView.activeLocation
                    !== window.pasteLocation) {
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
        onCopyReady: (sources, target, targetSnapshot, count) => {
            if (!copyDialog.startPasteWithTicket(sources, target, targetSnapshot, window.pasteMode
                                                 === "link", count, window.clipboardDestination))
                trashErrorBanner.show(qsTr("Another copy operation is already running."));
        }
        onEntriesPublished: (directory, sources) => window.activeFileView.stagePublishedWithCallback(
                                                        directory, sources)
        onDirectoryChanged: directory => window.refreshPublishedFolder(directory)
        objectName: "pasteJob"
    }
    Connections {
        function onPortalReady(key) {
            if (!window.pasteView)
                return;
            if (!window.pasteView.writableLocation || window.pasteView.activeLocation
                    !== window.pasteLocation || window.pasteView !== window.activeFileView
                    || window.anyModalOpen) {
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
            if (!window.pasteView.writableLocation || window.pasteView.activeLocation
                    !== window.pasteLocation) {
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
        target: fileClipboardReader
    }
    Connections {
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
        target: window.pasteView
    }
    Connections {
        function onFrameSwapped() {
            if (window.initialFramePresented)
                return;
            window.initialFramePresented = true;
            // Defer observers and journal access until the swap signal has
            // finished dispatching, including on the single-threaded renderer.
            Qt.callLater(window.startObservers);
            window.startInitialViews();
        }
        target: window
        enabled: !window.initialFramePresented
    }
    Connections {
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
        target: primaryFolder
    }
    Connections {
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
        target: view.activeDirectoryModel !== primaryFolder ? view.activeDirectoryModel : null
    }
    Connections {
        property string cursorIdentity: ""
        function onSortAboutToApply() {
            cursorIdentity = target.rowIdentity(view.currentIndex);
        }
        function onSortApplied() {
            view.currentIndex = target.rowForIdentity(cursorIdentity);
        }
        target: view.activeDirectoryModel
    }
    Connections {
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
        target: window.activationView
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
                    window.activationDirectoryModel.openResolvedDirectory(uri, Math.floor(
                                                                              Format.dragClockMs()
                                                                              - window.activationStartedMs));
            }
        }
        objectName: "fileActivation"
    }
    Connections {
        function onNeedsChoiceChanged() {
            if (activation.needsChoice)
                riskDialog.open();
            else
                riskDialog.close();
        }
        target: activation
    }
    GitInspector {
        id: gitInspector
    }
    ShareDialog {
        id: shareDialog
        onPhone: source => window.ensureStorageDialog().showFor(source)
        onNotice: message => tabNotice.show(message)
        launcher: activation
    }
    ApplicationChooser {
        id: appChooser
        onOpened: window.announceOpened(title, false)
        launcher: activation
        returnFocusItem: window.activationView
    }
    RiskDialog {
        id: riskDialog
        onChoose: activation.confirmChoice()
        onDismiss: activation.cancel()
        onOpenDocument: activation.openDocument()
        execChoice: activation.execChoice
        launchOnly: activation.launchOnly
        fileName: activation.displayName
        foreignOwner: activation.foreignOwner
        ownerId: activation.ownerId
        returnFocusItem: window.activeFileView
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
        target: primaryFolder
    }
    Connections {
        function onLocationChanged() {
            target.refreshVolumeSpace();
        }
        function onBusyChanged() {
            if (!target.busy)
                target.refreshVolumeSpace();
        }
        target: window.selectionStatusModel
    }
    ActionBuilder {
        id: actionBuilderDialog
    }
    ContextEditor {
        id: contextEditor
        profileManager: windowProfiles
        store: primaryFolder
    }
    ToolbarEditor {
        id: toolbarEditor
        profileManager: windowProfiles
        store: primaryFolder
        registryModel: registry
        navigationStrip: navigationStripItem
        strip: actionStrip
    }
    PairedNavigation {
        id: pairedNavigation
        left: view
        right: window.splitOpen && secondaryLoader.item ? secondaryLoader.item.fileView : null
        tab: window.activeTab
    }
    FolderModel {
        id: primaryFolder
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
        onTabRedirectRequested: target => {
            const key = window.trail(window.activeTab).key;
            Qt.callLater(() => {
                if (window.jumpLists[window.activeTab]?.key === key)
                    window.openNewTab(target);
            });
        }
        onThumbnailsBatchChanged: window.thumbnailBatchRevision += 1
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
        objectName: "folderModel"
    }
    component ApplicationCommand: HicsMenuItem {
        commands: window.contextCommands
        text: command ? command.title : ""
        symbol: command ? command.symbol : ""
        enabled: !!command && !command.reason
        onTriggered: {
            // Complete the menu focus handoff before another popup grabs focus.
            const applicationMenu = applicationMenuLoader.item;
            if (applicationMenu?.visible) {
                applicationMenu.pendingCommand = actionId;
                applicationMenu.dismiss();
            } else {
                registry.dispatch(actionId);
            }
        }
    }
    component EncodingItem: HicsMenuItem {
        required property int code
        onTriggered: {
            window.selectionStatusModel.chooseArchiveEncoding(code);
            checked = Qt.binding(() => window.selectionStatusModel?.archiveEncoding === code);
        }
        choice: true
        checkable: true
        checked: window.selectionStatusModel?.archiveEncoding === code
    }
    component UnitChoice: HicsMenuItem {
        required property string unitName
        onTriggered: {
            if (Format.sizeUnitName() !== unitName)
                hicsPreferences.requestSizeUnits(unitName);
            checked = Qt.binding(() => Format.sizeUnitName() === unitName);
        }
        objectName: "sizeUnit-" + unitName
        choice: true
        enabled: hicsPreferences.ready && !hicsPreferences.busy
        checkable: true
        checked: Format.sizeUnitName() === unitName
    }
    component GroupMenu: HicsMenu {
        id: choices
        title: qsTr("Group by")
        property bool keyboardMenu: false
        GroupChoice {
            keyboardChoice: choices.keyboardMenu
            criterion: 0
        }
        GroupChoice {
            keyboardChoice: choices.keyboardMenu
            criterion: 1
        }
        GroupChoice {
            keyboardChoice: choices.keyboardMenu
            criterion: 8
        }
        GroupChoice {
            keyboardChoice: choices.keyboardMenu
            criterion: 9
        }
        GroupChoice {
            keyboardChoice: choices.keyboardMenu
            criterion: 2
        }
        GroupChoice {
            keyboardChoice: choices.keyboardMenu
            criterion: 3
        }
        GroupChoice {
            keyboardChoice: choices.keyboardMenu
            criterion: 4
        }
        GroupChoice {
            keyboardChoice: choices.keyboardMenu
            criterion: 5
        }
        GroupChoice {
            keyboardChoice: choices.keyboardMenu
            criterion: 6
        }
        GroupChoice {
            keyboardChoice: choices.keyboardMenu
            criterion: 7
        }
        HicsMenuItem {
            onTriggered: folder.foldGroup(-2)
            objectName: choices.keyboardMenu ? "keyboardExpandGroups" : "expandAllGroups"
            text: qsTr("Expand all groups")
            enabled: folder.collapsedCount > 0 && !folder.busy && !folder.refreshing &&
                     !folder.sorting && !folder.filterError.length
        }
    }
    GroupMenu {
        id: keyboardGroups
        keyboardMenu: true
        objectName: "keyboardGroupMenu"
        parent: window.activeFileView
        exitFocusTarget: window.activeFileView
        function showChoices() {
            popup(Math.max(0, (parent.width - width) / 2), 0);
            currentIndex = 0;
            itemAt(0).forceActiveFocus(Qt.ShortcutFocusReason);
        }
    }
    component GroupChoice: HicsMenuItem {
        required property int criterion
        onTriggered: {
            registry.dispatch("groupBy-" + criterion);
            checked = Qt.binding(() => folder.groupField === criterion);
        }
        text: registry.groupTitles[criterion]
        property bool keyboardChoice: false
        objectName: (keyboardChoice ? "keyboardGroup-" : "groupBy-") + criterion
        choice: true
        checkable: true
        checked: folder.groupField === criterion
        enabled: !folder.busy && !folder.sorting && !folder.refreshing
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
                function reveal(item) {
                    const top = item.mapToItem(contentItem.contentItem, 0, 0).y;
                    const bottom = top + item.height;
                    if (item.height > availableHeight || top < contentItem.contentY)
                        contentItem.contentY = top;
                    else if (bottom > contentItem.contentY + availableHeight)
                        contentItem.contentY = Math.max(0, bottom - availableHeight);
                }
                objectName: "viewStateNoticeScroll"
                anchors.fill: parent
                anchors.margins: Theme.spaceL
                clip: true
                contentWidth: availableWidth
                contentHeight: viewStateNoticeContents.implicitHeight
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
                            onClicked: {
                                const target = window.activeFileView;
                                if (target.navigateTo(hicsPreferences.viewStateFolderUri)) {
                                    viewStateNoticeDetails.checked = false;
                                    target.focusContent();
                                }
                            }
                            objectName: "viewStateNoticeOpenFolder"
                            text: qsTr("Open settings folder")
                            symbol: "folder_open"
                            enabled: hicsPreferences.viewStateFolderUri.length > 0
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
                        onActiveFocusChanged: if (activeFocus)
                                                  viewStateNoticeScroll.reveal(this)
                        objectName: "viewStateNoticeDetailsPanel"
                        Layout.fillWidth: true
                        Layout.minimumHeight: Theme.touchTargetSize
                        visible: viewStateNoticeDetails.checked
                        text: hicsPreferences.viewStateError
                        id: noticeText
                        persistentSelection: true
                        ContextMenu.menu: ReadOnlyTextMenu { editor: noticeText }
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
            spacing: Theme.spaceS
            BusyIndicator {
                objectName: "tarActivity"
                Layout.preferredWidth: Theme.iconStandard
                Layout.preferredHeight: Theme.iconStandard
                visible: tarDialog.running && !Motion.reduced
                running: visible
                Accessible.ignored: true
            }
            Label {
                objectName: "tarNotice"
                Layout.fillWidth: true
                text: tarDialog.stopping ? qsTranslate("CopyDialog", "Cancelling…") :
                                           tarDialog.notice
                color: Theme.onSurfaceVariant
                wrapMode: Text.Wrap
                Accessible.role: Accessible.AlertMessage
            }
            ToolbarButton {
                onClicked: {
                    if (!tarDialog.running) {
                        tarDialog.dismissNotice();
                    } else if (tarDialog.owner && !tarDialog.stopping) {
                        // Only tarFinished can confirm cancellation or a racing publication.
                        tarDialog.stopping = true;
                        tarDialog.owner.stopArchive();
                    }
                }
                objectName: "tarNoticeClose"
                enabled: !tarDialog.stopping
                text: tarDialog.running ? qsTr("Cancel") : qsTr("Close")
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
                  window.zipEditorAvailable && window.selectionStatusModel === window.activeFolder ?
                  qsTr("To change a supported ZIP entry, use File → Edit ZIP member…") :
                                                                  window.selectionStatusModel
                                                                  ?.location.startsWith(
                                                                      "archive://") ? qsTr(
                                                                                          "Read-only archive. Extract files to edit them.") :
                                                                                      window.readOnlyReason(
                                                                                          window.selectionStatusModel)
            color: Theme.onSurfaceVariant
            wrapMode: Text.Wrap
            Accessible.name: text
        }
        ToolbarButton {
            onClicked: window.activeFolder.goHome()
            objectName: "removedVolumeHome"
            Layout.fillWidth: true
            visible: placesModel.containsLocation(placesModel.missingVolume, widePlaces.currentUri)
            enabled: !window.activeFolder.busy
            text: qsTr("Volume disconnected. Open Home")
            symbol: "home"
            wrapText: true
        }
        Label {
            readonly property bool explained: !folder.count && ["missing", "denied", "timeout", "stale",
                "disconnected", "archiveLimit", "cancelled"].includes(folder.listingFailure)
            Layout.fillWidth: true
            objectName: "folderErrorBanner"
            visible: text.length > 0
            text: (!explained && folder.error) || folder.clipboardError ||
                  (explained && folder.listingFailure === "missing" ? "" : folder.watchError)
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
            readonly property FolderModel secondary: window.splitOpen && secondaryLoader.item
                                                     ? secondaryLoader.item.fileView.directoryModel :
                                                       null
            readonly property string first: !primaryFolder.busy && !primaryFolder.error.length
                                            ? primaryFolder.restoredFrom : ""
            readonly property string second: secondary && !secondary.busy && !secondary.error.length
                                             ? secondary.restoredFrom : ""
            objectName: "restoredFolderNotice"
            Layout.fillWidth: true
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
        RowLayout {
            objectName: "telemetryInvitation"
            Layout.fillWidth: true
            Layout.leftMargin: Theme.spaceS
            Layout.rightMargin: Theme.spaceS
            visible: telemetryDialog.invited
            spacing: Theme.spaceS
            Label {
                Layout.fillWidth: true
                color: Theme.mOnSurfaceVariant
                text: qsTr("Telemetry is off")
                wrapMode: Text.Wrap
                maximumLineCount: 2
                elide: Text.ElideRight
            }
            ToolbarButton {
                onClicked: telemetryDialog.open()
                objectName: "reviewTelemetry"
                text: qsTr("Review")
                symbol: "info"
                compact: window.width < Theme.scaled(620)
            }
            ToolbarButton {
                onClicked: {
                    telemetryDialog.dismissed = true;
                    window.activeFileView.forceActiveFocus();
                }
                objectName: "dismissTelemetry"
                compact: true
                symbol: "close"
                text: qsTr("Dismiss for this window")
            }
        }
        FilterBar {
            id: filterBar
            searchHint: [qsTr("Find in subfolders"), ...window.keysFor("search", ["Ctrl+Shift+F"])].join("  ")
            onSearchRequested: registry.dispatch("search")
            Layout.fillWidth: true
            directoryModel: window.activeFolder
            returnFocusItem: window.activeFileView
        }
        Label {
            id: tabNotice
            function show(message) {
                text = message || qsTr(
                            "Drop the tab onto another Files window to open its folder.");
                window.announce(text, false);
                visible = true;
                hideTabNotice.restart();
            }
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
            Timer {
                id: hideTabNotice
                onTriggered: tabNotice.visible = false
                interval: 4500
            }
        }
        Label {
            objectName: "locationTabBlockReason"
            Layout.fillWidth: true
            visible: window.tabLocations.length > 1 && !window.tabsReady
            text: window.tabBlockReason
            color: Theme.mOnSurface
            wrapMode: Text.Wrap
            Accessible.role: Accessible.StaticText
        }
        RowLayout {
            visible: window.tabLocations.length > 1 || !!window.jumpLists[0]?.policy || reopenGroup.offered
            Layout.fillWidth: true
            spacing: Theme.spaceXS
            ToolbarButton {
                id: reopenGroup
                readonly property int entries: window.closedTabGroups[window.closedTabGroups.length - 1]?.entries.length ?? 0
                readonly property bool offered: entries > 1 && window.canReceiveTab
                onClicked: window.restoreTab()
                objectName: "reopenTabGroup"
                visible: offered
                symbol: "undo"
                //: %1 is the number of tabs restored together.
                text: qsTr("Reopen group (%1)").arg(entries)
            }
            TabBar {
                id: tabBar
                implicitWidth: 0
                enabled: window.tabsReady
                readonly property var labels: window.describeTabs(window.tabLocations)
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
                // The strip survives Repeater resets and nested native drag loops.
                // Keep geometry local to this window, never retain a foreign item.
                property int dropIndex: -1
                readonly property int markerIndex: dropIndex < 0 ? window.activeTab : dropIndex
                readonly property HM.MotionValue markerPosition: HM.MotionValue {
                    profile: HM.MotionProfile.Compact
                    readonly property real center: Math.max(0, Math.min(1, (tabBar.markerIndex + 0.5)
                                                                         / Math.max(1, tabBar.count)))
                    target: tabBar.mirrored ? 1 - center : center
                }
                readonly property HM.MotionValue markerWidth: HM.MotionValue {
                    profile: HM.MotionProfile.Compact
                    target: tabBar.visible && tabBar.count > 1 ? 1 / tabBar.count : 0
                }
                Component.onCompleted: {
                    windowMotionStage.track(markerPosition);
                    windowMotionStage.track(markerWidth);
                }
                background: Rectangle {
                    radius: Theme.radiusMedium
                    color: Theme.surfaceContainerLow
                    Item {
                        parent: tabBar
                        anchors.fill: parent
                        enabled: false
                        clip: true
                        z: 2
                        Rectangle {
                            objectName: "tabMotionMarker"
                            readonly property real pitch: Math.max(tabBar.height * 2 + tabBar.spacing,
                                (tabBar.availableWidth + tabBar.spacing) / Math.max(1, tabBar.count))
                            width: Math.max(0, pitch * tabBar.count * tabBar.markerWidth.value
                                            - tabBar.spacing - 2 * Theme.spaceM)
                            height: Theme.focusStrokeWidth
                            radius: height / 2
                            color: Theme.primary
                            x: tabBar.leftPadding + tabBar.markerPosition.value * tabBar.count * pitch
                               - (tabBar.spacing + width) / 2 - (tabBar.contentItem.contentX ?? 0)
                               + (tabBar.contentItem.originX ?? 0)
                            anchors.bottom: parent.bottom
                        }
                    }
                }
                spacing: Theme.spaceXS
                objectName: "locationTabBar"
                Layout.fillWidth: true
                currentIndex: window.activeTab
                Repeater {
                    model: window.tabLocations
                    delegate: TabButton {
                        id: locationTab
                        width: Math.max(implicitHeight * 2, (tabBar.availableWidth
                                        - (tabBar.count - 1) * tabBar.spacing) / Math.max(1, tabBar.count))
                        leftPadding: window.mirrored ? closeLocation.width : Theme.spaceXS
                        rightPadding: window.mirrored ? Theme.spaceXS : closeLocation.width
                        ToolbarButton {
                            id: closeLocation
                            objectName: "closeLocationTab" + locationTab.index
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            width: locationTab.implicitHeight
                            height: locationTab.height
                            compact: true
                            symbol: "close"
                            text: Format.pair(qsTr("%1: %2"), qsTr("Close"), locationTab.text)
                            enabled: tabMenu.closable(locationTab.index)
                            onClicked: window.arrangeTabs("close", locationTab.index)
                        }
                        required property var modelData
                        required property int index
                        function showMenu() {
                            tabMenu.exitFocusTarget = locationTab;
                            tabMenu.row = index;
                            tabMenu.popup(locationTab, 0, height);
                        }
                        onClicked: window.switchTab(index)
                        Keys.onPressed: event => {
                            if (event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && event.modifiers
                                                              === Qt.ShiftModifier)) {
                                showMenu();
                                event.accepted = true;
                            }
                        }
                        background: Rectangle {
                            radius: locationTab.down ? Theme.radiusSmall : Theme.radiusMedium
                            color: locationTab.checked ? Theme.primaryContainer :
                                                         locationTab.hovered
                                                         ? Theme.surfaceContainerHigh :
                                                           "transparent"
                            border.width: locationTab.activeFocus ? Theme.focusStrokeWidth : 0
                            border.color: Theme.focusRingColor
                        }
                        contentItem: Text {
                            text: locationTab.text
                            textFormat: Text.PlainText
                            font.family: Theme.fontFamily
                            font.pixelSize: Theme.fontNormal
                            color: locationTab.checked ? Theme.mOnPrimaryContainer :
                                                         Theme.mOnSurface
                            verticalAlignment: Text.AlignVCenter
                            horizontalAlignment: Text.AlignHCenter
                            elide: Text.ElideMiddle
                        }
                        implicitHeight: Math.max(Theme.tabHeight, implicitContentHeight + Theme.spaceXS)
                        text: {
                            const policy = window.jumpLists[index]?.policy ?? 0;
                            const title = tabBar.labels[index]?.title ?? "";
                            const state = policy === 3 ? qsTr("Pinned and locked")
                                                      : policy === 2 ? qsTr("Locked") : qsTr("Pinned");
                            return policy ? Format.pair(qsTr("%1: %2"), state, title) : title;
                        }
                        hoverEnabled: true
                        Accessible.name: text
                        Accessible.description: tabBar.labels[index]?.detail ?? ""
                        MetadataTip {
                            objectName: "locationTabTip" + locationTab.index
                            text: locationTab.Accessible.description
                            limitLines: false
                            visible: locationTab.hovered || locationTab.activeFocus
                        }
                        objectName: "locationTab" + index
                        TapHandler {
                            onTapped: locationTab.showMenu()
                            acceptedButtons: Qt.RightButton
                        }
                        TapHandler {
                            onTapped: window.arrangeTabs("close", locationTab.index)
                            acceptedButtons: Qt.MiddleButton
                        }
                        Shortcut {
                            sequence: "Escape"
                            enabled: tabDrag.active && !tabDrag.exported && !tabDrag.cancelled
                            onActivated: {
                                tabDrag.cancelled = true;
                                tabBar.dropIndex = -1;
                            }
                        }
                        DragHandler {
                            id: tabDrag
                            parent: locationTab.contentItem
                            property bool cancelled: false
                            property bool exported: false
                            property string pressedUri: ""
                            property int pressedIndex: -1
                            function startTransfer() {
                                if (!active || cancelled || exported || !pressedUri.length)
                                    return;
                                const pt = tabBar.mapFromItem(null, centroid.scenePosition);
                                tabBar.dropIndex = destination(pt);
                                // Allow vertical overshoot while reordering nearby tabs.
                                if (pt.x >= 0 && pt.x <= tabBar.width && pt.y >= -tabBar.height
                                        * 1.5 && pt.y <= tabBar.height * 2.5)
                                    return;
                                tabBar.dropIndex = -1;
                                exported = true;
                                // A native drag dispatches a nested event loop. Never
                                // reorder on release or reference the delegate afterwards.
                                const uri = primaryFolder.localDestination(pressedUri);
                                if (!window.canReceiveTab || !uri.length || !uri.startsWith(
                                            primaryFolder.rootLocation())
                                        || window.tabLocations[pressedIndex] !== pressedUri ||
                                        !Format.dragTab(window, uri, Theme.primaryContainer,
                                                        Theme.onPrimaryContainer))
                                    tabNotice.show();
                            }
                            onCentroidChanged: if (centroid.pressedButtons & Qt.LeftButton)
                                                   startTransfer()
                            function destination(point) {
                                const last = window.tabLocations.length - 1;
                                const over = Math.max(0, Math.min(last, Math.floor(point.x
                                             * (last + 1) / Math.max(1, tabBar.width))));
                                return tabBar.mirrored ? last - over : over;
                            }
                            onCanceled: {
                                cancelled = true;
                                tabBar.dropIndex = -1;
                            }
                            onActiveChanged: {
                                tabBar.dropIndex = -1;
                                if (active) {
                                    cancelled = false;
                                    exported = false;
                                    pressedIndex = locationTab.index;
                                    pressedUri = locationTab.modelData;
                                    startTransfer();
                                    return;
                                }
                                if (cancelled || exported)
                                    return;
                                const point = tabBar.mapFromItem(null, centroid.scenePosition);
                                const dest = destination(point);
                                // A short overshoot still reorders locally. Explain how to export.
                                if (point.y < 0 || point.y > tabBar.height || point.x < 0
                                        || point.x > tabBar.width)
                                    tabNotice.show();
                                const from = pressedIndex;
                                const uri = pressedUri;
                                Qt.callLater(() => {
                                    if (!tabDrag.cancelled && !tabDrag.exported
                                            && window.tabLocations[from] === uri)
                                        window.arrangeTabs("move", from, dest);
                                });
                            }
                            target: null
                            acceptedButtons: Qt.LeftButton
                        }
                    }
                }
            }
            NewHereButton {
                objectName: "addLocationTab"
                implicitHeight: Theme.tabHeight
            }
        }
        RowLayout {
            id: panelRow
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 0
            PlacesSidebar {
                id: widePlaces
                presentation: windowProfiles.layout?.places ?? -1
                onRevealRequested: window.placesVisible = true
                onTagHit: hit => {
                    if (hit.parentUri !== currentUri)
                        return;
                    searchDialog.reveal(window.activeFileView, hit);
                }
                onStorageRequested: window.ensureStorageDialog().showFor(window.activeFileView)
                onTrashRequested: trashPanel.open()
                onRecentRequested: searchDialog.showRecent(window.activeFileView)
                onNavigateRequested: uri => window.navigatePlace(uri)
                onNewTabRequested: uri => window.openPlaceInNewTab(uri)
                // Search and bookmark reordering consume Escape first. Only the
                // persistent sidebar returns focus here; the drawer owns dismissal.
                Keys.onEscapePressed: event => {
                    event.accepted = !event.modifiers && !widePlaces.searchComposing &&
                            !window.anyModalOpen && !widePlaces.menuOpen &&
                            !widePlaces.reorderActive;
                    if (event.accepted && !event.isAutoRepeat)
                        window.activeFileView.focusContent();
                }
                serverPoint: window.storageDialogRef?.serverPoint ?? Qt.point(-1, -1)
                serverOffer: window.storageDialogRef?.serverPinOffer ?? ""
                objectName: "widePlacesSidebar"
                visible: !window.narrowPlaces && window.placesVisible
                enabled: visible && !window.activeFileView.newFolderEditing
                Layout.preferredWidth: placesDivider.effectiveWidth
                Layout.minimumWidth: placesDivider.minimumWidth
                Layout.maximumWidth: placesDivider.maximumWidth
                Layout.fillHeight: true
                places: placesModel
                currentUri: window.activeFolder.canonicalLocation(
                                window.activeFileView.activeLocation)
                currentLocation: window.activeFileView.activeLocation
                returnFocusItem: window.activeFileView
            }
            MouseArea {
                id: placesDivider
                readonly property int minimumBase: 160
                readonly property int maximumBase: 480
                readonly property int defaultBase: 224
                // Logical pixels: preferredBase is stored by the session and scaled here.
                property int preferredBase: defaultBase
                property int initialBase: preferredBase
                property real initialX: 0
                readonly property int direction: window.mirrored ? -1 : 1
                readonly property real minimumWidth: Theme.scaled(minimumBase)
                readonly property real viewMinimumWidth: Theme.spaceL * 20
                readonly property real maximumWidth: Math.max(minimumWidth,
                    panelRow.width - viewMinimumWidth - Theme.touchTargetSize)
                readonly property real effectiveWidth: Math.max(minimumWidth,
                    Math.min(Theme.scaled(preferredBase), maximumWidth))
                function currentLimit(): int {
                    return Math.max(minimumBase, Math.min(maximumBase,
                        Math.floor(maximumWidth / Theme.uiScale)));
                }
                function commit(value: int): void {
                    preferredBase = Math.max(minimumBase, Math.min(currentLimit(), value));
                    primaryFolder.rememberPlacesWidth(preferredBase);
                }
                onPressed: mouse => {
                    initialBase = preferredBase;
                    initialX = mapToItem(panelRow, mouse.x, mouse.y).x;
                }
                onPositionChanged: mouse => {
                    if (pressed) {
                        const dx = mapToItem(panelRow, mouse.x, mouse.y).x - initialX;
                        const actual = Theme.scaled(initialBase) + direction * dx;
                        preferredBase = Math.max(minimumBase, Math.min(currentLimit(),
                            Math.round(actual / Theme.uiScale)));
                    }
                }
                onReleased: commit(preferredBase)
                onCanceled: preferredBase = initialBase
                onDoubleClicked: commit(defaultBase)
                Keys.onLeftPressed: commit(preferredBase - direction * 16)
                Keys.onRightPressed: commit(preferredBase + direction * 16)
                Keys.onSpacePressed: commit(defaultBase)
                Keys.onReturnPressed: commit(defaultBase)
                Keys.onEscapePressed: window.activeFileView.focusContent()
                Accessible.role: Accessible.Button
                Accessible.name: qsTr("Resize sidebar")
                Accessible.description: qsTr(
                    "Drag or use the arrow keys to change the width. Double-click to reset.")
                Accessible.onPressAction: commit(defaultBase)
                objectName: "placesDivider"
                visible: widePlaces.visible
                enabled: visible && !window.anyModalOpen
                activeFocusOnTab: true
                hoverEnabled: true
                preventStealing: true
                cursorShape: Qt.SplitHCursor
                Layout.preferredWidth: Theme.touchTargetSize
                Layout.fillHeight: true
                Rectangle {
                    objectName: "placesDividerHandle"
                    anchors.centerIn: parent
                    width: placesDivider.pressed ? Theme.spaceS : Theme.spaceXS
                    height: parent.height
                    radius: width / 2
                    color: placesDivider.activeFocus ? Theme.focusRingColor :
                           placesDivider.containsMouse || placesDivider.pressed ? Theme.primary
                                                                                   : Theme.outlineVariant
                }
            }
            FileView {
                id: view
                onShareRequested: row => shareDialog.showFor(view, row)
                motionStage: windowMotionStage
                onActivated: window.secondaryActive = false
                onTreeActivationRequested: (uri, name) => window.activateUriWithGesture(
                                                              view.activeDirectoryModel, uri, name,
                                                              false)
                onTreeQuickViewRequested: (uri, name, directory) => quickView.showFromView(view, name, uri,
                                                                                      directory)
                onTreeOpenWithRequested: (uri, name) => window.activateUriWithGesture(
                                                            view.activeDirectoryModel, uri, name,
                                                            true)
                onTreePropertiesRequested: (uri, name) => {
                    properties.returnFocusItem = view;
                    properties.showFor(uri, name);
                }
                onCancelPasteRequested: window.cancelPasteRead()
                onPasteRequested: window.pasteFiles(view)
                onPasteAsRequested: mode => window.pasteFiles(view, mode)
                onPasteIntoRequested: (destination, row, identity) => window.beginTransfer(view, "",
                                                                                           destination,
                                                                                           row, identity)
                onTransferProblem: text => trashErrorBanner.show(text)
                onCopyToRequested: window.showCopyDialogFor(view)
                onMoveToRequested: window.showMoveDialogFor(view)
                onPatternRequested: patternDialog.begin()
                onQuickViewRequested: row => {
                    const uri = view.activeDirectoryModel.rowUri(row);
                    if (uri.length && !view.activeDirectoryModel.busy)
                        quickView.showFromView(view, view.activeDirectoryModel.rowName(row), uri,
                                          view.activeDirectoryModel.isDirectoryRow(row), row);
                }
                onPermanentDeleteRequested: window.showPermanentDeleteFor(view)
                onActivationRequested: row => window.activateRowWithGesture(row, false, view, true)
                onContextOpenRequested: (row, ask) => window.activateRowWithGesture(row, ask, view)
                onPropertiesRequested: row => {
                    const uri = view.activeDirectoryModel.rowUri(row);
                    if (uri.length && !view.activeDirectoryModel.busy) {
                        properties.returnFocusItem = view;
                        if (view.selectionCount > 1 && view.activeDirectoryModel.isRowSelected(row))
                            properties.showSelection(view);
                        else
                            properties.showFor(uri, view.activeDirectoryModel.rowName(row));
                    }
                }
                paneActive: !window.secondaryActive
                externalInputRevision: window.inputIntentRevision
                splitPane: window.splitOpen
                paneFrameRadius: window.splitOpen ? Theme.radiusMedium : 0
                objectName: "folderView"
                visible: window.splitOpen || !window.secondaryActive
                enabled: visible
                Accessible.ignored: !visible
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.preferredWidth: window.splitOpen ? panelDivider.percent : -1
                directoryModel: primaryFolder
                externalModalOpen: window.anyModalOpen
                contextCommands: window.contextCommands
                menuProfile: contextEditor.profile
                pasteEnabled: writableLocation && window.canPasteFiles &&
                              !activeDirectoryModel.busy && !activeDirectoryModel.trashing
                pasteReadPending: window.pasteView === view
                focus: true
            }
            MouseArea {
                id: panelDivider
                property int percent: 50
                property int initialPercent: 50
                property real initialX: 0
                readonly property int direction: window.mirrored ? -1 : 1
                function commit(value: int): void {
                    percent = Math.max(20, Math.min(80, value));
                    primaryFolder.rememberPrimaryPercent(percent);
                }
                onPressed: mouse => {
                    initialX = mapToItem(panelRow, mouse.x, mouse.y).x;
                    initialPercent = percent;
                }
                onPositionChanged: mouse => {
                    if (pressed) {
                        const dx = mapToItem(panelRow, mouse.x, mouse.y).x - initialX;
                        const delta = Math.round(direction * dx * 100 / Math.max(1, view.width
                                                                                 + secondaryLoader.width));
                        percent = Math.max(20, Math.min(80, initialPercent + delta));
                    }
                }
                onReleased: commit(percent)
                onCanceled: percent = initialPercent
                onDoubleClicked: commit(50)
                Keys.onLeftPressed: commit(percent - direction * 5)
                Keys.onRightPressed: commit(percent + direction * 5)
                Keys.onSpacePressed: commit(50)
                Keys.onReturnPressed: commit(50)
                Keys.onEscapePressed: window.activeFileView.focusContent()
                Accessible.role: Accessible.Button
                Accessible.name: qsTr("Balance panels")
                Accessible.description: qsTr(
                                            "Drag or use arrow keys to resize. Double-click to reset.")
                Accessible.onPressAction: commit(50)
                objectName: "panelDivider"
                visible: window.splitOpen
                enabled: visible && !window.anyModalOpen
                activeFocusOnTab: true
                hoverEnabled: true
                preventStealing: true
                cursorShape: Qt.SplitHCursor
                Layout.preferredWidth: Theme.touchTargetSize
                Layout.fillHeight: true
                Rectangle {
                    anchors.centerIn: parent
                    width: panelDivider.pressed ? Theme.spaceS : Theme.spaceXS
                    height: Math.min(parent.height, Theme.touchTargetSize)
                    radius: Theme.radiusFull
                    color: panelDivider.activeFocus ? Theme.focusRingColor :
                                                      panelDivider.containsMouse
                                                      || panelDivider.pressed ? Theme.primary :
                                                                                Theme.mOutline
                }
            }
            // Two stable pane identities: split changes layout, never pane lifetime.
            Loader {
                id: secondaryLoader
                onLoaded: window.syncWatchActivity()
                objectName: "secondaryPanelLoader"
                Layout.preferredWidth: window.splitOpen ? 100 - panelDivider.percent : -1
                Layout.fillWidth: true
                Layout.fillHeight: true
                active: window.secondaryCreated
                visible: window.splitOpen || window.secondaryActive
                enabled: visible
                Accessible.ignored: !visible
                sourceComponent: Item {
                    readonly property FileView fileView: secondaryView
                    FileView {
                        id: secondaryView
                        onShareRequested: row => shareDialog.showFor(secondaryView, row)
                        motionStage: windowMotionStage
                        onActiveLocationChanged: if (window.splitOpen && !window.restoringSplit)
                                                     Qt.callLater(window.saveSplit)
                        onActiveDirectoryModelChanged: if (window.splitOpen &&
                                                               !window.restoringSplit)
                                                           Qt.callLater(window.saveSplit)
                        onActivated: window.secondaryActive = true
                        onTreeActivationRequested: (uri, name) => window.activateUriWithGesture(
                                                                      secondaryView.activeDirectoryModel,
                                                                      uri, name, false)
                        onTreeQuickViewRequested: (uri, name, directory) => quickView.showFromView(secondaryView, name,
                                                                                              uri, directory)
                        onTreeOpenWithRequested: (uri, name) => window.activateUriWithGesture(
                                                                    secondaryView.activeDirectoryModel,
                                                                    uri, name, true)
                        onTreePropertiesRequested: (uri, name) => {
                            properties.returnFocusItem = secondaryView;
                            properties.showFor(uri, name);
                        }
                        onActivationRequested: row => window.activateRowWithGesture(row, false,
                                                                                    secondaryView,
                                                                                    true)
                        onContextOpenRequested: (row, ask) => window.activateRowWithGesture(row, ask,
                                                                                            secondaryView)
                        onCancelPasteRequested: window.cancelPasteRead()
                        onPasteRequested: window.pasteFiles(secondaryView)
                        onPasteAsRequested: mode => window.pasteFiles(secondaryView, mode)
                        onPasteIntoRequested: (destination, row, identity) => window.beginTransfer(
                                                                                  secondaryView, "",
                                                                                  destination, row,
                                                                                  identity)
                        onTransferProblem: text => trashErrorBanner.show(text)
                        onCopyToRequested: window.showCopyDialogFor(secondaryView)
                        onMoveToRequested: window.showMoveDialogFor(secondaryView)
                        onPatternRequested: patternDialog.begin()
                        onPermanentDeleteRequested: window.showPermanentDeleteFor(secondaryView)
                        onPropertiesRequested: row => {
                            const model = secondaryView.activeDirectoryModel;
                            if (!model.busy && model.rowUri(row).length) {
                                properties.returnFocusItem = secondaryView;
                                if (secondaryView.selectionCount > 1 && model.isRowSelected(row))
                                    properties.showSelection(secondaryView);
                                else
                                    properties.showFor(model.rowUri(row), model.rowName(row));
                            }
                        }
                        onQuickViewRequested: row => {
                            const uri = secondaryView.activeDirectoryModel.rowUri(row);
                            if (uri.length && !secondaryView.activeDirectoryModel.busy)
                                quickView.showFromView(secondaryView, secondaryView.activeDirectoryModel.rowName(row),
                                                  uri, secondaryView.activeDirectoryModel.isDirectoryRow(row), row);
                        }
                        // The software renderer can leave a restored second texture black even at 1x.
                        softwareDirectRendering: true
                        paneActive: window.secondaryActive
                        externalInputRevision: window.inputIntentRevision
                        splitPane: window.splitOpen
                        paneFrameRadius: window.splitOpen ? Theme.radiusMedium : 0
                        visible: secondaryLoader.visible
                        enabled: visible
                        Accessible.ignored: !visible
                        objectName: "folderViewSecondary"
                        anchors.fill: parent
                        directoryModel: secondaryFolder
                        externalModalOpen: window.anyModalOpen
                        contextCommands: window.contextCommands
                        menuProfile: contextEditor.profile
                        pasteEnabled: writableLocation && window.canPasteFiles &&
                                      !activeDirectoryModel.busy && !activeDirectoryModel.trashing
                        pasteReadPending: window.pasteView === secondaryView
                    }
                    Connections {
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
                        target: secondaryFolder
                    }
                    Connections {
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
                        target: secondaryView.activeDirectoryModel !== secondaryFolder
                                ? secondaryView.activeDirectoryModel : null
                    }
                    Connections {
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
                        target: secondaryView.activeDirectoryModel
                    }
                    Connections {
                        function onResumed() {
                            secondaryFolder.refresh();
                            secondaryFolder.refreshVolumeSpace();
                        }
                        target: sleepMonitor
                    }
                    FolderModel {
                        id: secondaryFolder
                        onBusyChanged: {
                            if (!busy)
                                refreshVolumeSpace();
                            if (!busy && window.restoringSplit) {
                                window.restoringSplit = false;
                                if (workspacePicker.pending)
                                    Qt.callLater(workspacePicker.applyRight);
                                if (!error.length && window.splitOpen)
                                    window.saveSplit();
                            }
                        }
                        Component.onCompleted: {
                            if (window.restoringSplit && workspacePicker.pending)
                                openDirectory(window.secondaryLocation);
                            else if (window.restoringSplit)
                                restoreDirectory(window.secondaryLocation);
                            else if (window.secondaryLocation.length)
                                openDirectory(canonicalLocation(window.secondaryLocation));
                        }
                        objectName: "folderModelSecondary"
                    }
                }
            }
            Loader {
                id: previewRight
                active: sidePreview.shown && !sidePreview.below
                visible: active
                Layout.preferredWidth: Math.min(Theme.scaled(340), panelRow.width / 4)
                Layout.fillHeight: true
                sourceComponent: sidePreviewComponent
            }
        }
        Loader {
            id: terminalHost
            property Component plugin: null
            property string directory: ""
            readonly property var toggleKeys: window.keysFor("terminalPanel", ["Ctrl+Alt+T"])
            readonly property string currentPath: {
                if (!item || !visible || !window.activeFolder || window.activeFolder.busy ||
                        window.activeFolder.error.length)
                    return "";
                const model = window.activeFolder;
                const root = model.rootLocation();
                const uri = model.localDestination(window.activeFileView.activeLocation);
                if (!root.endsWith("/") || !uri.startsWith(root))
                    return "";
                try {
                    return decodeURIComponent(uri.slice(root.length - 1));
                } catch (error) {
                    return "";
                }
            }
            function hidePanel() {
                const restore = activeFocus;
                visible = false;
                if (restore && !window.anyModalOpen)
                    window.activeFileView.focusContent();
            }
            function releaseSession() {
                hidePanel();
                sourceComponent = null;
            }
            function toggle() {
                if (visible) {
                    hidePanel();
                    return;
                }
                if (item) {
                    visible = true;
                    item.resume();
                    return;
                }
                const model = window.activeFolder;
                const uri = model.localDestination(window.activeFileView.activeLocation);
                const localRoot = model.rootLocation();
                let path = "";
                if (!model.busy && !model.error.length && localRoot.endsWith("/") && uri.startsWith(
                            localRoot)) {
                    try {
                        path = decodeURIComponent(uri.slice(localRoot.length - 1));
                    } catch (error) {
                        path = "";
                    }
                }
                // QMLTermWidget 2.0 expands environment variables in its initial directory.
                if (!path.startsWith("/") || path.includes("$") || path.includes(String.fromCharCode(
                                                                                     0))) {
                    trashErrorBanner.show(qsTr(
                                              "Choose a local folder with a readable path without a dollar sign."));
                    return;
                }
                if (!plugin)
                    plugin = shellBridge.terminalPanel();
                if (!plugin || plugin.status !== Component.Ready) {
                    trashErrorBanner.show(qsTr(
                                              "The terminal panel requires QMLTermWidget 2.0 for Qt 6."));
                    return;
                }
                directory = path;
                sourceComponent = plugin;
            }
            onLoaded: {
                item.bridge = shellBridge;
                item.folderPath = Qt.binding(() => terminalHost.currentPath);
                item.toggleKeys = Qt.binding(() => terminalHost.toggleKeys);
                visible = true;
                if (!item.start(directory)) {
                    trashErrorBanner.show(qsTr("Could not start the terminal shell."));
                    Qt.callLater(terminalHost.releaseSession);
                }
            }
            visible: false
            Layout.fillWidth: true
            Layout.preferredHeight: Math.min(Theme.scaled(320), window.height / 3)
            Connections {
                function onNavigate(uri) {
                    if (terminalHost.currentPath.length && !window.anyModalOpen &&
                            window.activeFolder.localDestination(window.activeFileView.activeLocation) !== uri)
                        window.activeFileView.navigateTo(uri);
                }
                function onHideRequested() {
                    terminalHost.hidePanel();
                }
                function onSessionEnded() {
                    Qt.callLater(terminalHost.releaseSession);
                }
                target: terminalHost.item
            }
        }
        Loader {
            id: previewBelow
            active: sidePreview.shown && sidePreview.below
            visible: active
            Layout.fillWidth: true
            Layout.preferredHeight: Math.min(Theme.scaled(220), window.height / 3)
            sourceComponent: sidePreviewComponent
        }
        Shortcut {
            onActivated: placesModel.cancelBookmarkEdit()
            sequence: "Escape"
            autoRepeat: false
            enabled: !window.anyModalOpen && placesModel.editingBookmarks && !widePlaces.menuOpen
                     && !widePlaces.searchComposing
        }
        RowLayout {
            Layout.fillWidth: true
            visible: placesModel.editingBookmarks && !widePlaces.visible && !placesDrawer.visible
                     && !widePlaces.editorOpen && !narrowPlacesSidebar?.editorOpen
            spacing: Theme.spaceS
            Label {
                objectName: "hiddenPlacesWriteStatus"
                Layout.fillWidth: true
                text: placesModel.editStopping ? qsTranslate("CopyDialog", "Cancelling…") :
                                                 qsTranslate("PlacesSidebar", "Updating places…")
                color: Theme.mOnSurfaceVariant
                wrapMode: Text.Wrap
                Accessible.role: Accessible.AlertMessage
            }
            ToolbarButton {
                onClicked: placesModel.cancelBookmarkEdit()
                objectName: "cancelHiddenPlacesWrite"
                enabled: !placesModel.editStopping
                text: qsTranslate("PropertiesDialog", "Cancel")
                symbol: "close"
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
            ToolbarButton {
                objectName: "cancelPreferenceSave"
                visible: hicsPreferences.canCancelSave
                text: qsTranslate("PropertiesDialog", "Cancel")
                symbol: "close"
                onClicked: hicsPreferences.cancelPreferenceSave()
            }
            RowLayout {
                Layout.fillWidth: true
                visible: hicsPreferences.error.length > 0
                Label {
                    id: preferencesDiagnostic
                    padding: Theme.spaceXS
                    property bool hovered: preferencesErrorHover.hovered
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
                    activeFocusOnTab: hicsPreferences.details.length > 0
                    Accessible.description: hicsPreferences.details
                    background: Rectangle {
                        color: "transparent"
                        radius: Theme.radiusSmall
                        border.width: parent.activeFocus ? Theme.focusStrokeWidth : 0
                        border.color: Theme.focusRingColor
                    }
                    MetadataTip {
                        limitLines: false
                        visible: preferencesDiagnostic.visible && (preferencesDiagnostic.hovered
                                                                   || preferencesDiagnostic.activeFocus)
                        text: hicsPreferences.details
                    }
                    HoverHandler {
                        id: preferencesErrorHover
                    }
                }
                ToolbarButton {
                    onClicked: hicsPreferences.initialize()
                    objectName: "preferencesRetryButton"
                    text: qsTr("Retry")
                    symbol: "refresh"
                    enabled: !hicsPreferences.busy
                }
            }
        }
        Rectangle {
            id: downloadOffer
            function dismiss() {
                webUrl = "";
                window.activeFileView.forceActiveFocus(Qt.ShortcutFocusReason);
            }
            Keys.onEscapePressed: event => {
                event.accepted = true;
                dismiss();
            }
            property string webUrl: ""
            objectName: "webDownloadOffer"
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
                    objectName: "webDownloadHost"
                    text: Format.webHost(downloadOffer.webUrl)
                }
                ToolbarButton {
                    id: webDownloadConfirm
                    Accessible.description: Format.webHost(downloadOffer.webUrl)
                    KeyNavigation.tab: webDownloadClose
                    onClicked: {
                        const url = downloadOffer.webUrl;
                        downloadOffer.dismiss();
                        if (!Format.openWebDrop(url))
                            trashErrorBanner.show(qsTr("Could not open the browser."));
                    }
                    objectName: "openWebDownload"
                    text: qsTr("Download in browser")
                    symbol: "download"
                    contentColor: Theme.onPrimaryContainer
                }
                ToolbarButton {
                    id: webDownloadClose
                    objectName: "webDownloadClose"
                    onClicked: downloadOffer.dismiss()
                    text: qsTr("Close")
                    symbol: "close"
                    compact: true
                    contentColor: Theme.onPrimaryContainer
                }
            }
        }
        Rectangle {
            id: trashErrorBanner
            property string reviewOp: ""
            function retireReviewNotice() {
                if (window.completionTarget?.review) {
                    window.completionTarget = null;
                    desktopProgress.invalidateCompletion();
                }
            }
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
            onVisibleChanged: if (!visible)
                                  retireReviewNotice()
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
                        onClicked: recoveryDialog.openReview(trashErrorBanner.reviewOp)
                        visible: trashErrorBanner.reviewOp !== "desktop"
                        objectName: "errorOperationJournal"
                        contentColor: Theme.mOnErrorContainer
                        text: qsTr("Operation journal")
                        symbol: "history"
                    }
                    Item {
                        Layout.fillWidth: true
                    }
                    ToolbarButton {
                        onClicked: trashErrorBanner.visible = false
                        objectName: "closeOperationError"
                        contentColor: Theme.mOnErrorContainer
                        text: qsTr("Close")
                        symbol: "close"
                        compact: true
                    }
                }
            }
        }
        ExtractionPanel {
            id: extraction
            returnFocusItem: window.activeFileView
            selectionMenuVisible: selectionMenu.visible
            onRetireNotice: {
                if (window.completionTarget?.archive) {
                    window.completionTarget = null;
                    desktopProgress.invalidateCompletion();
                }
            }
            onFinished: (folder, operation, description) => {
                if (extraction.report.publishedOp)
                    batchRenameModel.restoreUndo();
                window.completionTarget = {
                    archive: true,
                    folder: folder,
                    extractionOp: operation
                };
                desktopProgress.complete(window.title, description, folder ? qsTr("Open folder") :
                                                                             "", qsTranslate(
                                             "ExtractionPanel", "Undo"), !!operation);
            }
            onNavigate: uri => {
                window.activeFileView.navigateTo(uri);
                window.activeFileView.forceActiveFocus(Qt.ShortcutFocusReason);
            }
            owner: primaryFolder
        }
        ToolbarButton {
            onClicked: {
                copyDialog.returnFocusItem = window.activeFileView;
                copyDialog.open();
            }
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
        }
        ToolbarButton {
            onClicked: panelDrop.cancelQueue()
            objectName: "cancelQueuedDrops"
            visible: window.dropQueue.length > 0
            text: qsTr("Cancel queued drops")
            symbol: "cancel"
        }
        ColumnLayout {
            Layout.fillWidth: true
            visible: fileClipboardReader.busy || pasteJob.busy || window.pasteReport.total > 0 || (
                         window.pasteReport.error || "").length > 0
            Label {
                id: pasteStatusLabel
                objectName: "pasteStatusLabel"
                Layout.fillWidth: true
                text: window.pasteView ? qsTr("Reading clipboard…") : (pasteJob.busy
                                                                       || window.pasteReport.phase
                                                                       === 2) ?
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
                id: pasteDiagnostic
                padding: Theme.spaceXS
                objectName: "pasteErrorLabel"
                Layout.fillWidth: true
                visible: text.length > 0
                text: window.pasteReport.error || ""
                maximumLineCount: 3
                elide: Text.ElideRight
                activeFocusOnTab: truncated
                background: Rectangle {
                    color: "transparent"
                    radius: Theme.radiusSmall
                    border.width: parent.activeFocus ? Theme.focusStrokeWidth : 0
                    border.color: Theme.focusRingColor
                }
                MetadataTip {
                    limitLines: false
                    visible: pasteDiagnostic.visible && (pasteErrorHover.hovered
                                                         || pasteDiagnostic.activeFocus)
                    text: pasteDiagnostic.text
                }
                color: Theme.error
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
                HoverHandler {
                    id: pasteErrorHover
                }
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
                onClicked: {
                    if (window.pasteView)
                        window.cancelPasteRead();
                    else
                        pasteJob.cancel();
                }
                objectName: "cancelPasteButton"
                visible: pasteJob.busy || fileClipboardReader.busy
                text: qsTr("Cancel")
                compact: true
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
                                                 || qsTr("The system could not open the file. Check the default application and access permissions.")
            textFormat: Text.PlainText
            wrapMode: Text.Wrap
            color: Theme.error
            Accessible.role: Accessible.AlertMessage
        }
        ToolbarButton {
            id: portalDetails
            visible: activation.portalError.length > 0
            text: qsTranslate("CopyReportDialog", "Details")
            checkable: true
            compact: true
        }
        CopyableMessage {
            FullTextHint {}
            Layout.fillWidth: true
            visible: portalDetails.visible && portalDetails.checked
            text: activation.portalError
            textFormat: Text.PlainText
            wrapMode: Text.WrapAnywhere
            maximumLineCount: 4
            elide: Text.ElideRight
            color: Theme.onSurface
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
                onClicked: {
                    activation.cancel();
                    activeFileView.forceActiveFocus();
                }
                text: qsTr("Cancel")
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
                onClicked: window.selectionStatusModel.cancelTrash()
                objectName: "cancelMutation"
                text: qsTr("Cancel")
                symbol: "close"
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
            spacing: Theme.itemGap
            ToolbarButton {
                onClicked: operations.present()
                implicitHeight: Theme.statusHeight
                objectName: "operationIndicator"
                visible: operations.records.length > 0
                enabled: !window.anyModalOpen
                compact: true
                symbol: "content_copy"
                text: Format.pair(qsTr("%1: %2"), qsTr("File operations"), Format.number(operations.records.length))
            }
            Label {
                id: footerCount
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
                readonly property string selectionText: window.selectionStatusModel.showHidden
                    || !window.selectionStatusModel.hiddenCount ? selectionBase
                    : Format.pair(qsTr("%1: %2"), selectionBase,
                                  //: %1 is the number of hidden entries in this folder.
                                  qsTr("Hidden: %1").arg(Format.number(window.selectionStatusModel.hiddenCount)))
                readonly property string selectionBase: window.selectionStatusView.selectionCount > 0
                                                        ? selectedText : objectText
                readonly property string objectText: {
                    const total = Format.number(window.selectionStatusView.statusTotal);
                    if (footerToggle.checked && window.selectionStatusModel.watchMechanism === "polling") {
                        //: %1 is the visible entry count, without a selection.
                        return qsTr("Items: %1 · auto-refresh by polling").arg(total);
                    }
                    //: %1 is the visible entry count, without a selection.
                    return qsTr("Items: %1").arg(total);
                }
                readonly property string selectedText: footerToggle.checked && window.selectionStatusModel.watchMechanism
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
                objectName: "statusLabel"
                Layout.minimumWidth: 0
                textFormat: Text.PlainText
                elide: Text.ElideRight
                // REQ-VIEW-114: the selected count stays visible next to transient messages.
                //: %1 is the leading label or value, %2 its accompanying detail. Localize the separator.
                text: transientText.length ? Format.pair(qsTr("%1: %2"), transientText,
                                                         selectionText) : selectionText
                color: Theme.mOnSurfaceVariant
            }
            ToolbarButton {
                onClicked: window.selectionStatusView.clearVisibleSelection()
                implicitHeight: Theme.statusHeight
                objectName: "clearAllSelectionButton"
                visible: window.selectionStatusView.retainedSelectionCount > 0
                text: qsTr("Clear all selection")
                symbol: "deselect"
                compact: true
            }
            Item {
                Layout.fillWidth: true
            }
            ToolbarButton {
                onClicked: registry.dispatch("zoomOut")
                objectName: "statusZoomOut"
                visible: window.activeFileView.icons && !window.activeFileView.compactGrid
                enabled: window.activeFileView.zoomLevel > 0
                implicitHeight: Theme.statusHeight
                text: qsTr("Decrease icon size")
                symbol: "zoom_out"
                compact: true
            }
            ToolbarButton {
                onClicked: registry.dispatch("zoomIn")
                objectName: "statusZoomIn"
                visible: window.activeFileView.icons && !window.activeFileView.compactGrid
                enabled: window.activeFileView.zoomLevel < Theme.iconSizes.length - 1
                implicitHeight: Theme.statusHeight
                text: qsTr("Increase icon size")
                symbol: "zoom_in"
                compact: true
            }
            ToolbarButton {
                onClicked: window.selectionStatusView.searchPrefix(false, true, true)
                implicitHeight: Theme.statusHeight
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
            }
            ToolbarButton {
                onClicked: window.selectionStatusView.searchPrefix(false, true, false)
                implicitHeight: Theme.statusHeight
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
            }
            Label {
                id: footerSelectionSize
                readonly property int known: window.selectionStatusView.treeActive
                                             ? window.selectionStatusModel.treeSizedSelectionCount
                                             : window.selectionStatusModel.sizedSelectionCount
                objectName: "statusSelectionSize"
                visible: text.length > 0
                textFormat: Text.PlainText
                elide: Text.ElideRight
                Layout.maximumWidth: Math.max(Theme.scaled(80), window.width * 0.28)
                text: {
                    const count = window.selectionStatusView.selectionCount;
                    if (!count)
                        return "";
                    if (!known)
                        return qsTr("Size unknown");
                    const amount = Format.dataSizeText(window.selectionStatusView.selectionSizeBytes);
                    if (known < count) {
                        //: %1 sums only the selected items with a known size.
                        return qsTr("Partial: %1").arg(amount);
                    }
                    //: %1 is the full logical size of the current selection.
                    return qsTr("Selection size: %1").arg(amount);
                }
                color: Theme.mOnSurfaceVariant
            }
            Label {
                id: footerFreeSpace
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
            ToolbarButton {
                id: footerToggle
                implicitHeight: Theme.statusHeight
                objectName: "statusDetailsToggle"
                checkable: true
                compact: true
                text: checked ? qsTranslate("CopyReportDialog", "Hide details")
                              : qsTranslate("CopyReportDialog", "Details")
                symbol: checked ? "expand_less" : "expand_more"
            }
        }
        Label {
            objectName: "statusDetails"
            visible: footerToggle.checked
            Layout.fillWidth: true
            textFormat: Text.PlainText
            wrapMode: Text.Wrap
            text: [footerCount.text, footerSelectionSize.text,
                   footerFreeSpace.visible ? footerFreeSpace.text : ""].filter(t => t.length).join(" · ")
            color: Theme.mOnSurfaceVariant
        }
    }
    // Preserve the shared button's focus/hover/pressed and reduced-motion
    // behavior; its foreground follows this error surface's semantic role.
    component NoticeButton: ToolbarButton {
        id: noticeButton
        onActiveFocusChanged: if (activeFocus)
                                  viewStateNoticeScroll.reveal(this)
        width: Math.min(implicitWidth, parent.width)
        wrapText: true
        contentColor: checked ? Theme.mOnPrimaryContainer : Theme.mOnErrorContainer
        font.pointSize: Theme.bodySmallPointSize
        font.variableAxes: ({
                                "opsz": Theme.bodySmallPointSize
                            })
    }
    TapHandler {
        onTapped: activeFileView.navigateBack()
        enabled: !window.anyModalOpen
        acceptedButtons: Qt.BackButton
    }
    TapHandler {
        onTapped: activeFileView.navigateForward()
        enabled: !window.anyModalOpen
        acceptedButtons: Qt.ForwardButton
    }
    Shortcut {
        onActivated: registry.dispatch("zoomIn")
        sequences: window.keysFor("zoomIn", ["Ctrl+=", "Ctrl++"])
        enabled: !activeFileView.newFolderEditing && (!activeFileView.activeFocus
                                                      || window.configuredKeys.zoomIn
                                                      !== undefined) && !window.anyModalOpen
    }
    Shortcut {
        onActivated: registry.dispatch("zoomOut")
        sequences: window.keysFor("zoomOut", ["Ctrl+-"])
        enabled: !activeFileView.newFolderEditing && (!activeFileView.activeFocus
                                                      || window.configuredKeys.zoomOut
                                                      !== undefined) && !window.anyModalOpen
    }
    Shortcut {
        onActivated: registry.dispatch("zoomReset")
        sequences: window.keysFor("zoomReset", ["Ctrl+0"])
        enabled: !activeFileView.newFolderEditing && (!activeFileView.activeFocus
                                                      || window.configuredKeys.zoomReset
                                                      !== undefined) && !window.anyModalOpen
    }
    Shortcut {
        onActivated: registry.dispatch("extractHere")
        sequences: window.keysFor("extractHere", ["Ctrl+Shift+E"])
        autoRepeat: false
        enabled: window.focusNavigationAllowed && !activeFileView.renamingEntry &&
                 !activeFileView.typeAheadText.length && activeFileView.activeFocus
    }
    // REQ-KBD-046: Ctrl+Shift+E is reserved for archive extraction; split uses Ctrl+Alt+E.
    Shortcut {
        onActivated: registry.dispatch("split")
        sequences: window.keysFor("split", ["Ctrl+Alt+E"])
        enabled: !activeFileView.newFolderEditing && !window.anyModalOpen
    }
    Shortcut {
        onActivated: registry.dispatch("hidden")
        sequences: window.keysFor("hidden", ["Ctrl+H", "Ctrl+Shift+H"])
        enabled: !activeFileView.newFolderEditing && (!activeFileView.activeFocus
                                                      || window.configuredKeys.hidden
                                                      !== undefined) && !window.anyModalOpen &&
                 !folder.sorting && !folder.refreshing
    }
    Shortcut {
        onActivated: registry.dispatch("sort")
        sequences: window.keysFor("sort", ["Ctrl+Shift+L"])
        enabled: !activeFileView.newFolderEditing && activeFileView.activeFocus &&
                 !window.anyModalOpen && !folder.busy && !folder.sorting && !folder.refreshing
    }
    Shortcut {
        onActivated: activeFileView.activeFocus ? registry.dispatch("icons") : window.focusPrimary()
        sequences: window.keysFor("icons", ["Ctrl+1"])
        enabled: window.viewModeKeysEnabled || window.regionKeysEnabled
    }
    Shortcut {
        onActivated: activeFileView.activeFocus ? registry.dispatch("columns") : window.focusPlaces(
                                                      )
        sequences: window.keysFor("columns", ["Ctrl+3"])
        enabled: window.viewModeKeysEnabled || window.regionKeysEnabled
    }
    Shortcut {
        onActivated: registry.dispatch("gallery")
        sequences: window.keysFor("gallery", ["Ctrl+5"])
        enabled: !activeFileView.newFolderEditing && activeFileView.activeFocus &&
                 !window.anyModalOpen
    }
    Shortcut {
        onActivated: activeFileView.activeFocus ? registry.dispatch("tree") : sidePreview.focusPanel(
                                                      )
        sequences: window.keysFor("tree", ["Ctrl+4"])
        enabled: window.viewModeKeysEnabled || (window.regionKeysEnabled && sidePreview.shown)
    }
    Shortcut {
        onActivated: activeFileView.activeFocus ? registry.dispatch("list") : window.focusSecondary(
                                                      )
        sequences: window.keysFor("list", ["Ctrl+2"])
        enabled: window.viewModeKeysEnabled || (window.regionKeysEnabled && window.splitOpen)
    }
    Shortcut {
        onActivated: registry.dispatch("properties")
        sequences: window.keysFor("properties", ["Alt+Return", "Alt+Enter", "Ctrl+I"])
        autoRepeat: false
        enabled: window.fileShortcutScope
    }
    Shortcut {
        onActivated: activeFileView.navigateBack()
        sequences: window.keysFor("back", ["Alt+Left"])
        enabled: !activeFileView.newFolderEditing && !window.anyModalOpen
    }
    Shortcut {
        onActivated: activeFileView.navigateForward()
        sequences: window.keysFor("forward", ["Alt+Right"])
        enabled: !activeFileView.newFolderEditing && !window.anyModalOpen
    }
    readonly property bool navigationKeysEnabled: window.focusNavigationAllowed &&
                                                  !activeFileView.renamingEntry &&
                                                  !widePlaces.menuOpen && !widePlaces.reorderActive
                                                  && (activeFileView.activeFocus || (
                                                          window.activeFocusItem
                                                          && typeof window.activeFocusItem.inputMethodComposing
                                                          === "undefined"))
    readonly property bool viewModeKeysEnabled: activeFileView.activeFocus &&
                                                !activeFileView.newFolderEditing &&
                                                !window.anyModalOpen
    readonly property bool regionKeysEnabled: navigationKeysEnabled && !activeFileView.activeFocus
    function focusPrimary() {
        const first = splitOpen ? view : activeFileView;
        first.forceActiveFocus(Qt.ShortcutFocusReason);
    }
    function focusSecondary() {
        if (splitOpen && secondaryLoader.item)
            secondaryLoader.item.fileView.forceActiveFocus(Qt.ShortcutFocusReason);
    }
    function focusPlaces() {
        if (narrowPlaces)
            placesDrawer.open();
        else {
            placesVisible = true;
            widePlaces.focusSidebar();
        }
    }
    Shortcut {
        onActivated: registry.dispatch("home")
        sequences: window.keysFor("home", ["Ctrl+Alt+H"])
        autoRepeat: false
        enabled: window.navigationKeysEnabled
    }
    Shortcut {
        onActivated: registry.dispatch("restoreTab")
        sequences: window.keysFor("restoreTab", ["Ctrl+Shift+T"])
        autoRepeat: false
        enabled: window.navigationKeysEnabled && window.canReceiveTab && window.closedTabGroups.length > 0
    }
    Shortcut {
        onActivated: registry.dispatch("duplicateTab")
        sequences: window.keysFor("duplicateTab", ["Ctrl+Shift+D"])
        autoRepeat: false
        enabled: window.navigationKeysEnabled && window.canReceiveTab
    }
    Shortcut {
        onActivated: registry.dispatch("closeSplit")
        sequences: window.keysFor("closeSplit", ["Ctrl+Shift+W"])
        autoRepeat: false
        enabled: window.navigationKeysEnabled && window.splitOpen
    }
    Shortcut {
        onActivated: registry.dispatch("parentTab")
        sequences: window.keysFor("parentTab", ["Ctrl+Alt+Up"])
        autoRepeat: false
        enabled: window.navigationKeysEnabled && window.fileShortcutScope
    }
    Shortcut {
        onActivated: registry.dispatch("openTrash")
        sequences: window.keysFor("openTrash", ["Ctrl+Alt+Delete"])
        autoRepeat: false
        enabled: window.navigationKeysEnabled
    }
    Instantiator {
        model: 9
        delegate: Shortcut {
            required property int index
            sequences: window.keysFor("numberedTab" + (index + 1), ["Alt+" + (index + 1)])
            autoRepeat: false
            enabled: window.navigationKeysEnabled && window.canReceiveTab && (index === 8 || index
                                                                              < window.tabLocations.length)
            onActivated: registry.dispatch("numberedTab" + (index + 1))
        }
    }
    Shortcut {
        onActivated: activeFileView.navigateUp()
        sequences: window.keysFor("up", ["Alt+Up"])
        enabled: activeFileView.canNavigateUp && !activeFileView.newFolderEditing && !window.anyModalOpen &&
                 !widePlaces.navigationItem.activeFocus && !narrowPlacesSidebar
                 ?.navigationItem.activeFocus
    }
    Shortcut {
        onActivated: registry.dispatch("address")
        sequences: window.keysFor("address", ["Ctrl+L"])
        enabled: !activeFileView.newFolderEditing && !window.anyModalOpen
    }
    Shortcut {
        onActivated: registry.dispatch("focusNext")
        sequences: window.keysFor("focusNext", ["F6", "Ctrl+Alt+PgDown"])
        enabled: !activeFileView.newFolderEditing && window.focusNavigationAllowed
    }
    Shortcut {
        onActivated: registry.dispatch("focusPrevious")
        sequences: window.keysFor("focusPrevious", ["Shift+F6", "Ctrl+Alt+PgUp"])
        enabled: !activeFileView.newFolderEditing && window.focusNavigationAllowed
    }
    Shortcut {
        onActivated: registry.dispatch("filter")
        sequences: window.keysFor("filter", ["Ctrl+F"])
        enabled: !window.anyModalOpen && !activeFileView.newFolderEditing
    }
    Shortcut {
        onActivated: registry.dispatch("search")
        sequences: window.keysFor("search", ["Ctrl+Shift+F"])
        enabled: !window.anyModalOpen && !activeFileView.newFolderEditing
    }
    Loader {
        id: storageLoader
        active: false
        sourceComponent: StorageDialog {
            onReleasePreviews: {
                sidePreview.shown = false;
                if (quickView.visible)
                    quickView.close();
                for (const pane of [window.activeFileView, window.otherFileView]) {
                    if (pane?.readyColumnsItem)
                        pane.readyColumnsItem.previewEnabled = false;
                    if (pane?.galleryActive)
                        pane.setMode("list");
                }
            }
            hasGallery: !!window.activeFileView.galleryActive || !!window.otherFileView?.galleryActive
            hasPreviews: sidePreview.shown || quickView.visible
                         || [window.activeFileView, window.otherFileView].some(
                             pane => pane?.galleryActive || pane?.readyColumnsItem?.previewEnabled)
            localWork: {
                const jobs = [];
                for (const row of operations.records) {
                    if (row.dialog?.reportJob.busy)
                        jobs.push(row.dialog.report.current || qsTr("File transfer"));
                }
                if (pasteJob.busy)
                    jobs.push(qsTr("Paste"));
                if (trashModel.busy)
                    jobs.push(qsTr("Trash"));
                if (batchRenameModel.busy)
                    jobs.push(qsTr("Batch rename"));
                if (extraction.running)
                    jobs.push(qsTr("Extract archive"));
                return jobs;
            }
            pinSidebar: widePlaces.visible ? widePlaces : null
            favorites: placesModel
            pinnedUris: placesModel.pinnedUris
            onNavigate: uri => {
                if (owner && owner.visible)
                    owner.navigateTo(uri);
            }
        }
    }
    SearchDialog {
        id: searchDialog
        motionStage: windowMotionStage
        onPlacesChanged: placesModel.refresh()
        onPreviewResult: hit => quickView.showFor(hit.name, hit.uri, !!hit.directory)
        onOpenResult: (source, hit) => {
            if (!source || source !== window.activeFileView || window.preparingMember)
                return;
            if (hit.directory)
                source.navigateTo(hit.uri);
            else
                window.activateEntry(source, hit.uri, hit.name, false, false, false, -1);
        }
        onReveal: (view, hit, receipt) => window.revealResult(view, hit, receipt, false)
    }
    // Follow the editor owner even when focus moves to the other pane.
    // An ordinary rename may also invalidate the previous journal offer.
    component EditJournalObserver: Connections {
        function onCreatingDirectoryChanged() {
            if (target && !target.creatingDirectory && !target.creationError.length)
                batchRenameModel.restoreUndo();
        }
    }
    EditJournalObserver {
        target: view.entryEditOwner
    }
    EditJournalObserver {
        target: secondaryLoader.item ? secondaryLoader.item.fileView.entryEditOwner : null
    }
    BatchRenameModel {
        id: batchRenameModel
        // Undo for moves and trash also runs before the first batch rename.
        readonly property var operationReport: previewJson.length ? JSON.parse(previewJson) : ({})
        onCanUndoChanged: if (!busy)
                              window.publishMoveNotice()
        onMoveConflict: path => {
            undoConflict.path = path;
            undoConflict.open();
        }
        onDirectoryChanged: directory => window.refreshPublishedFolder(directory)
        objectName: "batchRenameModel"
    }
    Shortcut {
        onActivated: registry.dispatch("pattern")
        sequences: window.keysFor("pattern", ["Ctrl+Shift+S"])
        autoRepeat: false
        enabled: !window.anyModalOpen && window.activeFileView.activeFocus &&
                 !window.activeFileView.newFolderEditing &&
                 !window.activeFileView.typeAheadComposing && !address.inputMethodComposing
    }
    Dialog {
        id: visitFinder
        property var source: null
        property var pane: null
        property int tab: -1
        property bool columns: false
        property var visits: ({items: [], at: -1})
        readonly property var matches: {
            const query = visitQuery.text.trim().toLocaleLowerCase();
            return addresses.filter(row => row.index !== visits.at && row.key.includes(query)).reverse();
        }
        readonly property var addresses: visits.items.map((uri, index) => {
            const address = window.describeTab(uri).address;
            let path = address;
            try {
                path = decodeURI(address).replace(/[\x00-\x1f\x7f]/g, "�");
            } catch (error) {
                // Invalid UTF-8 remains searchable in the original escaped form.
            }
            return {index, path: Format.displayPath(path), key: path.toLocaleLowerCase()};
        })
        function capture() {
            pane = window.activeFileView;
            source = window.activeFolder;
            tab = window.activeTab;
            columns = pane.columnsActive;
            if (columns)
                pane.recordColumnsLocation();
            visits = historyMenu.snapshot(pane);
        }
        function show() {
            capture();
            visitQuery.clear();
            open();
        }
        function run(index, remove) {
            if (!pane || !source || pane !== window.activeFileView || source !== window.activeFolder ||
                    tab !== window.activeTab || columns !== pane.columnsActive || source.busy ||
                    source.refreshing || JSON.stringify(visits) !== JSON.stringify(historyMenu.snapshot(pane))) {
                close();
                return;
            }
            if (index >= visits.items.length || index === visits.at)
                return;
            if (!remove) {
                if (index < 0)
                    return;
                const delta = index - visits.at;
                close();
                if (columns)
                    pane.navigateHistory(delta);
                else
                    source.goHistory(index);
                return;
            }
            if (columns) {
                const remaining = visits.items.slice();
                if (index < 0) {
                    pane.columnsHistory = [remaining[visits.at]];
                    pane.columnsHistoryIndex = 0;
                } else {
                    remaining.splice(index, 1);
                    pane.columnsHistory = remaining;
                    pane.columnsHistoryIndex = visits.at - (index < visits.at ? 1 : 0);
                }
            } else if (!source.forgetHistory(index, source.historyJson())) {
                close();
                return;
            }
            visits = historyMenu.snapshot(pane);
            visitQuery.forceActiveFocus();
        }
        onOpened: visitQuery.forceActiveFocus()
        onClosed: {
            visitPaste.invalidateScope();
            visits = ({items: [], at: -1});
            visitQuery.clear();
            if (pane === window.activeFileView)
                pane.forceActiveFocus();
        }
        objectName: "visitFinder"
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(Theme.space2XL * 21, (parent?.width ?? 640) - Theme.spaceXL)
        height: Math.min(Theme.space2XL * 16, (parent?.height ?? 480) - Theme.spaceXL)
        padding: Theme.spaceM
        modal: true
        focus: true
        background: Rectangle {
            radius: Theme.radiusLarge
            color: Theme.surfaceContainerHigh
            border.color: Theme.outline
            border.width: 1
        }
        contentItem: ColumnLayout {
            Label {
                Layout.fillWidth: true
                color: Theme.onSurface
                text: qsTr("Search this pane’s history")
                wrapMode: Text.Wrap
            }
            TextField {
                id: visitQuery
                QueryTools { editor: visitQuery; scopeFocused: visitFinder.activeFocus; pastePolicy: visitPaste }
                onAccepted: {
                    if (visitResults.currentItem)
                        visitFinder.run(visitResults.currentItem.modelData.index, false);
                }
                Keys.onDownPressed: visitResults.incrementCurrentIndex()
                Keys.onUpPressed: visitResults.decrementCurrentIndex()
                Keys.onPressed: event => {
                    if (event.key === Qt.Key_Delete && event.modifiers === Qt.ControlModifier &&
                            !inputMethodComposing && visitResults.currentItem) {
                        visitFinder.run(visitResults.currentItem.modelData.index, true);
                        event.accepted = true;
                    }
                }
                objectName: "visitQuery"
                Layout.fillWidth: true
                maximumLength: 1024
                implicitHeight: Math.max(Theme.touchTargetSize, Theme.scaled(40))
                placeholderText: qsTr("Find a visited folder")
                Accessible.name: placeholderText
                color: Theme.onSurface
                placeholderTextColor: Theme.onSurfaceVariant
                selectByMouse: true
                font.family: Theme.fontFamily
                selectionColor: Theme.primaryContainer
                selectedTextColor: Theme.onPrimaryContainer
                background: Rectangle {
                    radius: Theme.radiusSmall
                    color: Theme.surfaceContainer
                    border.color: visitQuery.activeFocus ? Theme.focusRingColor : Theme.outline
                    border.width: visitQuery.activeFocus ? Theme.focusStrokeWidth : 1
                }
                ContextMenu.menu: TextPasteMenu { editor: visitQuery; policy: visitPaste }
            }
            ListView {
                id: visitResults
                onModelChanged: currentIndex = model?.length ? 0 : -1
                objectName: "visitResults"
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                model: visitFinder.matches
                ScrollBar.vertical: ScrollBar {}
                delegate: RowLayout {
                    id: visitRow
                    required property var modelData
                    required property int index
                    width: visitResults.width
                    ToolbarButton {
                        onClicked: visitFinder.run(visitRow.modelData.index, false)
                        Layout.fillWidth: true
                        text: visitRow.modelData.path
                        toolTipText: text
                        checked: visitResults.currentIndex === visitRow.index
                    }
                    ToolbarButton {
                        onClicked: visitFinder.run(visitRow.modelData.index, true)
                        objectName: "forgetVisit" + visitRow.index
                        text: qsTr("Remove from history")
                        Accessible.name: Format.pair(qsTr("%1: %2"), text, visitRow.modelData.path)
                        symbol: "delete"
                        compact: true
                    }
                }
                Label {
                    anchors.centerIn: parent
                    width: parent.width
                    visible: !visitResults.count
                    text: qsTr("No matching visits")
                    color: Theme.onSurfaceVariant
                    wrapMode: Text.Wrap
                    horizontalAlignment: Text.AlignHCenter
                }
            }
            TextPasteStatus { policy: visitPaste }
            Flow {
                Layout.fillWidth: true
                ToolbarButton {
                    onClicked: visitFinder.run(-1, true)
                    objectName: "clearVisits"
                    enabled: visitFinder.visits.items.length > 1
                    text: qsTr("Clear history")
                }
                ToolbarButton {
                    onClicked: visitFinder.close()
                    text: qsTr("Close")
                }
            }
        }
        FilenamePastePolicy { id: visitPaste; target: visitQuery; plainText: true }
    }
    Dialog {
        id: namedSets
        property var saved: []
        property var chosen: null
        property int operation: 0
        property string revision: ""
        property string issue: ""
        property bool pending: false
        property bool applying: false
        property bool refreshed: false
        readonly property var source: window.activeFileView.activeDirectoryModel
        readonly property bool available: !!source && !window.activeFileView.treeActive &&
                                          !source.busy && !source.refreshing && !source.error.length &&
                                          !window.activeFileView.offProjectionSelectionCount &&
                                          source.canonicalLocation(source.location).startsWith("file:")
        readonly property string root: source ? source.canonicalLocation(source.location) : ""
        readonly property var preview: revision ? JSON.parse(revision) : null
        readonly property var operations: [qsTr("Replace selection"), qsTr("Union"), qsTr("Subtract saved"), qsTr("Intersection")]
        function save() {
            if (!saveSet.enabled)
                return;
            const name = setName.text.trim();
            const snapshot = source.selectedSourcesJson();
            if (saved.some(item => item.root === root && item.name === name)) {
                issue = qsTr("That name is already in use.");
                return;
            }
            if (!snapshot || snapshot === "[]" || !JSON.parse(snapshot).every(row => row.identity)) {
                issue = qsTr("Cannot capture this selection.");
                return;
            }
            if (saved.length >= 32 || saved.reduce((n, item) => n + item.snapshot.length, snapshot.length) > 4194304) {
                issue = qsTr("Selection storage is full. Remove a saved selection.");
                return;
            }
            chosen = {name, root, snapshot};
            saved = saved.concat([chosen]);
            setName.clear();
            revision = "";
            issue = "";
        }
        function compare(index, apply) {
            if (!chosen || chosen.root !== root || !available || pending)
                return;
            operation = index;
            applying = apply;
            pending = true;
            refreshed = false;
            issue = "";
            source.requestHardRefresh();
            if (!source.refreshing)
                finish();
        }
        function finish() {
            if (!pending || !visible || source?.refreshing)
                return;
            pending = false;
            const next = refreshed && available && chosen?.root === root ?
                         source.namedSelectionPlan(chosen.snapshot, operation) : "";
            if (!next) {
                revision = "";
                issue = qsTr("Cannot compare selections. Refresh the folder and retry.");
                return;
            }
            if (applying && revision === next) {
                if (source.selectSources(preview.receipts) === preview.count)
                    close();
                else
                    issue = qsTr("Cannot apply this selection.");
                return;
            }
            revision = next;
            if (applying)
                issue = qsTr("The selection changed. Review it again.");
        }
        function describe(change) {
            const paths = change.slice(1).filter(Boolean).map(uri => {
                const leaf = uri.split("/").pop();
                try { return Format.displayName(decodeURIComponent(leaf)); }
                catch (error) { return Format.displayName(leaf); }
            });
            const label = change[0] === "renamed" ? qsTr("Renamed") :
                          change[0] === "replaced" ? qsTr("Replaced, skipped") : qsTr("Missing or ambiguous, skipped");
            return Format.pair(qsTr("%1: %2"), label, paths.join(" → "));
        }
        onOpened: {
            chosen = null;
            revision = "";
            issue = "";
            setName.clear();
            setName.forceActiveFocus();
        }
        onClosed: {
            pending = false;
            setPaste.invalidateScope();
            window.activeFileView.forceActiveFocus();
        }
        objectName: "namedSelectionDialog"
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(Theme.space2XL * 23, (parent?.width ?? 640) - Theme.spaceXL)
        height: Math.min(Theme.space2XL * 21, (parent?.height ?? 480) - Theme.spaceXL)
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
                    color: Theme.onSurface
                    text: qsTr("Named selections in this window")
                    wrapMode: Text.Wrap
                    font.pixelSize: Theme.fontNormal
                }
                ToolbarButton {
                    onClicked: namedSets.close()
                    symbol: "close"
                    text: qsTr("Close")
                }
            }
            RowLayout {
                TextField {
                    id: setName
                    onAccepted: namedSets.save()
                    objectName: "selectionName"
                    Layout.fillWidth: true
                    maximumLength: 80
                    implicitHeight: Math.max(Theme.touchTargetSize, Theme.scaled(40))
                    placeholderText: qsTr("Selection name")
                    Accessible.name: placeholderText
                    color: Theme.onSurface
                    placeholderTextColor: Theme.onSurfaceVariant
                    selectByMouse: true
                    font.family: Theme.fontFamily
                    selectionColor: Theme.primaryContainer
                    selectedTextColor: Theme.onPrimaryContainer
                    background: Rectangle {
                        radius: Theme.radiusSmall
                        color: Theme.surfaceContainer
                        border.color: setName.activeFocus ? Theme.focusRingColor : Theme.outline
                        border.width: setName.activeFocus ? Theme.focusStrokeWidth : 1
                    }
                    ContextMenu.menu: TextPasteMenu { editor: setName; policy: setPaste }
                }
                ToolbarButton {
                    id: saveSet
                    onClicked: namedSets.save()
                    objectName: "saveNamedSelection"
                    text: qsTr("Save")
                    enabled: namedSets.available && !namedSets.pending && namedSets.source.selectedCount > 0 && !!setName.text.trim()
                }
            }
            ListView {
                id: setList
                objectName: "namedSelectionList"
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                model: namedSets.saved
                ScrollBar.vertical: ScrollBar {}
                delegate: RowLayout {
                    id: savedRow
                    required property var modelData
                    required property int index
                    readonly property bool selectedSet: namedSets.chosen?.root === modelData.root && namedSets.chosen?.name === modelData.name
                    width: setList.width
                    enabled: !namedSets.pending
                    ToolbarButton {
                        onClicked: {
                            namedSets.chosen = savedRow.modelData;
                            namedSets.revision = "";
                            namedSets.issue = "";
                        }
                        objectName: "chooseSet" + savedRow.index
                        Layout.fillWidth: true
                        text: savedRow.modelData.name
                        toolTipText: Format.displayPath(savedRow.modelData.root)
                        checked: savedRow.selectedSet
                        enabled: savedRow.modelData.root === namedSets.root
                    }
                    ToolbarButton {
                        onClicked: {
                            if (savedRow.selectedSet) {
                                namedSets.chosen = null;
                                namedSets.revision = "";
                            }
                            namedSets.saved = namedSets.saved.filter((item, index) => index !== savedRow.index);
                        }
                        objectName: "forgetSet" + savedRow.index
                        text: qsTr("Forget selection")
                        symbol: "delete"
                        compact: true
                    }
                }
            }
            Flow {
                Layout.fillWidth: true
                spacing: Theme.spaceXS
                Repeater {
                    model: namedSets.operations
                    delegate: ToolbarButton {
                        required property int index
                        required property string modelData
                        onClicked: namedSets.compare(index, false)
                        objectName: "compareSet" + index
                        text: modelData
                        checked: !!namedSets.preview && namedSets.operation === index
                        enabled: namedSets.available && !!namedSets.chosen && !namedSets.pending
                    }
                }
            }
            Label {
                Layout.fillWidth: true
                visible: text.length > 0
                color: Theme.onSurface
                text: namedSets.pending ? qsTr("Checking selection…") : namedSets.issue
                wrapMode: Text.Wrap
            }
            ListView {
                id: changedList
                objectName: "selectionChanges"
                Layout.fillWidth: true
                Layout.fillHeight: true
                visible: count > 0
                clip: true
                model: namedSets.preview?.changes ?? []
                ScrollBar.vertical: ScrollBar {}
                delegate: Label {
                    required property var modelData
                    width: changedList.width
                    text: namedSets.describe(modelData)
                    color: Theme.onSurface
                    wrapMode: Text.WrapAnywhere
                    textFormat: Text.PlainText
                }
            }
            ToolbarButton {
                onClicked: namedSets.compare(namedSets.operation, true)
                objectName: "applyNamedSelection"
                Layout.fillWidth: true
                visible: !!namedSets.preview
                enabled: namedSets.available && !namedSets.pending
                //: %1 is the number of items that will be selected after confirmation.
                text: qsTr("Apply selection (%1)").arg(Format.number(namedSets.preview?.count ?? 0))
            }
        }
        FilenamePastePolicy { id: setPaste; target: setName; plainText: true }
        Connections {
            function onRefreshApplied() {
                if (namedSets.pending)
                    namedSets.refreshed = true;
            }
            function onRefreshingChanged() {
                if (namedSets.pending && !target.refreshing)
                    Qt.callLater(namedSets.finish);
            }
            target: namedSets.source
        }
    }
    Dialog {
        id: patternDialog
        property FolderModel source: null
        property bool tree: false
        property int action: 0
        property int failure: 0
        property bool pending: false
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
        onAboutToHide: {
            patternPaste.invalidateScope();
            if (pending && source)
                source.cancelPattern();
        }
        onClosed: {
            patternPaste.invalidateScope();
            source = null;
            pending = false;
            window.activeFileView.forceActiveFocus();
        }
        objectName: "patternDialog"
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(484, parent.width - Theme.space2XL)
        padding: Theme.spaceL
        modal: true
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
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
                onTextEdited: patternDialog.failure = 0
                onAccepted: patternDialog.submit()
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
            }
            TextPasteStatus {
                objectName: "patternPasteStatus"
                policy: patternPaste
            }
            Label {
                id: patternNote
                objectName: "patternStatus"
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                color: patternDialog.failure ? Theme.mError : Theme.mOnSurfaceVariant
                text: patternDialog.pending ? qsTranslate("PropertiesDialog", "Working…") :
                                              patternDialog.failure === 1 ? qsTr(
                                                                                "Check the pattern. The selection has not changed.") :
                                                                            patternDialog.failure
                                                                            === 2 ? qsTr(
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
                        onClicked: patternDialog.action = index
                        objectName: "patternOption" + index
                        text: modelData
                        checked: patternDialog.action === index
                        enabled: !patternDialog.pending
                        wrapText: true
                        Layout.fillWidth: true
                        Layout.preferredWidth: index === 0 ? Theme.scaled(160) : Theme.scaled(96)
                    }
                }
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                ToolbarButton {
                    onClicked: patternDialog.close()
                    objectName: "patternCancel"
                    text: qsTr("Cancel")
                }
                ToolbarButton {
                    onClicked: patternDialog.submit()
                    objectName: "patternApply"
                    text: qsTr("Select")
                    symbol: "check"
                    enabled: !patternDialog.pending && patternText.text.length > 0
                }
            }
        }
        // REQ-UX-023: the "Select by pattern" field uses the product-owned
        // bounded async clipboard policy.
        FilenamePastePolicy {
            id: patternPaste
            target: patternText
            plainText: true
            blocked: patternDialog.pending
        }
        Connections {
            function onPatternFinished(status) {
                patternDialog.pending = false;
                patternDialog.failure = status;
                if (!status)
                    patternDialog.close();
                else
                    patternText.forceActiveFocus();
            }
            target: patternDialog.source
        }
    }
    Dialog {
        id: undoConflict
        property string path: ""
        onOpened: undoClose.forceActiveFocus()
        onClosed: window.activeFileView.forceActiveFocus()
        objectName: "undoMoveConflict"
        closePolicy: Popup.CloseOnEscape
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        width: Math.min(520, parent.width - Theme.space2XL)
        padding: Theme.space2XL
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
                    onClicked: undoConflict.close()
                    text: qsTr("Close")
                }
                ToolbarButton {
                    onClicked: {
                        undoConflict.close();
                        Qt.callLater(batchUndoBar.undo);
                    }
                    objectName: "undoMoveRetry"
                    text: qsTr("Try again")
                    enabled: batchRenameModel.canUndo && batchRenameModel.moveUndo &&
                             !batchRenameModel.busy
                }
            }
        }
    }
    readonly property BatchRenameDialog batchRenameDialog: batchRenameDialogLoader.item
    DialogHost {
        id: batchRenameDialogLoader
        objectName: "batchRenameDialogLoader"
        sourceComponent: BatchRenameDialog {
            renameModel: batchRenameModel
        }
    }
    readonly property bool extractionUndoAvailable: !!window.completionTarget?.archive && !
                                                    !extraction.report.publishedOp && window.folder
                                                    === primaryFolder
                                                    && primaryFolder.parentLocation(
                                                        extraction.report.folder)
                                                    === primaryFolder.canonicalLocation(
                                                        primaryFolder.location)
    function undoLast() {
        if (batchUndoBar.blocked || batchRenameModel.busy)
            return;
        if (!extractionUndoAvailable || !activeFileView.activeFocus || batchRenameModel.canUndo) {
            batchUndoBar.undo();
            return;
        }
        if (primaryFolder.undoExtraction(extraction.report.publishedOp))
            extraction.dismiss();
    }
    BatchUndoBar {
        id: batchUndoBar
        // A journal offer and a confirmed restore are separate transitions.
        // Never animate a delegate by its old name or predict the result of Undo.
        readonly property bool trashOffer: visible && !awaitingUndo && !failure
                                           && !undone && renameModel.trashUndo && renameModel.canUndo
        readonly property bool trashReturn: visible && !awaitingUndo && !failure
                                            && undone && trashRestored > 0 && outcome === "undone"
        readonly property HM.MotionValue offerMotion: HM.MotionValue {
            profile: HM.MotionProfile.Compact
            target: batchUndoBar.trashOffer ? 1 : 0
        }
        readonly property HM.MotionValue restoreMotion: HM.MotionValue {
            profile: HM.MotionProfile.Compact
            target: batchUndoBar.trashReturn ? 1 : 0
        }
        Component.onCompleted: {
            windowMotionStage.track(offerMotion);
            windowMotionStage.track(restoreMotion);
        }
        transform: Translate {
            y: batchUndoBar.trashOffer ? Theme.spaceM * (1 - batchUndoBar.offerMotion.value)
               : batchUndoBar.trashReturn ? -Theme.spaceM * (1 - batchUndoBar.restoreMotion.value) : 0
        }
        outcome: batchRenameModel.operationReport.outcome || ""
        trashRestored: batchRenameModel.operationReport.trashRestored || 0
        undoKey: window.keysFor("undo", ["Ctrl+Z"])[0] || ""
        renameModel: batchRenameModel
        blocked: window.anyModalOpen || window.activeFileView.contextMenuShowing
        returnFocusItem: window.activeFileView
        anchors.horizontalCenter: parent.horizontalCenter
        width: Math.min(640, mainLayout.width)
        y: Math.max(0, mainLayout.y + panelRow.y + panelRow.height - height - Theme.spaceM)
    }
    Connections {
        function onSearchEverywhere(query) {
            searchDialog.everywhere = true;
            searchDialog.showFor(window.activeFileView, query);
        }
        function onBatchUndoRequested() {
            window.undoLast();
        }
        function onBatchRenameRequested(sources, owner) {
            batchRenameDialogLoader.ensure().showFor(sources, window.activeFileView,
                                                     owner.location);
        }
        function onNewTabRequested(row) {
            const model = window.activeFileView.activeDirectoryModel;
            if (model)
                window.middleTab(model.rowUri(row), model.isDirectoryRow(row));
        }
        function onOtherPaneRequested(uri) {
            if (uri.length && !window.anyModalOpen)
                window.openFolderOpposite(uri);
        }
        function onNewTabUriRequested(uri, directory) {
            window.middleTab(uri, directory);
        }
        target: window.activeFileView
    }
    Shortcut {
        onActivated: registry.dispatch("undo")
        sequences: window.keysFor("undo", ["Ctrl+Z"])
        autoRepeat: false
        enabled: (batchRenameModel.canUndo || window.extractionUndoAvailable) &&
                 !batchRenameModel.busy && !batchUndoBar.blocked && (activeFileView.activeFocus
                                                                     || batchUndoBar.actionFocused)
                 && !activeFileView.newFolderEditing && !activeFileView.typeAheadComposing &&
                 !activeFileView.typeAheadText.length
    }
    Shortcut {
        onActivated: registry.dispatch("redo")
        sequences: window.keysFor("redo", ["Ctrl+Shift+Z", "Ctrl+Y"])
        autoRepeat: false
        enabled: batchRenameModel.canRedo && !batchRenameModel.busy && !batchUndoBar.blocked && (
                     activeFileView.activeFocus || batchUndoBar.actionFocused) &&
                 !activeFileView.newFolderEditing && !activeFileView.typeAheadComposing &&
                 !activeFileView.typeAheadText.length
    }
    Shortcut {
        // A single owner for the shared default chord. A user binding
        // assigned to batch rename must never trigger a cache flush.
        readonly property bool batchContext: activeFileView.activeFocus
                                             && activeFileView.selectionCount > 1
        onActivated: registry.dispatch(batchContext ? "batchRename" : "hardRefresh")
        sequences: window.keysFor("batchRename", ["Ctrl+Shift+R"])
        autoRepeat: false
        enabled: window.focusNavigationAllowed && !folder.busy && !folder.creatingDirectory &&
                 !activeFileView.typeAheadText.length && (batchContext
                                                          || window.configuredKeys.batchRename
                                                          === undefined)
    }
    Shortcut {
        onActivated: registry.dispatch("pasteAs")
        sequences: window.keysFor("pasteAs", ["Ctrl+Shift+V"])
        autoRepeat: false
        enabled: activeFileView.activeFocus && activeFileView.pasteEnabled && !window.anyModalOpen
                 && !folder.busy && !folder.creatingDirectory && !activeFileView.newFolderEditing
                 && !activeFileView.typeAheadComposing && !activeFileView.typeAheadText.length
    }
    Shortcut {
        onActivated: registry.dispatch("pasteInto")
        sequences: window.keysFor("pasteInto", ["Ctrl+Shift+Insert", "Ctrl+Alt+V"])
        autoRepeat: false
        enabled: activeFileView.activeFocus && activeFileView.pasteEnabled && !window.anyModalOpen
                 && !folder.busy && !folder.creatingDirectory && !activeFileView.newFolderEditing
                 && !activeFileView.typeAheadComposing && !activeFileView.typeAheadText.length
    }
    Shortcut {
        onActivated: registry.dispatch("groupMenu")
        sequences: window.keysFor("groupMenu", ["Ctrl+Shift+G"])
        autoRepeat: false
        enabled: activeFileView.activeFocus && !window.anyModalOpen &&
                 !activeFileView.newFolderEditing && !activeFileView.typeAheadComposing &&
                 !activeFileView.typeAheadText.length && !folder.busy && !folder.sorting &&
                 !folder.refreshing
    }
    Shortcut {
        onActivated: registry.dispatch(window.splitOpen && window.defaultPaneChord
                                       ? "openOtherPane" : "openNewWindow")
        sequences: window.keysFor("openNewWindow", ["Ctrl+Shift+Enter", "Ctrl+Shift+Return"])
        autoRepeat: false
        enabled: activeFileView.activeFocus && activeFileView.selectionCount === 1 &&
                 !window.anyModalOpen && !folder.busy && !folder.creatingDirectory &&
                 !activeFileView.newFolderEditing && !activeFileView.typeAheadComposing &&
                 !activeFileView.typeAheadText.length
    }
    Shortcut {
        onActivated: registry.dispatch("openOtherPane")
        sequences: window.keysFor("openOtherPane", ["Ctrl+Alt+Enter"])
        autoRepeat: false
        enabled: activeFileView.activeFocus && activeFileView.selectionCount === 1 &&
                 !window.anyModalOpen && !folder.busy && !folder.creatingDirectory &&
                 !activeFileView.newFolderEditing && !activeFileView.typeAheadComposing &&
                 !activeFileView.typeAheadText.length
    }
    Shortcut {
        onActivated: registry.dispatch("terminalPanel")
        sequences: terminalHost.toggleKeys
        autoRepeat: false
        enabled: !terminalHost.activeFocus && !window.anyModalOpen && (terminalHost.visible || (
                                                                           activeFileView.activeFocus
                                                                           && !folder.busy &&
                                                                           !folder.creatingDirectory
                                                                           && !activeFileView.newFolderEditing
                                                                           && !activeFileView.typeAheadComposing
                                                                           && !activeFileView.typeAheadText.length))
    }
    Shortcut {
        onActivated: registry.dispatch("showTerminal")
        sequences: window.keysFor("view.terminal", ["Shift+F4", "Alt+T"])
        autoRepeat: false
        enabled: activeFileView.activeFocus && !window.anyModalOpen && !folder.busy &&
                 !folder.creatingDirectory && !activeFileView.newFolderEditing &&
                 !activeFileView.typeAheadComposing && !activeFileView.typeAheadText.length
    }
    Shortcut {
        onActivated: registry.dispatch("middleTab")
        sequences: window.keysFor("middleTab", ["Ctrl+Alt+Shift+Enter", "Ctrl+Alt+Shift+Return"])
        autoRepeat: false
        enabled: window.fileShortcutScope && !registry.middleTabReason
    }
    Shortcut {
        onActivated: registry.dispatch("openNewTab")
        sequences: window.keysFor("openNewTab", ["Ctrl+Enter"])
        autoRepeat: false
        enabled: activeFileView.activeFocus && !registry.tabTargetReason &&
                 !window.anyModalOpen && !activeFileView.newFolderEditing &&
                 !activeFileView.typeAheadComposing && !activeFileView.typeAheadText.length
    }
    // REQ-KBD-046: the action registry advertises these chords; they own the same
    // window scope as the other view commands and are disabled while a modal or editor owns input.
    Shortcut {
        onActivated: registry.dispatch("newTab")
        sequences: window.keysFor("newTab", ["Ctrl+T"])
        autoRepeat: false
        enabled: !window.anyModalOpen && !folder.busy && !folder.creatingDirectory &&
                 !activeFileView.newFolderEditing && !activeFileView.typeAheadComposing &&
                 !address.inputMethodComposing
    }
    Shortcut {
        onActivated: registry.dispatch("closeTab")
        sequences: window.keysFor("closeTab", ["Ctrl+W"])
        autoRepeat: false
        enabled: !window.anyModalOpen && window.canCloseTab && !activeFileView.newFolderEditing &&
                 !activeFileView.typeAheadComposing && !address.inputMethodComposing
    }
    Shortcut {
        onActivated: registry.dispatch("nextTab")
        sequences: window.keysFor("nextTab", ["Ctrl+Tab", "Ctrl+PgDown", "Ctrl+6"])
        autoRepeat: false
        enabled: !window.anyModalOpen && !folder.busy && !folder.creatingDirectory &&
                 !activeFileView.newFolderEditing && !activeFileView.typeAheadComposing &&
                 !address.inputMethodComposing
    }
    Shortcut {
        onActivated: registry.dispatch("previousTab")
        sequences: window.keysFor("previousTab", ["Ctrl+Shift+Tab", "Ctrl+PgUp"])
        autoRepeat: false
        enabled: !window.anyModalOpen && !folder.busy && !folder.creatingDirectory &&
                 !activeFileView.newFolderEditing && !activeFileView.typeAheadComposing &&
                 !address.inputMethodComposing
    }
    Shortcut {
        onActivated: registry.dispatch("openWith")
        sequences: window.keysFor("openWith", ["Ctrl+Shift+O"])
        autoRepeat: false
        enabled: activeFileView.activeFocus && activeFileView.selectionCount > 0 &&
                 !window.anyModalOpen && !folder.busy && !folder.creatingDirectory &&
                 !activeFileView.newFolderEditing && !activeFileView.typeAheadComposing &&
                 !activeFileView.typeAheadText.length
    }
    Shortcut {
        onActivated: registry.dispatch("rename")
        sequences: window.keysFor("view.rename", ["F2", "Alt+R"])
        autoRepeat: false
        enabled: !activeFileView.newFolderEditing && activeFileView.activeFocus &&
                 !window.anyModalOpen && !folder.busy && !folder.creatingDirectory
                 && activeFileView.selectionCount > 0 && !activeFileView.typeAheadComposing
    }
    Shortcut {
        onActivated: registry.dispatch("fullscreen")
        sequences: window.keysFor("fullscreen", window.fullscreenKeys)
        autoRepeat: false
        enabled: window.focusNavigationAllowed
    }
    component ActionRegistry: QtObject {
        property var providerActions: []
        // Indices match FolderModel.groupBy. Share captions and dispatch with the sort menu.
        readonly property var groupTitles: [qsTr("No grouping"), qsTr("Same as sort"), qsTr(
                "File extension"), qsTr("First letter"), qsTr("Size range"), qsTr(
                "Modified day (UTC)"), qsTr("Modified month (UTC)"), qsTr("Modified year (UTC)"),
            qsTr("Tag (first alphabetically)"), qsTr("MIME type")]
        readonly property var groupingActions: groupTitles.map((label, criterion) => action(
                                                                                         "groupBy-"
                                                                                         + criterion,
                                                                                         Format.pair(
                                                                                             qsTr("%1: %2"),
                                                                                             qsTr("Group by"),
                                                                                             label), "view_list",
                                                                                         [], busy
                                                                                         || (folder.sorting
                                                                                             || folder.refreshing
                                                                                             ? unavailable :
                                                                                               ""), ()
                                                                                         => {
                                                                                             activeFileView.focusContent(
                                                                                                         );
                                                                                             folder.groupBy(
                                                                                                         criterion);
                                                                                         }))
        readonly property var numberedTabs: Array.from({
                                                           length: 9
                                                       }, (_, index) => action("numberedTab" + (
                                                                                   index + 1),
                                                                               Format.pair(qsTr(
                                                                                               "%1: %2"),
                                                                                           qsTr("Tab actions"),
                                                                                           Format.number(
                                                                                               index + 1)),
                                                                               "folder", ["Alt+" + (
                                                                                              index + 1)],
                                                                               index === 8 || index
                                                                               < window.tabLocations.length
                                                                               ? window.tabBlockReason : unavailable,
                                                                               () => {
                                                                                   // Chapter 14 reserves Alt+9 for the final tab.
                                                                                   const target
                                                                                         = index
                                                                                         === 8 ? window.tabLocations.length
                                                                                                 - 1 : index;
                                                                                   if (target
                                                                                           === window.activeTab)
                                                                                       activeFileView.focusContent(
                                                                                                   );
                                                                                   else
                                                                                       window.switchTab(
                                                                                                   target);
                                                                               }))
        // Moving focus between palette delegates must not rebuild their own model.
        readonly property bool helpTargetAvailable: commandPalette.visible || !
                                                    !window.activeFocusItem
        readonly property int actionCount: actions.length
        readonly property var tree: activeFileView.readyTreeItem
        readonly property var treeRow: tree ? tree.rows[tree.currentIndex] : null
        readonly property string unavailable: qsTr("Wait for the folder to finish loading")
        readonly property string selection: qsTr("Select a file or folder first")
        readonly property string preferencesReason: hicsPreferences.ready && !hicsPreferences.busy
                                                    ? "" : qsTr(
                                                          "Wait for the current operation to finish")
        readonly property string busy: folder.busy || folder.creatingDirectory ? unavailable : ""
        readonly property string needsSelection: busy || (activeFileView.selectionCount ? "" :
                                                                                          selection)
        readonly property PlacesSidebar placePane: window.narrowPlaces ? narrowPlacesSidebar :
                                                                         widePlaces
        readonly property string upReason: activeFileView.canNavigateUp ? "" :
                                           activeFileView.parentTarget ? unavailable : qsTr("No parent folder")
        readonly property string tabTarget: window.selectedTabTarget()
        readonly property string tabTargetReason: window.tabBlockReason || (activeFileView.switching
            || folder.refreshing || folder.sorting ? unavailable : tabTarget.length ? "" :
            qsTr("Select exactly one folder"))
        readonly property string middleTabReason: {
            if (busy || primaryFolder.busy || folder.refreshing || folder.sorting || activeFileView.switching
                    || window.previewReturnTab >= 0)
                return unavailable;
            if (activeFileView.treeActive)
                return treeRow?.uri && treeRow.uri === tree.currentUri ? "" : selection;
            if (activeFileView.columnsActive && !activeFileView.readyColumnsItem?.currentUri)
                return selection;
            const row = activeFileView.currentIndex;
            return row >= 0 && row < folder.count ? "" : selection;
        }
        readonly property bool usageSelection: !busy && !folder.refreshing && !folder.sorting &&
                                               !activeFileView.treeActive &&
                                               !activeFileView.switching
                                               && activeFileView.selectionCount === 1
        readonly property bool usageAtCursor: usageSelection && folder.selectionRevision.length > 0
                                              && folder.isRowSelected(activeFileView.currentIndex)
        // Moving the cursor again outside the same selection must not rescan the directory.
        readonly property int usageRow: !usageSelection ? -1 : usageAtCursor
                                                          ? activeFileView.currentIndex :
                                                            folder.selectionRevision.length
                                                            ? folder.rowForSourceSnapshot(
                                                                  folder.selectedSourcesJson()) : -1
        readonly property bool usageAvailable: usageRow >= 0 && folder.isDirectoryRow(usageRow)
        readonly property string rowReason: busy || (activeFileView && !activeFileView.treeActive
                                                     && activeFileView.cursorRow >= 0 &&
                                                     !activeFileView.switching ? "" : selection)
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
                "crashReports", qsTr("Show crash reports"), "info", [], "", () => Qt.callLater(() => crashReportsLoader.ensure(
                                                                                                         ).open())),
            action("transfer", qsTr("Transfer settings…"), "import_export", [], preferencesReason,
                   () => Qt.callLater(settingsTransfer.open)),
            action("indexSettings", qsTranslate("SearchDialog", "Index settings"), "search", [], "",
                   () => searchDialog.showIndexSettings(activeFileView)),
            action("windowProfiles", qsTr("Window profiles"), "tune", [], preferencesReason,
                   () => Qt.callLater(windowProfiles.open)),
            action("settingsCenter", qsTr("Settings…"), "settings", ["Ctrl+,"], "",
                   () => Qt.callLater(settingsCenter.open)),
            action("keyboardEdit", qsTr("Edit shortcuts"), "edit", [], "", () => Qt.callLater(()
                                                                                              => keyEditor.open(
                                                                                                     ))), action(
                "toggleTheme", qsTr("Color scheme"), "contrast", ["Ctrl+Alt+K"], preferencesReason, (
                    ) => hicsPreferences.requestThemeMode((Theme.themeMode + 1) % 3)), action(
                "toggleDensity", window.densityActionText, "view_list", ["Ctrl+Alt+D"],
                preferencesReason, () => hicsPreferences.requestDensity((Theme.density + 1) % 3)),
            action("exportShortcuts", qsTranslate("KeyEditor", "Export"), "upload",
                   ["Ctrl+Alt+Shift+E"], preferencesReason, () => keyEditor.exportProfile()), action(
                "importShortcuts", qsTranslate("KeyEditor", "Import"), "download",
                ["Ctrl+Alt+Shift+I"], preferencesReason, () => keyEditor.importProfile()), action(
                "resetShortcuts", qsTranslate("KeyEditor", "Reset all"), "restart_alt",
                ["Ctrl+Alt+Shift+R"], preferencesReason, () => keyEditor.resetProfile()), action(
                "printShortcutSheet", qsTranslate("KeyEditor", "PDF"), "print", ["Ctrl+P"],
                preferencesReason, () => keyEditor.printSheet()), action("vim", window.vimMode
                                                                         ? qsTr("Disable Vim mode") :
                                                                           qsTr("Enable Vim mode"),
                                                                         "edit", [], "", ()
                                                                         => window.toggleVim()),
            action("help", qsTr("Keyboard shortcuts"), "info", ["F1", "Ctrl+?"], "", ()
                   => Qt.callLater(() => commandPalette.showFor(window.activeFileView, true))),
            action("appMenu", qsTr("Application menu"), "menu", ["Ctrl+M", "F10"],
                   window.anyModalOpen ? qsTr("Wait for the current operation to finish") : "", ()
                   => window.openApplicationMenu()), action("toggleTreeNode", treeRow?.expanded
                                                            ? qsTranslate("FolderTree",
                                                                          "Collapse folder") :
                                                              qsTranslate("FolderTree",
                                                                          "Expand folder"), treeRow
                                                            ?.expanded ? "expand_less" :
                                                                         "expand_more",
                                                            ["Ctrl+Alt+Space"], busy || (tree
                                                                                         ?.interactionEnabled
                                                                                         && treeRow
                                                                                         ?.directory
                                                                                         ? "" : selection),
                                                            () => tree.toggle(tree.currentIndex)),
            action("sidePreview", qsTr("Preview panel"), "visibility", ["Ctrl+Alt+O"], "", ()
                   => sidePreview.toggle()), action("folderUsage", qsTranslate("PropertiesDialog",
                                                                               "Calculate space used"),
                                                    "calculate", ["Ctrl+Alt+S"], usageAvailable
                                                    ? "" : busy || selection, () => {
                                                        const row = usageRow;
                                                        if (row < 0 || !folder.isRowSelected(row)
                                                                || !folder.isDirectoryRow(row))
                                                            return;
                                                        properties.returnFocusItem = activeFileView;
                                                        properties.showUsageFor(folder.rowUri(row),
                                                                                folder.rowName(
                                                                                    row));
                                                    }), action("historyList", qsTr(
                                                                   "Navigation history"), "history",
                                                               ["Alt+Down"], window.activeFolder
                                                               ?.busy || window.activeFolder
                                                               ?.refreshing ? qsTr(
                                                                                  "Wait for the folder to finish loading") :
                                                                              window.historyAvailable
                                                                              ? "" : qsTr(
                                                                                    "No navigation history"),
                                                               () => window.showHistory()), action(
                "findVisit", qsTr("Search this pane’s history"), "search", [],
                window.historyAvailable && !window.activeFolder.busy && !window.activeFolder.refreshing ?
                "" : qsTr("No navigation history"), () => visitFinder.show()), action(
                "elementHelp", qsTr("Element help"), "help", ["Ctrl+F1", "Ctrl+Alt+Shift+H"],
                helpTargetAvailable ? "" : qsTr("No focused control"), () => window.showElementHelp(
                                                                                 )), action(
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
                                                        ["Ctrl+Z"], "", () => window.undoLast()),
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
                "checksums", qsTr("SHA-256 checksums"), "info", [], busy,
                () => checksums.inspect(activeFolder.canonicalLocation(activeFileView.activeLocation), activeFileView.selectionSourcesJson())), action(
                "diskUsage", qsTr("Disk usage"), "storage", [], busy,
                () => diskUsage.inspect(activeFileView, activeFolder.canonicalLocation(activeFileView.activeLocation))), action(
                "findDuplicates", qsTr("Find exact duplicates"), "file_copy", [], busy,
                () => compareFolders.showDuplicates(activeFolder.canonicalLocation(activeFileView.activeLocation))), action(
                "compareFolders", qsTr("Compare folders"), "view_column", [],
                window.otherFileView && !window.otherFileView.activeDirectoryModel.busy
                ? busy : unavailable, () => {
                    const secondary = secondaryLoader.item.fileView;
                    compareFolders.showPair(view.activeDirectoryModel.canonicalLocation(view.activeLocation),
                                            secondary.activeDirectoryModel.canonicalLocation(secondary.activeLocation));
                }), action(
                "split", qsTr("Split view"), "view_column", ["Ctrl+Alt+E"], "", () => window.toggleSplit(
                                                                                          )), action(
                "customActions", qsTr("Custom actions"), "edit", [], "", () => actionBuilderDialog.showEditor(window.activeFolder)), action(
                "editContextMenus", qsTr("Customize context menus"), "edit", [], "", () => contextEditor.showEditor()), action(
                "editToolbar", qsTr("Customize toolbar"), "edit", [], "", () => toolbarEditor.showEditor()), action(
                "pairNavigation", pairedNavigation.commandText, "link", [],
                pairedNavigation.linked || pairedNavigation.available ? "" : unavailable,
                () => pairedNavigation.toggle()), action(
                "filter", qsTr("Filter this folder"), "filter_list", ["Ctrl+F"], "", () => filterBar.open()), action(
                "search", qsTr("Find in subfolders"), "search", ["Ctrl+Shift+F"], "", () => {
                    searchDialog.everywhere = false;
                    searchDialog.showFor(activeFileView, "");
                }), action("searchHome", qsTranslate("FolderPlaceholder", "Search home folder"),
                           "search", [], "", () => {
                               searchDialog.everywhere = true;
                               searchDialog.showFor(activeFileView, "");
                           }), action("recentFiles", qsTranslate("SearchDialog", "Recent files"),
                                      "history", [], "", () => searchDialog.showRecent(
                                                                   activeFileView)), action(
                "refresh", qsTr("Refresh"), "refresh", window.refreshKeys, "", () => folder.requestManualRefresh(
                                                                                         )), action(
                "hardRefresh", qsTr("Reload and clear cache"), "refresh", [], busy, ()
                => folder.requestHardRefresh()), action("refreshThumbnails", qsTr(
                                                            "Regenerate visible thumbnails"),
                                                        "refresh", ["Ctrl+Alt+R"],
                                                        activeFileView.columnsActive
                                                        || activeFileView.treeActive ? unavailable :
                                                                                       busy, ()
                                                        => activeFileView.refreshVisibleThumbnails(
                                                               )), action("places", qsTr("Places"),
                                                                          "folder", window.placesKeys,
                                                                          "", () => window.togglePlaces(
                                                                                        )), action(
                "hidden", qsTr("Show hidden files"), "visibility", ["Ctrl+H", "Ctrl+Shift+H"],
                folder.sorting || folder.refreshing ? unavailable : "", () => window.toggleHidden()),
            action("sortName", qsTr("Name"), "arrow_upward", [], busy || (folder.sorting
                                                                          || folder.refreshing
                                                                          ? unavailable : ""), ()
                   => {
                       activeFileView.forceActiveFocus();
                       folder.sortBy(0, folder.sortDescending);
                   }), action("sortSize", qsTr("Size"), "arrow_upward", [], busy || (folder.sorting
                                                                                     || folder.refreshing
                                                                                     ? unavailable :
                                                                                       ""), () => {
                                                                                           activeFileView.forceActiveFocus(
                                                                                                       );
                                                                                           folder.sortBy(
                                                                                                       1, folder.sortDescending);
                                                                                       }), action(
                "sortModified", qsTr("Modified"), "arrow_upward", [], busy || (folder.sorting || folder.refreshing
                                                                               ? unavailable : ""), (
                    ) => {
                        activeFileView.forceActiveFocus();
                        folder.sortBy(2, folder.sortDescending);
                    }), action("sortAllocated", qsTr("On disk"), "arrow_upward", [], busy || (
                                   folder.sorting || folder.refreshing ? unavailable : ""), () => {
                                       activeFileView.forceActiveFocus();
                                       folder.sortBy(3, folder.sortDescending);
                                   }), action("sort", qsTr("Sorting…"), "arrow_upward",
                                              ["Ctrl+Shift+L"], busy || (folder.sorting
                                                                         || folder.refreshing
                                                                         ? unavailable : ""), ()
                                              => window.openSortMenu()), action("sortDirection",
                                                                                folder.sortDescending
                                                                                ? qsTr("Descending") :
                                                                                  qsTr("Ascending"),
                                                                                "arrow_upward", [],
                                                                                busy || (folder.sorting
                                                                                         || folder.refreshing
                                                                                         ? unavailable :
                                                                                           ""), ()
                                                                                => {
                                                                                    activeFileView.forceActiveFocus(
                                                                                                );
                                                                                    folder.toggleSort(
                                                                                                );
                                                                                }), action(
                "foldersFirst", qsTr("Folders first"), "arrow_downward", [], busy || (
                    folder.sorting || folder.refreshing ? unavailable : ""), () => {
                        activeFileView.forceActiveFocus();
                        folder.setFoldersFirst(folder.mixDirectories);
                    }), action("clearSorting", qsTr("Clear sorting"), "restart_alt", [], busy || (
                                   folder.sorting || folder.refreshing ? unavailable : ""), () => {
                                       folder.cancelSort();
                                       activeFileView.forceActiveFocus();
                                   }), action("compactGrid", qsTr("Compact grid"), "view_column", [], "",
                                            () => activeFileView.setMode("compactGrid")), action("icons", qsTr("Icons"), "grid_view", ["Ctrl+1"], "", (
                                                  ) => activeFileView.setIcons(true)), action("list",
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
            action("archiveEdit", qsTr("Edit ZIP member…"), "edit", [],
                   !archiveWork.visible && !activeFileView.treeActive && activeFileView.currentIndex >= 0
                   && window.zipEditorAvailable && !window.activeFolder.isDirectoryRow(activeFileView.currentIndex)
                   ? busy : unavailable, () => archiveWork.begin(window.activeFolder.rowUri(activeFileView.currentIndex))),
            action("projectFiles", qsTr("Photo project groups…"), "collections", [],
                   activeFileView.localTemplateTarget && !activeFileView.treeActive
                   ? busy : qsTr("Choose a local folder"), () => projectFiles.open()),
            action("photoReview", qsTr("Compare photos…"), "compare", [],
                   activeFileView.localTemplateTarget && activeFileView.selectionCount >= 2 && activeFileView.selectionCount <= 128
                   ? busy : qsTr("Select 2–128 local photos"),
                   () => photoReview.prepare(activeFileView.selectionSourcesJson())),
            action("imageActions", qsTr("Image actions…"), "image", [],
                   activeFileView.localTemplateTarget && activeFileView.writableLocation && !folder.creatingDirectory
                   ? needsSelection : qsTr("Choose a writable local folder"),
                   () => imageActions.prepare(activeFileView.selectionSourcesJson())),
            action("clipboardDocument", qsTr("Save clipboard as file…"), "content_paste", [],
                   activeFileView.localTemplateTarget && activeFileView.writableLocation && !folder.creatingDirectory
                   ? busy : qsTr("Choose a writable local folder"),
                   () => Qt.callLater(clipboardDocument.open)),
            action("groupSelection", qsTranslate("FileView", "New folder with selection…"),
                   "create_new_folder", [], activeFileView.canGroupSelection ? "" : (needsSelection
                                                                                     || qsTr("Choose a local folder")),
                   () => activeFileView.beginGroupSelection()), action("createTemplate", qsTranslate(
                                                                           "FileView",
                                                                           "Create from template…"),
                                                                       "note_add", [],
                                                                       activeFileView.localTemplateTarget
                                                                       ? busy : qsTr(
                                                                             "Choose a local folder"),
                                                                       () => activeFileView.chooseTemplate(
                                                                                 )), action(
                "newFile", qsTr("Create file"), "note_add", ["Ctrl+Shift+M"], busy, ()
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
                needsSelection, () => window.openInOtherPane()), action("createAesZip", qsTr(
                                                                            "Create encrypted ZIP…"),
                                                                        "folder_zip", [],
                                                                        tarDialog.running
                                                                        || extraction.running
                                                                        ? unavailable :
                                                                          needsSelection, ()
                                                                        => Qt.callLater(()
                                                                                        => tarDialog.prepare(
                                                                                               true))), action(
                "addToArchive", qsTr("Add file to existing archive…"), "folder_zip", [],
                tarDialog.running || extraction.running ? unavailable :
                                                          activeFileView.selectionCount !== 2
                                                          ? selection : needsSelection, ()
                => Qt.callLater(() => tarDialog.prepare(false, true))), action("createTar", qsTr(
                                                                                   "Create TAR archive…"),
                                                                               "folder_zip",
                                                                               ["Ctrl+Alt+A"],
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
                   tarDialog.running || !extraction.available || batchExtraction.visible ? unavailable : needsSelection,
                   () => activeFileView.selectionCount > 1 ?
                     batchExtraction.start(window.activeFileView.selectionSourcesJson()) :
                     extraction.start(window.activeFileView.selectionSourcesJson())), action(
                "groupMenu", qsTr("Group by"), "view_list", ["Ctrl+Shift+G"], busy || (
                    folder.sorting || folder.refreshing ? unavailable : ""), ()
                => keyboardGroups.showChoices()), action("openNewWindow", qsTr("Open in new window"),
                                                         "open_in_new", ["Ctrl+Shift+Enter"],
                                                         needsSelection, ()
                                                         => window.openInNewWindow()), action(
                "openNewTab", tabTarget.length ? Format.pair(qsTr("%1: %2"),
                    qsTr("Open selected folder in new tab"), Format.displayName(
                        window.describeTab(tabTarget).parts[0])) : qsTr("Open selected folder in new tab"),
                "folder", ["Ctrl+Enter"], tabTargetReason, () => window.openSelectedInNewTab()),
            action("findWindowTab", qsTr("Find tabs and windows"), "search", [], busy, () => tabFinder.open()),
            action("workspaces", qsTr("Workspaces"), "folder", [], busy, () => workspacePicker.open()),
            action("newTab", qsTr("New tab here"), "add", ["Ctrl+T"], window.tabBlockReason,
                   () => window.openNewTab(activeFileView.activeLocation)),
            action("createLink", qsTr("Create symbolic link here"), "link", ["Ctrl+Alt+L"],
                   needsSelection || (linkHere.available ? "" : qsTr(
                                                               "The destination is unavailable.")), (
                       ) => linkHere.create()), action("queueCopyOther", qsTr(
                                                           "Queue copy to other panel"), "file_copy",
                                                       [], panelDrop.available ? "" : unavailable, (
                                                           ) => panelDrop.enqueue("copy")), action(
                "queueMoveOther", qsTr("Queue move to other panel"), "drive_file_move", [],
                panelDrop.available && !panelDrop.copyOnly ? "" : unavailable, () => panelDrop.enqueue(
                                                                                         "move")), action(
                "queueLinkOther", qsTr("Queue links in other panel"), "link", [],
                panelDrop.available && !panelDrop.copyOnly ? "" : unavailable, ()
                => panelDrop.enqueue("link")), action("cancelQueuedDrops", qsTr(
                                                          "Cancel queued drops"), "cancel", [],
                                                      window.dropQueue.length ? "" : unavailable, (
                                                          ) => panelDrop.cancelQueue()), action(
                "middleTab", qsTr("Open folder in background or preview file in a tab"), "add",
                ["Ctrl+Alt+Shift+Enter"], middleTabReason, () => {
                    if (activeFileView.treeActive) {
                        window.middleTab(tree.currentUri, tree.currentDirectory);
                        return;
                    }
                    const row = activeFileView.currentIndex;
                    window.middleTab(folder.rowUri(row), folder.isDirectoryRow(row));
                }), action("home", qsTr("Home"), "home", ["Ctrl+Alt+H"], busy, () => {
                    activeFileView.focusContent();
                    activeFileView.navigateHome();
                }), action("restoreTab", qsTr("Reopen closed tab"), "history", ["Ctrl+Shift+T"],
                           window.closedTabGroups.length > 0 && window.canReceiveTab ? "" : unavailable, ()
                           => window.restoreTab()), action("duplicateTab", qsTr("Duplicate tab"),
                                                           "add", ["Ctrl+Shift+D"], window.tabBlockReason, ()
                                                           => window.arrangeTabs("duplicate",
                                                                                 window.activeTab)),
            action("closeSplit", qsTr("Keep current panel: %1").arg(Format.displayPath(
                                                                        activeFileView.activeLocation)),
                   "view_column", ["Ctrl+Shift+W"], window.splitOpen ? "" : unavailable, () => {
                       if (window.splitOpen)
                           window.toggleSplit();
                   }), action("parentTab", Format.pair(qsTr("%1: %2"), qsTr("Up"), qsTr(
                                                           "Open in new tab")), "arrow_upward",
                              ["Ctrl+Alt+Up"], upReason || window.tabBlockReason, () => {
                                  const parent = activeFileView.parentTarget;
                                  if (parent.length)
                                      window.openNewTab(parent);
                              }), action("openTrash", qsTr("Trash"), "delete", ["Ctrl+Alt+Delete"],
                                         "", () => trashPanel.open()), action("clearTrash",
                                                                              qsTranslate(
                                                                                  "TrashPanel",
                                                                                  "Empty the trash…"),
                                                                              "delete_sweep",
                                                                              ["Ctrl+Shift+Delete"],
                                                                              trashPanel.opened
                                                                              ? trashPanel.clearTrashReason :
                                                                                "", () => trashPanel.clearTrash(
                                                                                              )), action(
                "copyTab", qsTr("Copy tab for another window"), "content_copy", [], busy, ()
                => tabMenu.copyForWindow(window.activeTab)), action("pasteTab", qsTr(
                                                                        "Paste tab from another window"),
                                                                    "content_paste", [], busy, ()
                                                                    => tabMenu.pasteFromWindow()),
            action("tabMenu", qsTr("Tab actions"), "more_horiz", [], window.tabBlockReason, () => {
                tabMenu.exitFocusTarget = window.activeFileView;
                tabMenu.row = window.activeTab;
                tabMenu.popup();
            }), action("closeTab", qsTr("Close"), "close", ["Ctrl+W"], window.canCloseTab ? "" : unavailable, (
                           ) => window.closeTab()), action("nextTab", qsTranslate("GalleryView",
                                                                                  "Next"), "chevron_right",
                                                           ["Ctrl+Tab", "Ctrl+PgDown", "Ctrl+6"],
                                                           window.tabBlockReason, () => window.nextTab()), action(
                "previousTab", qsTranslate("GalleryView", "Previous"), "chevron_left",
                ["Ctrl+Shift+Tab", "Ctrl+PgUp"], window.tabBlockReason, () => window.previousTab()), action(
                "contextMenu", qsTr("Selection"), "folder_special", ["Shift+F10", "Menu"], "", () => activeFileView.showKeyboardContext(
                                                                                                         )), action(
                "terminalPanel", qsTr("Toggle terminal panel"), "terminal", ["Ctrl+Alt+T"], "", ()
                => terminalHost.toggle()), action("showTerminal", qsTr("Show in terminal"),
                                                  "terminal", ["Shift+F4", "Alt+T"], "", ()
                                                  => shellBridge.showInTerminal(
                                                         activeFileView.activeLocation)), action(
                "trash", qsTr("Move to Trash"), "delete", ["Delete", "F8"], needsSelection, ()
                => activeFileView.requestTrash()), action("deletePermanent", qsTr(
                                                              "Delete permanently"),
                                                          "delete_forever", ["Shift+Delete"],
                                                          needsSelection, ()
                                                          => activeFileView.permanentDeleteRequested(
                                                                 )), action("rename", qsTr("Rename"),
                                                                            "edit", ["F2", "Alt+R"],
                                                                            needsSelection, ()
                                                                            => activeFileView.beginRename(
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
                                                                     false)), action("copyUri", qsTr("Copy URI"), "link", [],
                        needsSelection, () => activeFileView.copySelectedUri()), action("copyName",
                                                                                     qsTr("Copy name"),
                                                                                     "text_fields",
                                                                                     ["Ctrl+Alt+C"],
                                                                                     needsSelection,
                                                                                     () => activeFileView.copySelectedText(
                                                                                               true)), action(
                "paste", qsTr("Paste"), "content_paste", ["Ctrl+V", "Shift+Insert"], busy || (
                    folder.trashing || !window.pasteJobsIdle ? qsTr(
                                                                   "Wait for the current operation to finish") :
                                                               ""), ()
                => activeFileView.requestPaste()), action("pasteAs", qsTranslate("FileView",
                                                                                 "Paste as"),
                                                          "content_paste", ["Ctrl+Shift+V"], busy
                                                          || (window.pasteJobsIdle ? "" : qsTr(
                                                                                         "Wait for the current operation to finish")),
                                                          () => activeFileView.openPasteAs()),
            action("pasteInto", qsTr("Paste into folder"), "content_paste", ["Ctrl+Shift+Insert",
                                                                             "Ctrl+Alt+V"], busy || (
                       window.pasteJobsIdle ? "" : qsTr("Wait for the current operation to finish")),
                   () => pastePicker.choose(activeFileView)), action("moveTo", qsTr("Move to…"),
                                                                     "drive_file_move", [],
                                                                     needsSelection || (
                                                                         folder.trashing
                                                                         ? unavailable : ""), ()
                                                                     => window.showMoveDialog()),
            action("properties", qsTr("Properties"), "info", ["Alt+Enter", "Ctrl+I"], busy || ((
                                                                                                   activeFileView.treeActive
                                                                                                   ? activeFileView.treeCurrentUri.length
                                                                                                     > 0 : activeFileView.currentIndex
                                                                                                     >= 0 && activeFileView.currentIndex
                                                                                                     < folder.count)
                                                                                               ? "" : selection),
                   () => window.showProperties()), action("back", qsTr("Back"), "arrow_back",
                                                          ["Alt+Left"],
                                                          activeFileView.canNavigateBack ? "" : qsTr(
                                                                                               "No earlier folder"),
                                                          () => activeFileView.navigateBack()),
            action("forward", qsTr("Forward"), "arrow_forward", ["Alt+Right"],
                   activeFileView.canNavigateForward ? "" : qsTr("No later folder"), ()
                   => activeFileView.navigateForward()), action("up", qsTr("Up"), "arrow_upward",
                                                                ["Alt+Up", "Backspace"], upReason, ()
                                                                => activeFileView.navigateUp()),
            action("zoomIn", qsTr("Increase icon size"), "zoom_in", ["Ctrl+=", "Ctrl++"],
                   activeFileView.zoomLevel < Theme.iconSizes.length - 1 ? "" : qsTr(
                                                                               "Maximum icon size"),
                   () => activeFileView.changeZoom(1)), action("zoomOut", qsTr("Decrease icon size"),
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
            action("namedSelections", qsTr("Named selections"), "select_all", [],
                   namedSets.available ? "" : unavailable, () => namedSets.open()),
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
                                                                                       => propertyChooserLoader.ensure(
                                                                                              ).open());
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
            action("autoMountRemovable", qsTr("Auto-mount removable drives in Files"), "storage", [],
                   hicsPreferences.ready && !hicsPreferences.busy ? "" : unavailable, ()
                   => hicsPreferences.requestAutoMountRemovable(
                          !hicsPreferences.autoMountRemovable)), action("renameSelectBasenameOnly",
                                                                        qsTr("Select only the name when renaming files"),
                                                                        "edit", [],
                                                                        hicsPreferences.ready &&
                                                                        !hicsPreferences.busy ? "" :
                                                                                                qsTr("Wait for the folder to finish loading"),
                                                                        () => hicsPreferences.requestRenameSelectBasenameOnly(
                                                                                  !hicsPreferences.renameSelectBasenameOnly)),
            action("viewDefault", qsTr("Use this view by default"), "view_list", [], "", ()
                   => activeFileView.activeDirectoryModel.rememberMode(activeFileView.mode, true)),
            action("rememberView", qsTr("Remember view for this folder"), "folder", [], "", ()
                   => activeFileView.activeDirectoryModel.rememberMode(activeFileView.mode,
                                                                       false))].concat(
            groupingActions, providerActions, numberedTabs)
        function action(code, title, symbol, keys, reason, run) {
            if (folder.volumeReadOnly && ["createLink", "createTar", "createAesZip", "addToArchive",
                                          "extractHere", "newFolder", "newFile", "createTemplate",
                                          "groupSelection", "rename", "batchRename", "cut", "paste",
                                          "pasteAs", "pasteInto", "moveTo", "trash",
                                          "deletePermanent"].includes(code))
                reason = window.readOnlyReason(folder);
            const binding = window.bindingNames[code] || (keys.length ? code : "");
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
        function routed(text) {
            if (text.startsWith("@"))
                return action("local", qsTr("Filter this folder"), "filter_list", [], "", () => {
                    filterBar.open();
                    filterBar.navigationItem.text = text.slice(1);
                });
            if (text.startsWith("/"))
                return action("global", qsTr("Find in subfolders"), "search", [], "", () => {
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
        objectName: "actionRegistry"
    }
    ActionRegistry {
        id: registry
    }
    CommandPalette {
        id: commandPalette
        onRunning: (code, text) => {
            window.activeFileView.forceActiveFocus();
            const route = registry.routed(text);
            if (route && route.code === code && !route.reason)
                route.run();
            else
                registry.dispatch(code);
        }
        registryModel: registry
        keyModel: primaryFolder
    }
    Shortcut {
        onActivated: registry.dispatch("help")
        sequences: window.keysFor("help", ["F1", "Ctrl+?"])
        autoRepeat: false
        enabled: !window.anyModalOpen && !activeFileView.contextMenuShowing &&
                 !activeFileView.typeAheadComposing
    }
    Shortcut {
        onActivated: registry.dispatch("appMenu")
        sequences: window.keysFor("appMenu", ["Ctrl+M", "F10"])
        autoRepeat: false
        enabled: window.focusNavigationAllowed
    }
    Shortcut {
        onActivated: registry.dispatch("sidePreview")
        sequences: window.keysFor("sidePreview", ["Ctrl+Alt+O"])
        autoRepeat: false
        enabled: window.fileShortcutScope || (window.focusNavigationAllowed && sidePreview.shown && (
                                                  previewRight.activeFocus
                                                  || previewBelow.activeFocus))
    }
    Shortcut {
        onActivated: registry.dispatch("toggleTreeNode")
        sequences: window.keysFor("toggleTreeNode", ["Ctrl+Alt+Space"])
        autoRepeat: false
        enabled: window.fileShortcutScope && activeFileView.treeActive
    }
    Shortcut {
        onActivated: registry.dispatch("folderUsage")
        sequences: window.keysFor("folderUsage", ["Ctrl+Alt+S"])
        autoRepeat: false
        enabled: window.fileShortcutScope && registry.usageAvailable
    }
    Shortcut {
        onActivated: registry.dispatch("historyList")
        sequences: window.keysFor("historyList", ["Alt+Down"])
        autoRepeat: false
        enabled: window.navigationKeysEnabled && window.historyAvailable
    }
    Shortcut {
        onActivated: registry.dispatch("elementHelp")
        sequences: window.keysFor("elementHelp", ["Ctrl+F1", "Ctrl+Alt+Shift+H"])
        autoRepeat: false
        enabled: !!window.activeFocusItem && !elementHelpDialog.visible &&
                 !address.inputMethodComposing && !activeFileView.typeAheadComposing &&
                 !keyEditor.recording.length
    }
    Shortcut {
        onActivated: registry.dispatch("palette")
        sequences: window.keysFor("palette.open", ["Ctrl+Shift+P", "Ctrl+K"])
        autoRepeat: false
        enabled: !window.anyModalOpen && !activeFileView.contextMenuShowing &&
                 !address.inputMethodComposing && !activeFileView.typeAheadComposing
    }
    TelemetryDialog {
        id: telemetryDialog
        returnFocusItem: window.activeFileView
    }
    DialogHost {
        id: crashReportsLoader
        objectName: "crashReportsLoader"
        sourceComponent: CrashReportsDialog {
            returnFocusItem: window.activeFileView
        }
    }
    // Default file gestures stay with the projection. Only explicit overrides
    // need a new Qt shortcut, scoped away from editors and IME composition.
    readonly property bool fileShortcutScope: window.focusNavigationAllowed
                                              && activeFileView.activeFocus &&
                                              !activeFileView.renamingEntry &&
                                              !activeFileView.typeAheadText.length
    readonly property var localOverrides: Object.keys(configuredKeys).filter(id => ["selectOne",
    "toggleItem", "range", "addRange", "scrollUp", "scrollDown", "open", "quickView", "contextMenu",
    "trash", "deletePermanent", "copy", "cut", "copyPath", "copyName", "paste", "all", "invert",
    "clear"].includes(id))
    Instantiator {
        model: window.localOverrides
        delegate: Shortcut {
            required property string modelData
            sequences: window.keysFor(modelData, [])
            autoRepeat: false
            enabled: window.fileShortcutScope
            onActivated: registry.dispatch(modelData)
        }
    }
    // Consume a retired gesture before a legacy Keys handler sees it, unless
    // another action owns it now. Keep the registry as the only key map.
    readonly property var retiredFileKeys: {
        if (!Object.keys(window.configuredKeys).some(id => id !== "_scheme"))
            return [];
        const active = new Set();
        const removed = new Set();
        for (const action of registry.actions) {
            for (const key of action.keys)
                active.add(keyEditor.identity(key));
            if (action.binding && window.configuredKeys[action.binding] !== undefined) {
                for (const key of action.defaults) {
                    removed.add(key);
                    if (key.endsWith("Enter"))
                        removed.add(key.slice(0, -5) + "Return");
                }
            }
        }
        return Array.from(removed).filter(key => !active.has(keyEditor.identity(key)));
    }
    Dialog {
        id: elementHelpDialog
        property string elementName: ""
        property string elementDescription: ""
        readonly property string accessibleName: elementName
        readonly property string accessibleDescription: elementDescription
        property Item returnFocusItem: null
        onOpened: {
            helpScroll.contentItem.contentY = 0;
            elementHelpClose.forceActiveFocus();
        }
        onClosed: {
            const target = returnFocusItem;
            returnFocusItem = null;
            if (target && target.visible && target.enabled)
                target.forceActiveFocus(Qt.ShortcutFocusReason);
            else if (window.activeFileView)
                window.activeFileView.focusContent();
        }
        objectName: "elementHelpDialog"
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        closePolicy: Popup.CloseOnEscape
        width: Math.min(Theme.scaled(484), parent.width - Theme.space3XL)
        height: Math.min(implicitHeight, parent.height - Theme.space3XL)
        padding: Theme.spaceL
        background: Rectangle {
            color: Theme.surfaceContainerHigh
            radius: Theme.radiusDialog
            border.color: Theme.outline
        }
        contentItem: ColumnLayout {
            spacing: Theme.spaceM
            Label {
                Layout.fillWidth: true
                text: qsTr("Element help")
                color: Theme.mOnSurface
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontHeadline
                wrapMode: Text.Wrap
            }
            ScrollView {
                id: helpScroll
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.minimumHeight: 0
                clip: true
                contentWidth: availableWidth
                contentHeight: helpBody.implicitHeight
                ScrollBar.horizontal.policy: ScrollBar.AlwaysOff
                ColumnLayout {
                    id: helpBody
                    width: helpScroll.availableWidth
                    spacing: Theme.spaceS
                    Label {
                        Layout.fillWidth: true
                        text: qsTr("Accessible name")
                        color: Theme.onSurfaceVariant
                        font.family: Theme.fontFamily
                    }
                    Label {
                        objectName: "elementHelpName"
                        Layout.fillWidth: true
                        text: elementHelpDialog.elementName.length ? elementHelpDialog.elementName :
                                                                     qsTr("No accessible name")
                        color: Theme.mOnSurface
                        font.family: Theme.fontFamily
                        wrapMode: Text.WrapAnywhere
                        textFormat: Text.PlainText
                    }
                    Label {
                        Layout.fillWidth: true
                        text: qsTr("Accessible description")
                        color: Theme.onSurfaceVariant
                        font.family: Theme.fontFamily
                    }
                    Label {
                        objectName: "elementHelpDescription"
                        Layout.fillWidth: true
                        text: elementHelpDialog.elementDescription.length
                              ? elementHelpDialog.elementDescription : qsTr(
                                    "No accessible description")
                        color: Theme.mOnSurface
                        font.family: Theme.fontFamily
                        wrapMode: Text.WrapAnywhere
                        textFormat: Text.PlainText
                    }
                }
            }
            ToolbarButton {
                id: elementHelpClose
                Keys.onUpPressed: helpScroll.ScrollBar.vertical.decrease()
                Keys.onDownPressed: helpScroll.ScrollBar.vertical.increase()
                Layout.alignment: Qt.AlignRight
                onClicked: elementHelpDialog.close()
                objectName: "elementHelpClose"
                text: qsTr("Close")
            }
        }
    }
    Shortcut {
        onActivated: registry.dispatch("settingsCenter")
        sequences: window.keysFor("settingsCenter", ["Ctrl+,"])
        autoRepeat: false
        enabled: !window.anyModalOpen && !activeFileView.contextMenuShowing &&
                 !address.inputMethodComposing && !activeFileView.typeAheadComposing
    }
    BatchExtraction {
        id: batchExtraction
        onPublished: window.activeFolder.refresh()
        owner: primaryFolder
    }
    ArchiveWork {
        id: archiveWork
        service: activation
        folder: window.activeFolder
    }
    ProjectFiles {
        id: projectFiles
        onFilterRequested: filterBar.open()
        view: window.activeFileView
        onConfirmed: (capturedView, snapshot, location, rename) => {
            if (capturedView !== window.activeFileView || location !== window.activeFolder.location)
                return;
            if (rename)
                batchRenameDialogLoader.ensure().showFor(snapshot, capturedView, location);
            else
                operations.startFor(capturedView, snapshot, location);
        }
    }
    PhotoReview {
        id: photoReview
        owner: window.activeFolder
    }
    ImageActionDialog {
        id: imageActions
        owner: window.activeFolder
    }
    ClipboardDocumentDialog {
        id: clipboardDocument
        owner: window.activeFolder
        reader: fileClipboardReader.document
    }
    WindowProfileDialog {
        id: windowProfiles
        host: window
        toolbar: toolbarEditor
        contexts: contextEditor
        shortcuts: keyEditor
        editing: view.newFolderEditing || !!secondaryLoader.item?.fileView?.newFolderEditing
        readonly property bool canRestore: window.tabSessionReady && !!state
        property bool considered: false
        onCanRestoreChanged: {
            if (canRestore && !considered) {
                considered = true;
                if (!state.managed)
                    Qt.callLater(window.ensureOrthodoxLayout);
                if (window.freshWindowSession && state.managed && state.current.layout.split_on_start && !window.splitOpen &&
                    !window.secondaryCreated && !editing)
                    window.toggleSplit();
            }
        }
    }
    SettingsCenter {
        id: settingsCenter
        telemetryDisclosure: telemetryDialog.disclosure
        canEditArt: folderArtSettings.enabled
        host: window
        toolbarCustom: {
            const defaults = toolbarEditor.initial();
            const current = toolbarEditor.current;
            return !current.compact || !!current.presets?.length || ["small", "full"].some(key => {
                const layout = current[key];
                return layout.labels !== defaults[key].labels || !!layout.hidden.length ||
                       layout.order.join() !== defaults[key].order.join() ||
                       (layout.navigation && (layout.navigation.order.join() !== toolbarEditor.defaultNavigation.order.join() ||
                         !!layout.navigation.hidden.length || layout.navigation.rows !== toolbarEditor.defaultNavigation.rows ||
                         layout.navigation.percent !== toolbarEditor.defaultNavigation.percent));
            });
        }
        contextCustom: contextEditor.kinds.some(key => !!contextEditor.profile?.[key]?.length)
        commands: registry.actions
        onLaunch: code => registry.dispatch(code)
    }
    SettingsTransfer {
        id: settingsTransfer
        catalog: settingsCenter
    }
    KeyEditor {
        id: keyEditor
        dispatcher: registry
        entries: registry.actions
        // A modal popup owns its shortcuts while open. Share the configured sequences.
        readonly property bool profileCommandsEnabled: opened && !confirmingReset &&
                                                       !recording.length && hicsPreferences.ready
                                                       && !hicsPreferences.busy
        Shortcut {
            onActivated: registry.dispatch("exportShortcuts")
            sequences: exportShortcutsKey.sequences
            autoRepeat: false
            enabled: keyEditor.profileCommandsEnabled
        }
        Shortcut {
            onActivated: registry.dispatch("importShortcuts")
            sequences: importShortcutsKey.sequences
            autoRepeat: false
            enabled: keyEditor.profileCommandsEnabled
        }
        Shortcut {
            onActivated: registry.dispatch("resetShortcuts")
            sequences: resetShortcutsKey.sequences
            autoRepeat: false
            enabled: keyEditor.profileCommandsEnabled
        }
        Shortcut {
            onActivated: registry.dispatch("printShortcutSheet")
            sequences: printShortcutSheetKey.sequences
            autoRepeat: false
            enabled: keyEditor.profileCommandsEnabled
        }
        current: window.configuredKeys
    }
    Shortcut {
        onActivated: registry.dispatch("toggleTheme")
        sequences: window.keysFor("toggleTheme", ["Ctrl+Alt+K"])
        autoRepeat: false
        enabled: window.focusNavigationAllowed && hicsPreferences.ready && !hicsPreferences.busy
    }
    Shortcut {
        onActivated: registry.dispatch("toggleDensity")
        sequences: window.keysFor("toggleDensity", ["Ctrl+Alt+D"])
        autoRepeat: false
        enabled: window.focusNavigationAllowed && hicsPreferences.ready && !hicsPreferences.busy
    }
    Shortcut {
        id: exportShortcutsKey
        onActivated: registry.dispatch("exportShortcuts")
        sequences: window.keysFor("exportShortcuts", ["Ctrl+Alt+Shift+E"])
        autoRepeat: false
        enabled: window.focusNavigationAllowed && !keyEditor.visible && hicsPreferences.ready &&
                 !hicsPreferences.busy
    }
    Shortcut {
        id: importShortcutsKey
        onActivated: registry.dispatch("importShortcuts")
        sequences: window.keysFor("importShortcuts", ["Ctrl+Alt+Shift+I"])
        autoRepeat: false
        enabled: window.focusNavigationAllowed && !keyEditor.visible && hicsPreferences.ready &&
                 !hicsPreferences.busy
    }
    Shortcut {
        id: resetShortcutsKey
        onActivated: registry.dispatch("resetShortcuts")
        sequences: window.keysFor("resetShortcuts", ["Ctrl+Alt+Shift+R"])
        autoRepeat: false
        enabled: window.focusNavigationAllowed && !keyEditor.visible && hicsPreferences.ready &&
                 !hicsPreferences.busy
    }
    Shortcut {
        id: printShortcutSheetKey
        onActivated: registry.dispatch("printShortcutSheet")
        sequences: window.keysFor("printShortcutSheet", ["Ctrl+P"])
        autoRepeat: false
        enabled: window.focusNavigationAllowed && !keyEditor.visible && hicsPreferences.ready &&
                 !hicsPreferences.busy
    }
    Shortcut {
        id: clearTrashKey
        onActivated: registry.dispatch("clearTrash")
        sequences: window.keysFor("clearTrash", ["Ctrl+Shift+Delete"])
        autoRepeat: false
        enabled: !trashPanel.visible && window.focusNavigationAllowed
    }
    Shortcut {
        onActivated: registry.dispatch("createLink")
        sequences: window.keysFor("createLink", ["Ctrl+Alt+L"])
        autoRepeat: false
        enabled: window.fileShortcutScope && linkHere.available
    }
    Shortcut {
        onActivated: registry.dispatch("createTar")
        sequences: window.keysFor("createTar", ["Ctrl+Alt+A"])
        autoRepeat: false
        enabled: window.fileShortcutScope && activeFileView.selectionCount > 0 && !folder.busy &&
                 !folder.creatingDirectory && !activeFileView.typeAheadComposing &&
                 !tarDialog.running && !extraction.running && !folder.volumeReadOnly
    }
    Connections {
        function onReadyChanged() {
            if (hicsPreferences.ready)
                Qt.callLater(() => Format.checkDesktopKeys(keyEditor.sheetRows()));
        }
        function onAutoMountFailed() {
            trashErrorBanner.show(qsTr(
                                      "Could not auto-mount a removable drive. Try mounting it in Network and drives."));
        }
        target: hicsPreferences
    }
    Shortcut {
        onActivated: registry.dispatch("newFile")
        sequences: window.keysFor("view.new_file", ["Ctrl+Shift+M"])
        autoRepeat: false
        enabled: activeFileView.paneActive && activeFileView.activeFocus &&
                 !activeFileView.newFolderEditing && !activeFileView.contextMenuShowing &&
                 !window.anyModalOpen && !folder.busy && !folder.creatingDirectory &&
                 !activeFileView.typeAheadComposing && !address.inputMethodComposing
    }
    Shortcut {
        onActivated: registry.dispatch("newFolder")
        sequences: window.keysFor("view.new_folder", ["Ctrl+Shift+N", "F7"])
        autoRepeat: false
        enabled: !activeFileView.newFolderEditing && !window.anyModalOpen && !folder.busy &&
                 !folder.creatingDirectory && !activeFileView.typeAheadComposing &&
                 !address.inputMethodComposing
    }
    Shortcut {
        onActivated: registry.dispatch("places")
        sequences: window.keysFor("places", window.placesKeys)
        autoRepeat: false
        enabled: window.focusNavigationAllowed
    }
    Shortcut {
        onActivated: registry.dispatch("addBookmark")
        sequences: window.keysFor("addBookmark", ["Ctrl+D"])
        enabled: !activeFileView.newFolderEditing && !window.anyModalOpen && placesModel.ready &&
                 !placesModel.busy
    }
    Shortcut {
        onActivated: registry.dispatch("copyOther")
        sequences: window.keysFor("copyOther", [])
        autoRepeat: false
        enabled: window.focusNavigationAllowed && window.splitOpen
                 && window.activeFileView.activeFocus
    }
    Shortcut {
        onActivated: registry.dispatch("refreshThumbnails")
        sequences: window.keysFor("refreshThumbnails", ["Ctrl+Alt+R"])
        autoRepeat: false
        enabled: window.focusNavigationAllowed && activeFileView.activeFocus &&
                 !activeFileView.newFolderEditing && !activeFileView.typeAheadComposing &&
                 !activeFileView.columnsActive && !activeFileView.treeActive
    }
    Shortcut {
        onActivated: registry.dispatch("refresh")
        sequences: window.keysFor("refresh", window.refreshKeys)
        autoRepeat: false
        enabled: window.focusNavigationAllowed
    }
    CollectionDialog {
        id: collection
        onReveal: (hit, receipt) => window.revealResult(window.activeFileView, hit, receipt, true)
        onTransfer: (sources, target) => operations.startFor(window.activeFileView, sources, target)
        onArchive: sources => tarDialog.prepare(false, false, sources)
        host: window
        archiveAvailable: !tarDialog.running && !extraction.running && !window.folder.volumeReadOnly
    }
    Dialog {
        id: tabFinder
        property var recent: []
        property var results: []
        property bool waiting: false
        property string issue: ""
        function snapshotRows() {
            if (!window.visible || !window.tabSessionReady)
                return "[]";
            const rows = window.tabLocations.map((location, i) => ({
                key: String(window.trail(i).key),
                address: window.describeTab(location).address
            }));
            const right = window.splitOpen && secondaryLoader.item?.fileView.activeLocation;
            if (right)
                rows.push({key: "right", address: window.describeTab(right).address});
            return JSON.stringify(rows);
        }
        function chooseToken(token) {
            if (!window.tabsReady || !window.visible || (window.anyModalOpen && !visible))
                return false;
            const i = window.jumpLists.findIndex(log => String(log.key) === token);
            if (token === "right") {
                if (!window.splitOpen || !secondaryLoader.item)
                    return false;
            } else {
                if (i < 0 || i >= window.tabLocations.length)
                    return false;
                window.switchTab(i);
                if (window.activeTab !== i)
                    return false;
            }
            if (visible)
                close();
            if (window.visibility === Window.Minimized)
                window.showNormal();
            window.requestActivate();
            Qt.callLater(token === "right" ? window.focusSecondary : window.focusPrimary);
            return true;
        }
        function updateRows(owner, payload) {
            const rows = results.filter(row => row.owner !== owner);
            //: %1 is the process number identifying the window.
            const label = owner ? qsTr("Window %1").arg(owner.split(".p").pop()) : qsTr("This window");
            let entries;
            try {
                entries = JSON.parse(payload || "[]");
            } catch (error) {
                return;
            }
            if (!Array.isArray(entries))
                return;
            for (const item of entries) {
                if (!item || typeof item.address !== "string" || typeof item.key !== "string"
                        || !/^(right|[0-9]{1,10})$/.test(item.key))
                    continue;
                const side = item.key === "right" ? qsTr("Secondary pane") : qsTr("Primary pane");
                let path = item.address.replace(/^file:\/\//, "");
                try {
                    path = decodeURI(path);
                } catch (error) {
                    // Preserve invalid UTF-8 bytes as URI escapes.
                }
                //: %1 identifies the window and %2 the pane.
                rows.push({owner, key: item.key, path: Format.displayPath(path),
                              search: path.toLocaleLowerCase(),
                              detail: Format.pair(qsTr("%1 · %2"), label, side)});
            }
            results = rows;
        }
        function selectRow(row) {
            if (!row || waiting)
                return;
            if (row.visit !== undefined) {
                close();
                visitFinder.run(row.visit, false);
                return;
            }
            if (row.owner) {
                waiting = true;
                Format.selectWindowTab(row.owner, row.key);
            } else if (!chooseToken(row.key))
                refresh();
        }
        function refresh() {
            results = [];
            updateRows("", snapshotRows());
            Format.scanWindows(true);
        }
        onOpened: {
            waiting = false;
            issue = "";
            query.clear();
            visitFinder.capture();
            const side = window.secondaryActive ? qsTr("Secondary pane") : qsTr("Primary pane");
            recent = visitFinder.addresses.filter(row => row.index !== visitFinder.visits.at)
                .reverse().map(row => ({visit: row.index, path: row.path, search: row.key, detail: side}));
            refresh();
            query.forceActiveFocus();
        }
        onClosed: {
            Format.scanWindows(false);
            finderPaste.invalidateScope();
            recent = [];
            results = [];
        }
        objectName: "tabFinder"
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(Theme.space2XL * 21, (parent?.width ?? 640) - Theme.spaceXL)
        height: Math.min(Theme.space2XL * 17, (parent?.height ?? 480) - Theme.spaceXL)
        padding: Theme.spaceL
        modal: true
        focus: true
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
        background: Rectangle {
            color: Theme.surfaceContainerHigh
            radius: Theme.radiusLarge
            border.color: Theme.outline
            border.width: 1
        }
        contentItem: ColumnLayout {
            spacing: Theme.spaceS
            RowLayout {
                TextField {
                    id: query
                    QueryTools { editor: query; scopeFocused: tabFinder.activeFocus; pastePolicy: finderPaste }
                    onAccepted: tabFinder.selectRow(matches.model[matches.currentIndex])
                    Keys.onDownPressed: matches.incrementCurrentIndex()
                    Keys.onUpPressed: matches.decrementCurrentIndex()
                    objectName: "tabFinderQuery"
                    Layout.fillWidth: true
                    implicitHeight: Math.max(Theme.touchTargetSize, Theme.scaled(40))
                    maximumLength: 4096
                    placeholderText: qsTr("Find tabs and windows")
                    Accessible.name: placeholderText
                    color: Theme.mOnSurface
                    placeholderTextColor: Theme.mOnSurfaceVariant
                    font.family: Theme.fontFamily
                    font.pointSize: Theme.bodySmallPointSize
                    padding: Theme.spaceS
                    selectByMouse: true
                    selectionColor: Theme.primaryContainer
                    selectedTextColor: Theme.mOnPrimaryContainer
                    background: Rectangle {
                        color: Theme.surfaceContainer
                        radius: Theme.radiusSmall
                        border.width: query.activeFocus ? Theme.focusStrokeWidth : 1
                        border.color: query.activeFocus ? Theme.focusRingColor : Theme.outline
                    }
                    ContextMenu.menu: TextPasteMenu {
                        editor: query
                        policy: finderPaste
                    }
                }
                ToolbarButton {
                    onClicked: tabFinder.close()
                    symbol: "close"
                    text: qsTr("Close")
                }
            }
            Label {
                Layout.fillWidth: true
                visible: text.length > 0
                text: tabFinder.issue || (!matches.count ? qsTr("No matching tabs or locations") : "")
                color: Theme.mOnSurface
                wrapMode: Text.Wrap
            }
            ListView {
                id: matches
                objectName: "tabFinderMatches"
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                model: {
                    const needle = query.text.trim().toLocaleLowerCase();
                    const filter = row => row.search.includes(needle);
                    const opened = tabFinder.results.filter(filter);
                    const recent = tabFinder.recent.filter(filter);
                    if (opened.length)
                        opened[0] = Object.assign({}, opened[0], {heading: qsTr("Open tabs")});
                    if (recent.length)
                        recent[0] = Object.assign({}, recent[0], {heading: qsTr("Recent locations")});
                    return opened.concat(recent);
                }
                ScrollBar.vertical: ScrollBar {}
                delegate: ItemDelegate {
                    id: matchRow
                    required property var modelData
                    required property int index
                    onClicked: tabFinder.selectRow(modelData)
                    width: matches.width
                    implicitHeight: Math.max(Theme.touchTargetSize, implicitContentHeight + Theme.spaceM)
                    padding: Theme.spaceS
                    Accessible.name: Format.pair(qsTr("%1: %2"), modelData.detail, modelData.path)
                    contentItem: Column {
                        Label {
                            width: parent.width
                            visible: text.length > 0
                            text: matchRow.modelData.heading ?? ""
                            font.bold: true
                            color: Theme.primary
                            wrapMode: Text.Wrap
                        }
                        Label {
                            width: parent.width
                            text: matchRow.modelData.path
                            textFormat: Text.PlainText
                            wrapMode: Text.WrapAnywhere
                            color: Theme.mOnSurface
                            font.family: Theme.fontFamily
                            font.pixelSize: Theme.fontNormal
                        }
                        Label {
                            width: parent.width
                            text: matchRow.modelData.detail
                            textFormat: Text.PlainText
                            elide: Text.ElideRight
                            color: Theme.mOnSurfaceVariant
                            font.family: Theme.fontFamily
                            font.pointSize: Theme.bodySmallPointSize
                        }
                    }
                    background: Rectangle {
                        radius: Theme.radiusSmall
                        color: matchRow.index === matches.currentIndex ? Theme.primaryContainer : Theme.surfaceContainer
                        border.width: matchRow.activeFocus || matchRow.hovered ? Theme.focusStrokeWidth : 0
                        border.color: Theme.focusRingColor
                    }
                }
            }
        }
        FilenamePastePolicy {
            id: finderPaste
            target: query
            plainText: true
        }
        Connections {
            function onWindowRows(owner, rows) {
                if (tabFinder.visible)
                    tabFinder.updateRows(owner, rows);
            }
            function onSelectionResult(accepted) {
                if (!tabFinder.waiting)
                    return;
                tabFinder.waiting = false;
                if (accepted)
                    tabFinder.close();
                else {
                    tabFinder.issue = qsTr("Tab unavailable. Try again.");
                    tabFinder.refresh();
                }
            }
            target: Format
        }
    }
    WorkspaceDialog {
        id: workspacePicker
        property var pending: null
        function tabViews() {
            return tabLocations.map((_, i) => {
                if (i === activeTab)
                    return [view.mode, Theme.tabZoomCodes[view.zoomLevel]];
                const layout = jumpLists[i]?.layout;
                return layout ? [layout.mode, Theme.tabZoomCodes[layout.zoom]] : null;
            });
        }
        function applyRight() {
            const saved = pending;
            pending = null;
            const right = secondaryLoader.item?.fileView;
            if (!saved || !right || !window.splitOpen)
                return;
            const model = right.directoryModel;
            if (model.canonicalLocation(model.location) !== saved.split || model.error.length)
                return;
            right.appliedLocation = model.location;
            right.mode = saved.right[0];
            right.zoomLevel = Theme.tabZoomCodes.indexOf(saved.right[1]);
            if (saved.secondary && !window.anyModalOpen)
                right.forceActiveFocus();
        }
        model: primaryFolder
        bridge: shellBridge
        snapshot: () => {
            const right = window.splitOpen ? secondaryLoader.item?.fileView : null;
            if (primaryFolder.busy || primaryFolder.error.length || window.previewReturnTab >= 0 ||
                    (window.splitOpen && (!right || right.activeDirectoryModel.busy ||
                                         right.activeDirectoryModel.error.length)))
                return "";
            return JSON.stringify({
                active: window.activeTab,
                paths: window.tabLocations,
                views: workspacePicker.tabViews(),
                policies: tabMenu.policies(),
                split: right ? right.activeLocation : "",
                secondary: !!right && window.secondaryActive,
                right: right ? [right.mode, Theme.tabZoomCodes[right.zoomLevel]] : null,
                percent: panelDivider.percent
            });
        }
    }
}
