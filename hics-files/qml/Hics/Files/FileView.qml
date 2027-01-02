pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Window
import Hics.Files 1.0
import Hics.Native
import Hics.Motion 1.0 as HM
import "ContextLayout.js" as Layouts

FocusScope {
    id: root
    required property var directoryModel
    property int hoverEpoch: 0
    property Item hoverPreviewOwner: null
    property string lastPlainClick: ""
    property double lastPlainTime: 0
    property real paneFrameRadius: 0
    // Each pane owns its delivery queue. A reused delegate cancels its staged
    // texture before requesting another, so a late frame cannot revive it.
    // Qt disconnects destroyed receivers. Never retain a JS wrapper of a
    // pooled QObject across frames, even if it still compares truthy.
    property bool imagesPending: false
    readonly property int gridPixels: compactGrid ? iconSize : Theme.scaled(Theme.gridIcons[zoomLevel])
    readonly property bool tallCaption: !compactGrid && zoomLevel >= 4
    readonly property bool columnsActive: mode === "columns"
    readonly property var activeDirectoryModel: columnsActive && loader.item ? (
                                                                                   loader.item.activeDirectoryModel
                                                                                   || directoryModel) :
                                                                               directoryModel
    readonly property string activeLocation: columnsActive && loader.item
                                             && typeof loader.item.activeLocation === "string"
                                             ? loader.item.activeLocation : directoryModel.location
    // Cached Columns models each represent one immutable location. Their private
    // FolderModel history must never repurpose a model under a different cache key.
    property var columnsHistory: []
    property int columnsHistoryIndex: -1
    readonly property bool canNavigateBack: columnsActive ? columnsHistoryIndex > 0 :
                                                            directoryModel.canBack
    readonly property bool canNavigateForward: columnsActive ? columnsHistoryIndex >= 0
                                                               && columnsHistoryIndex + 1
                                                               < columnsHistory.length :
                                                               directoryModel.canForward
    property int watchActivity: 0
    readonly property var readyColumnsItem: columnsActive && loader.status === Loader.Ready
                                            && loader.item instanceof ColumnsView ? loader.item :
                                                                                    null
    readonly property int retainedSelectionCount: directoryModel.retainedSelectionCount
    property string representationCursorUri: ""
    property string representationLeadAtStage: ""
    readonly property int offProjectionSelectionCount: Math.max(0, retainedSelectionCount
                                                                - selectionCount)

    /// Whether a context menu is logically open. `visible` stays true while the close
    // transition plays, so a caller deciding whether to take focus must ask `opened`.
    readonly property bool contextMenuVisible: !!headerMenu.item?.opened || !!hoverMenuLoader.item?.opened || !!entryMenu.item
                                               ?.opened || !!treeMenu.item?.opened || !
                                               !backgroundMenu.item?.opened
    // Pointer handlers below a popup must remain inert through enter and exit,
    // before `opened` becomes true and after it becomes false.
    readonly property bool contextMenuShowing: !!headerMenu.item?.visible || !!hoverMenuLoader.item?.visible || !!entryMenu.item
                                               ?.visible || !!treeMenu.item?.visible || !
                                               !backgroundMenu.item?.visible
    property bool newFolderEditing: false
    property bool newFileMode: false
    property string templateKey: ""
    property string groupingSnapshot: ""
    readonly property bool canGroupSelection: localTemplateTarget && !treeActive && selectionCount
                                              > 0 && !activeDirectoryModel.busy &&
                                              !activeDirectoryModel.trashing &&
                                              !activeDirectoryModel.creatingDirectory &&
                                              !activeDirectoryModel.volumeReadOnly &&
                                              !newFolderEditing
    // Shortcuts bypass menus. Always check the owning pane or column.
    readonly property bool writableLocation: !!activeDirectoryModel &&
                                             !activeDirectoryModel.volumeReadOnly
    readonly property bool localTemplateTarget: !!activeDirectoryModel
                                                && activeDirectoryModel.localDestination(
                                                    activeLocation).startsWith(
                                                    activeDirectoryModel.rootLocation())
    property bool renamingEntry: false
    property string renameTargetUri: ""
    property string entryEditSourceSnapshot: ""
    readonly property string inlineRenameUri: newFolderEditing && creationEditor.anchored
                                              ? renameTargetUri : ""
    property var entryEditOwner: null
    property int entryEditGeneration: 0
    // The editor belongs to the pane, never to a recycled delegate. Only placement
    // follows the live name slot; losing that slot preserves the field and IME draft.
    readonly property var renameViewport: {
        if (!loader.item)
            return null;
        // An explicit null means this projection is still creating its viewport.
        // Falling back to its root would mistake a FocusScope for a Flickable.
        if (loader.item.renameViewport !== undefined)
            return loader.item.renameViewport;
        return loader.item.viewport !== undefined ? loader.item.viewport : loader.item;
    }
    readonly property rect renameActionRect: {
        if (!galleryActive || !loader.item || !loader.item.renameActionSlot
                || renameTargetRect.width <= 0)
            return Qt.rect(0, 0, 0, 0);
        const slot = loader.item.renameActionSlot;
        const name = renameNameSlot(renameTargetUri);
        if (!name)
            return Qt.rect(0, 0, 0, 0);
        const point = slot.mapToItem(root, 0, 0);
        const fieldHeight = creationEditor.fieldHeight;
        const fieldTop = renameTargetRect.y + (renameTargetRect.height - fieldHeight) / 2;
        const fieldBottom = fieldTop + fieldHeight;
        // The pane-owned editor does not inherit the ribbon's clip. Intersect
        // the actual ancestor clips before admitting either editing surface.
        let left = 0, top = loader.y, right = root.width, bottom = root.height;
        for (const item of [slot, name]) {
            let ancestor = item;
            while (ancestor && ancestor !== root) {
                ancestor.x;
                ancestor.y;
                ancestor.width;
                ancestor.height;
                if (ancestor.clip) {
                    const clip = ancestor.mapToItem(root, 0, 0);
                    if (item === name) {
                        if (renameTargetRect.x < clip.x || renameTargetRect.x + name.width > clip.x
                                + ancestor.width || fieldTop < clip.y || fieldBottom > clip.y
                                + ancestor.height)
                            return Qt.rect(0, 0, 0, 0);
                    } else {
                        left = Math.max(left, clip.x);
                        top = Math.max(top, clip.y);
                        right = Math.min(right, clip.x + ancestor.width);
                        bottom = Math.min(bottom, clip.y + ancestor.height);
                    }
                }
                ancestor = ancestor.parent;
            }
        }
        if (renameTargetRect.x < left || renameTargetRect.x + name.width > right || fieldTop < top
                || fieldBottom > bottom)
            return Qt.rect(0, 0, 0, 0);
        if (point.x >= left && point.x + slot.width <= right && point.y >= top && point.y
                + slot.height <= fieldTop)
            return Qt.rect(point.x, point.y, slot.width, slot.height);
        // A short viewport can fit the field and controls while clipping the
        // normal toolbar. Reuse only this card's icon area, never its neighbours.
        const entry = renameTargetEntryRect;
        const actionLeft = Math.max(left, entry.x);
        const actionRight = Math.min(right, entry.x + entry.width);
        const actionTop = fieldTop - Theme.small - creationEditor.actionBlockHeight;
        if (actionTop < top || actionRight - actionLeft < creationEditor.actionBlockWidth)
            return Qt.rect(0, 0, 0, 0);
        return Qt.rect(actionLeft, actionTop, actionRight - actionLeft,
                       creationEditor.actionBlockHeight);
    }
    readonly property rect renameTargetRect: {
        if (!renamingEntry)
            return Qt.rect(0, 0, 0, 0);
        const slot = renameNameSlot(renameTargetUri);
        if (!slot)
            return Qt.rect(0, 0, 0, 0);
        const point = slot.mapToItem(root, 0, 0);
        // mapToItem itself is not observable. Read the geometry of every ancestor,
        // including nested Flickable content items and the Columns reveal transform.
        let ancestor = slot;
        while (ancestor && ancestor !== root) {
            ancestor.x;
            ancestor.y;
            ancestor.width;
            ancestor.height;
            if (ancestor.revealOffset !== undefined)
                ancestor.revealOffset;
            if (ancestor.clip) {
                const clipPoint = ancestor.mapToItem(root, 0, 0);
                if (point.x < clipPoint.x || point.x + slot.width > clipPoint.x + ancestor.width
                        || point.y < clipPoint.y || point.y + slot.height > clipPoint.y
                        + ancestor.height)
                    return Qt.rect(0, 0, 0, 0);
            }
            ancestor = ancestor.parent;
        }
        return Qt.rect(point.x, point.y, slot.width, slot.height);
    }
    readonly property rect renameTargetEntryRect: {
        // The admitted name slot belongs to this exact live delegate, not its index
        // after a refresh. The full card also reserves its icon and metadata.
        renameTargetRect;
        let entry = renameNameSlot(renameTargetUri);
        while (entry && entry !== root && entry.renameAnchorUri !== renameTargetUri)
            entry = entry.parent;
        if (!entry || entry === root || renameTargetRect.width <= 0)
            return Qt.rect(0, 0, 0, 0);
        entry.x;
        entry.y;
        entry.width;
        entry.height;
        const point = entry.mapToItem(root, 0, 0);
        return Qt.rect(point.x, point.y, entry.width, entry.height);
    }
    property bool externalModalOpen: false
    // Keep the receiver live to explain a read-only target before release.
    property bool dropAvailable: !!activeDirectoryModel
    property bool pasteReadPending: false
    property var contextCommands: ({})
    property var menuProfile: null
    readonly property ContextProjection contextProjection: ContextProjection {
        profile: root.menuProfile
    }
    property bool pasteEnabled: true
    // Capture the next entry before the mutation can move the edited row in
    // sort order. Receipts bind URI and identity; row indices are never retained.
    property var renameAdvance: null
    // Completion may return focus only while the admitted input still owns it.
    // Capture mkdir here too: it shares the model busy/completion signal below.
    property real entryCompletionInputRevision: -1
    property real externalInputRevision: 0
    property bool paneActive: true
    property var outsideRenamePress: null
    property var outsideRenameAttempt: null
    property var pendingSearchHit: null
    /// Remembered column widths for this folder (REQ-VIEW-031): [name, size, modified,
    /// type]. A zero means "use the default". The header writes it and the rows read it.
    property var columnWidths: [0, 0, 0, 0]
    // The header and every delegate must resolve a missing column override identically.
    // Give surplus space to Name in detailsNameWidth. Shrink the default
    // Type column only when Name has reached its readable minimum.
    readonly property bool compactColumns: width < Theme.scaled(660)
    readonly property int nameColumnWidth: columnWidths[0] > 0 ? columnWidths[0] : (compactColumns
                                                                                    ? 144 : 156)
    property bool splitPane: false
    readonly property bool adaptiveTable: splitPane && mode === "list" && !providerActive
                                          && !fullTable.checked
    readonly property int sizePreferred: columnWidths[1] || (compactColumns ? 72 : 90)
    readonly property int modifiedPreferred: columnWidths[2] || (compactColumns ? 108 : 140)
    readonly property real splitBase: rowIconWidth + columnGap + 2 * Theme.rowInset + Theme.scaled(16)
    readonly property real availableColumns: width - splitBase - Math.max(Theme.scaled(176),
                                                headingWidth(qsTranslate("ListHeader", "Name")))
    readonly property real sizeBudget: Math.max(sizePreferred, headingWidth(qsTranslate("ListHeader", "Size")),
                                                headingWidth(qsTranslate("ListHeader", "On disk")))
    readonly property real dateBudget: Math.max(modifiedPreferred, headingWidth(qsTranslate("ListHeader", "Modified")))
    readonly property real typeBudget: Math.max(columnWidths[3] || Theme.scaled(110),
                                                headingWidth(qsTranslate("ListHeader", "Type")))
    readonly property real throughSize: sizeBudget + columnGap
    readonly property real throughDate: throughSize + resizeGap + dateBudget
    readonly property real throughType: throughDate + columnGap + typeBudget
    readonly property real extraRoom: availableColumns - throughType
    readonly property int propertyPreferred: propertyId ? Theme.scaled(propertyNumeric ? 128 : 195) : 0
    readonly property real afterProperty: extraRoom - (propertyWidth ? propertyWidth + columnGap : 0)
    readonly property real afterOwner: afterProperty - (ownerWidth ? ownerWidth + columnGap : 0)
    readonly property int sizeColumnWidth: !adaptiveTable ? sizePreferred : availableColumns >= throughSize ? sizeBudget : 0
    readonly property int modifiedColumnWidth: !adaptiveTable ? modifiedPreferred : availableColumns >= throughDate ? dateBudget : 0
    readonly property real splitFixed: splitBase + (typeColumnWidth ? throughType
                                              : modifiedColumnWidth ? throughDate : sizeColumnWidth ? throughSize : 0)
                                       + extraRoom - afterOwner + (targetWidth ? targetWidth + columnGap : 0)
    readonly property int typeColumnWidth: adaptiveTable ? (availableColumns >= throughType ? typeBudget : 0) : columnWidths[3] > 0 ? columnWidths[3] : Math.max(
                                                                     Theme.scaled(64), Math.min(150,
                                                                                                Math.floor(
                                                                                                    width - otherColumnsWidth
                                                                                                    - nameColumnWidth)))
    /// Gap between the columns of the header and of every row.
    readonly property int columnGap: Theme.rowInset
    readonly property int resizeGap: Math.max(columnGap, Theme.touchTargetSize)
    /// Bumped by the model when the folder's stored widths should be re-read.
    property int reloadTick: 0
    /// The active view mode (REQ-VIEW-040, spec §14: Ctrl+1 icons, Ctrl+2 details,
    /// Ctrl+4 tree). A single mode value rather than a flag per view: with a flag per view
    /// two of them can be true at once and the loader has to pick arbitrarily.
    property string mode: "list"
    readonly property var provider: directoryModel ? JSON.parse(directoryModel.viewProviderJson()
                                                                || "null") : null
    property bool useProvider: false
    readonly property bool providerActive: useProvider && mode === "list" && !!provider
    readonly property int providerWidth: Theme.scaled(144)
    readonly property var providerColumns: providerActive ? provider.columns : []
    /// Whether the icon grid is the active component; the loader follows this.
    property bool compactRequested: false
    readonly property bool compactGrid: compactRequested && icons
    readonly property int compactRowsPerColumn: Math.max(1, Math.floor(
        (loader.item?.viewport?.height ?? height) / cellHeight))
    readonly property bool iconsActive: mode === "icons"
    /// Whether the tree is the active component.
    readonly property bool treeActive: mode === "tree"
    readonly property bool galleryActive: mode === "gallery"
    /// Whether the icon grid is showing; kept for the existing call sites.
    readonly property bool icons: mode === "icons"
    // REQ-A11Y-011/008: the view publishes itself as a container with a role and a name
    // that tells the user *what* is shown (spec 21 §3.2), never as a bare list of rows.
    // Details (every column and every row) is a Table, the icon grid a List, and the tree
    // also a List: calling the grid a Table would make a screen reader announce columns
    // that do not exist. Qt keeps the container role when the role is set on an ancestor
    // of the delegates, so this element can stay a plain Item.
    readonly property bool accessibilityTable: accessibilityContainerRole === "table"
    readonly property string accessibilityContainerRole: {
        if (mode === "list")
            return "table";
        if (mode === "tree")
            return "list";
        return "list";
    }
    /// Name of the view for assistive technology: the folder being shown (spec 21 §3.2
    /// «Содержимое папки <имя>»). The folder name comes from the model, translated here.
    readonly property string accessibilityFolderName: activeLocation && directoryModel
                                                      ? directoryModel.folderLabel(activeLocation) :
                                                        ""
    readonly property string accessibilityName: accessibilityFolderName.length ?
                                                    //: %1 is a folder or file location. Preserve its spelling.
                                                    qsTr("Contents of folder %1").arg(
                                                        Format.displayName(
                                                            accessibilityFolderName)) : qsTr(
                                                        "Folder contents")
    /// Description for assistive technology (spec 21 §3.2 and REQ-A11Y-018): how many
    /// entries are visible and by which field the view is sorted, so the state of the
    /// view is announced once with the folder instead of on every move.
    readonly property string accessibilityDescription: {
        const count = entryCount;
        const sortField = activeDirectoryModel && activeDirectoryModel.sortField !== undefined
              ? activeDirectoryModel.sortField : 0;
        const field = sortField === 3 ? qsTr("on disk") : sortField === 1 ? qsTr("size") :
                                                                            sortField === 2 ? qsTr(
                                                                                                  "modified") :
                                                                                              qsTr("name");
        //: The numerus argument counts entries in this operation or view. Use the plural forms of the target language.
        const entries = qsTr("%n entries", "", count);
        //: %1 describes the folder contents and %2 the current sort order.
        return qsTr("%1, sorted by %2").arg(entries).arg(field);
    }
    readonly property string zoomFolder: activeLocation.length ? directoryModel.canonicalLocation(
                                                                     activeLocation) : ""
    property int zoomLevel: Theme.defaultZoom
    readonly property int iconSize: Theme.iconSizes[zoomLevel]
    property int viewPurpose: 0
    readonly property bool compactProfile: mode === "list" && (viewPurpose === 2 || viewPurpose === 3)
                                           && !(hicsPreferences.explicitViewPolicy & 1)
    readonly property int listThumbnailSize: {
        if (mode !== "list") return 0;
        const size = (hicsPreferences.explicitViewPolicy & 2) ? hicsPreferences.listThumbnailSize
                                                             : [0, 64, 32, 0, 48][viewPurpose];
        return size > 0 ? Theme.scaled(Math.round(size * iconSize / 32)) : 0;
    }
    readonly property int rowHeight: Math.max(Theme.inputMinimum, listThumbnailSize + Theme.rowIconInset,
                                               Theme.fontNormal + Theme.spaceS,
                                               compactProfile ? Theme.scaled(28) : Theme.fileHeight,
                                               zoomLevel > Theme.defaultZoom ? Theme.scaled(iconSize) : 0)
    readonly property int listGlyphSize: Math.min(Theme.scaled(Math.round(iconSize * 0.75)), rowHeight - Theme.rowIconInset)
    readonly property int rowIconWidth: Math.max(listThumbnailSize, Math.ceil(rowIconMetrics.advanceWidth))
    // Preserve every requested column on narrow panes; only the viewport shrinks.
    property string propertyId: ""
    readonly property var propertyLabels: ({
                                               "tags": qsTr("Tags"),
                                               "rating": qsTr("Rating"),
                                               "xdg-rating": qsTr("XDG rating"),
                                               "comment": qsTr("Comment"),
                                               "xdg-comment": qsTr("XDG comment"),
                                               "color": qsTr("Color"),
                                               "opened": qsTr("Open count"),
                                               "resolution": qsTr("Resolution"),
                                               "uid": qsTr("User ID"),
                                               "gid": qsTr("Group ID"),
                                               "mode": qsTr("Mode"),
                                               "inode": qsTr("Inode"),
                                               "links": qsTr("Hard links")
                                           })
    readonly property string propertyHeading: propertyLabels[propertyId] || propertyId.replace(
                                                  /^field:/, "")
    readonly property bool propertyNumeric: !!propertyId && !!activeDirectoryModel
                                            && activeDirectoryModel.propertyClass(propertyId) === 1
    readonly property int propertyWidth: !adaptiveTable || extraRoom >= propertyPreferred + columnGap ? propertyPreferred : 0
    property int detailMask: 0
    readonly property bool showOwners: (detailMask & 1) !== 0
    readonly property bool showTargets: (detailMask & 2) !== 0
    property int detailRevision: 0
    readonly property int ownerWidth: showOwners && (!adaptiveTable || afterProperty >= 156 + columnGap) ? 156 : 0
    readonly property int targetWidth: showTargets && (!adaptiveTable || afterOwner >= 260 + columnGap) ? 260 : 0
    readonly property real fixedColumnsWidth: adaptiveTable ? splitFixed : providerActive ? rowIconWidth + columnGap + 2
                                                               * Theme.rowInset + (
                                                                   providerColumns.length - 1) * (
                                                                   providerWidth + columnGap) :
                                                               otherColumnsWidth + typeColumnWidth
    readonly property real otherColumnsWidth: sizeColumnWidth + modifiedColumnWidth + propertyWidth
                                              + (propertyWidth ? columnGap : 0) + ownerWidth
                                              + targetWidth + (showOwners ? columnGap : 0) + (
                                                  showTargets ? columnGap : 0) + rowIconWidth + 3
                                              * columnGap + resizeGap + 2 * Theme.rowInset
    // Distribute the extra space once. Independent RowLayouts can otherwise
    // allocate different slack to a label and its header while resizing.
    readonly property real detailsNameWidth: adaptiveTable ? Math.max(0, Math.floor(width - splitFixed)) : !providerActive && columnWidths[0] > 0
                                             ? nameColumnWidth : Math.max(nameColumnWidth, Math.floor(width
                                                                                  - fixedColumnsWidth))
    readonly property real detailsContentWidth: Math.max(width, detailsNameWidth + fixedColumnsWidth)
    property real wheelRemainder: 0
    property int zoomGeneration: 0
    readonly property string typeAheadText: typeInput.text
    readonly property bool typeAheadComposing: typeInput.inputMethodComposing
    readonly property bool typeAheadActivationReady: !typeInput.text.length || (
                                                         !activeDirectoryModel.typeAheadSearching
                                                         && activeDirectoryModel.typeAheadMatch.length
                                                         > 0 && !activeDirectoryModel.typeAheadError.length)
    readonly property string typeAheadStatus: typeInput.inputMethodComposing ?
                                                  //: %1 and %2 are adjacent input fragments. Keep them together.
                                                  qsTr("Input: \"%1%2\"").arg(typeInput.text).arg(
                                                      typeInput.preeditText) :
                                                  //: %1 is the typed prefix and %2 the matching entry.
                                                  typeInput.text.length ? qsTr(
                                                                              "Prefix: \"%1\" → %2").arg(
                                                                              typeInput.text).arg(
                                                                              activeDirectoryModel.typeAheadError
                                                                              || activeDirectoryModel.typeAheadMatch
                                                                              || (activeDirectoryModel.typeAheadSearching
                                                                                  ? qsTr("Search…") :
                                                                                    qsTr("No matches"))) :
                                                                          ""
    property int previousPrefixLength: 0
    property bool typeAheadReverse: false
    property bool typeAheadIncludeCurrent: false
    property bool vimCommandRequested: false
    readonly property bool vimRecording: !!root.Window.window?.vimMode && bandAvailable
    property string vimRepeatAction: ""
    property bool vimTrashPending: false
    property int vimBlockStart: -1
    property string vimBlockRevision: ""
    // Session-local receipts, never row numbers. Keep the opaque snapshot intact.
    property var vimMarks: ({})
    signal otherPaneRequested(string uri)
    signal shareRequested(int row)
    signal refreshVisibleThumbnails
    // A background retry may confirm the same match after the user scrolled.
    // Only a new match or explicit navigation should reveal the cursor again.
    property string refreshMatchIdentity: ""
    // Budget the whole column, including the sort mark and the resize handle.
    function headingWidth(title: string): int {
        return Math.ceil(headingMetrics.advanceWidth(title)) + Theme.scaled(32);
    }
    function clearTypeAhead() {
        refreshMatchIdentity = "";
        prefixTimer.stop();
        typeInput.text = "";
        previousPrefixLength = 0;
        activeDirectoryModel.clearTypeAhead();
    }
    function searchPrefix(includeCurrent, restartExpiry = true, reverse = false) {
        if (!activeFocus || newFolderEditing || typeInput.inputMethodComposing
                || activeDirectoryModel.busy || activeDirectoryModel.sorting)
            return;
        if (!typeInput.text.length) {
            clearTypeAhead();
            return;
        }
        if (restartExpiry)
            prefixTimer.restart();
        refreshMatchIdentity = !restartExpiry && currentIndex >= 0
                ? activeDirectoryModel.rowIdentity(currentIndex) : "";
        typeAheadReverse = reverse;
        typeAheadIncludeCurrent = includeCurrent;
        activeDirectoryModel.findTypeAhead(typeInput.text, currentIndex, reverse, includeCurrent);
    }
    function disarmVimTrash() {
        vimTrashPending = false;
        if (vimRepeatAction === "trash")
            vimRepeatAction = "";
    }
    // Permanent deletion shares the model's progress signals with trash.
    // Only arm a repeat for a trash operation admitted through this view.
    function submitTrash(owner) {
        owner.trashSelection();
        if (vimRecording && owner === directoryModel && owner.trashing)
            vimTrashPending = true;
    }
    function submitVimName(code, name) {
        if (!newFolderEditing || entryEditOwner !== activeDirectoryModel
                || creationEditor.inputMethodComposing || !creationEditor.nameOwnsFocus
                || renamingEntry !== (code === "rename") || newFileMode !== (code === "newFile"))
            return;
        creationEditor.text = name;
        if (creationEditor.text === name)
            creationEditor.submit();
    }
    function setMark(letter) {
        const model = activeDirectoryModel;
        const snapshot = model.rowSourceSnapshot(cursorRow);
        if (snapshot && model.rowForSourceSnapshot(snapshot) === cursorRow)
            vimMarks[letter] = {
                parentUri: model.canonicalLocation(model.location),
                snapshot: snapshot
            };
    }
    function gotoMark(letter) {
        const mark = vimMarks[letter];
        const model = activeDirectoryModel;
        if (!mark || model.busy || switching)
            return;
        vimBlockStart = -1;
        vimRange = false;
        keyboardSetRevision = null;
        if (model.canonicalLocation(model.location) === mark.parentUri) {
            if (model.listingFailure)
                return;
            const row = model.rowForSourceSnapshot(mark.snapshot);
            if (row === -1) {
                pendingReturn = null;
                pendingSearchHit = {
                    owner: model,
                    hit: mark,
                    input: externalInputRevision
                };
                Qt.callLater(finishSearchHit);
            } else if (row >= 0) {
                if (currentIndex < 0)
                    currentIndex = row;
                moveCursor(row, Qt.NoModifier);
            }
        } else {
            revealSearchHit(mark);
        }
    }
    function selectVimBlock(target) {
        const model = activeDirectoryModel;
        const anchor = vimBlockStart;
        if (anchor < 0 || anchor >= model.count || model.busy || model.refreshing || model.sorting
                || switching || !bandAvailable) {
            vimBlockStart = -1;
            return;
        }
        const end = Math.max(0, Math.min(model.count - 1, target));
        const first = Math.floor(Math.min(anchor, end) / columns);
        const last = Math.floor(Math.max(anchor, end) / columns);
        const left = Math.min(anchor % columns, end % columns);
        const right = Math.max(anchor % columns, end % columns);
        const rows = [];
        for (let y = first; y <= last; ++y) {
            for (let x = left; x <= right && y * columns + x < model.count; ++x)
                rows.push(y * columns + x);
        }
        if (!model.beginSelectionPreview(false)) {
            vimBlockStart = -1;
            return;
        }
        model.previewRows(JSON.stringify(rows));
        model.finishSelectionPreview(true);
        currentIndex = end;
        model.moveSelectionCursor(end);
        vimBlockRevision = model.selectionRevision;
        if (loader.item)
            loader.item.positionViewAtIndex(end, ListView.Contain);
    }
    onVimRecordingChanged: {
        vimRepeatAction = "";
        vimTrashPending = false;
    }
    onColumnsChanged: vimBlockStart = -1
    FontMetrics {
        id: headingMetrics
        font.pixelSize: Theme.fontNormal
    }
    Timer {
        id: prefixTimer
        onTriggered: root.clearTypeAhead()
        objectName: "typeAheadExpiry"
        interval: 1000
    }
    // REQ-A11Y-012: the type-ahead input is an implementation detail, not something a
    // screen reader should announce. `Accessible.ignored` on the TextInput itself has no
    // effect (Qt only reads the attached property from the item that owns a Control or a
    // stacked `Accessible` group), so the input lives inside an element that *is* ignored
    // by accessibility; children of an ignored element are not in the tree either.
    Item {
        id: typeAheadInputHost
        objectName: "typeAheadHost"
        width: 1
        height: 1
        Accessible.ignored: true
        Keys.forwardTo: [typeInput]
        TextInput {
            id: typeInput
            // Qt can dispatch a window shortcut before a preceding editor key
            // reaches KeyPress on Wayland. Keep address focus in the same queue
            // as Ctrl+C/X so the selected address cannot replace the file list.
            Keys.onShortcutOverride: event => {
                if (root.addressGesture(event))
                    event.accepted = true;
            }
            Keys.onPressed: event => {
                // Commands are forwarded first; never let this internal input own clipboard/undo shortcuts.
                if (!inputMethodComposing && (event.modifiers & (Qt.ControlModifier
                                                                 | Qt.AltModifier
                                                                 | Qt.MetaModifier)))
                    event.accepted = true;
            }
            onTextEdited: {
                if (root.activeDirectoryModel.busy || root.activeDirectoryModel.sorting) {
                    root.clearTypeAhead();
                    return;
                }
                const editing = text.length < root.previousPrefixLength;
                root.previousPrefixLength = text.length;
                root.searchPrefix(editing);
            }
            onInputMethodComposingChanged: {
                if (inputMethodComposing) {
                    prefixTimer.stop();
                    root.activeDirectoryModel.clearTypeAhead();
                } else
                    root.searchPrefix(false);
            }
            objectName: "typeAheadInput"
            width: 1
            height: 1
            opacity: 0
            focus: true
            activeFocusOnTab:
                true // Disabled while editing; Qt already excludes disabled items from Tab.
            enabled: !root.newFolderEditing && !root.treeActive && !root.columnsActive &&
                     !root.galleryActive
            maximumLength: 1024
            containmentMask: Item {}
            inputMethodHints: Qt.ImhNoPredictiveText | Qt.ImhNoAutoUppercase
            Keys.forwardTo: [root]
        }
    }
    onActiveFocusChanged: {
        if (!activeFocus) pointerSelection = false;
        keyboardSetRevision = null;
        if (activeFocus)
            activated();
        else {
            resetVim();
            clearTypeAhead();
        }
    }
    /// `view.single_click_open` (spec 13 §3.2). Off by default: a single click only selects
    /// and the row opens on a double click or a key (REQ-SEL-002). On: the click still
    /// selects first, and the opening waits out the system double-click interval so the
    /// same gesture cannot open twice (REQ-SEL-006); move, gesture, key, scroll and wheel
    /// cancel that waiting activation (REQ-SEL-003). The stored setting is published by
    /// one application-owned PreferencesModel, including both split panels.
    property bool singleClickOpen: typeof hicsPreferences !== "undefined"
                                   && hicsPreferences.singleClickOpen
    onSingleClickOpenChanged: cancelPendingOpen(false)
    Connections {
        function onFolderZoomChanged(uri, pixels) {
            if (uri === root.zoomFolder && pixels !== root.iconSize) {
                ++root.zoomGeneration;
                root.restoreZoom(pixels);
            }
        }
        function onBusyChanged() {
            if (hicsPreferences.busy)
                root.cancelPendingOpen(false);
        }
        target: typeof hicsPreferences !== "undefined" ? hicsPreferences : null
    }
    /// The row waiting out the interval, or -1. Only one click can be pending at a time.
    property int pendingOpenRow: -1
    // A row number is only a position: refresh/sort can put another entry there.
    // Keep the model and its raw-URI/expected-identity snapshot until activation.
    property var pendingOpenModel: null
    property string pendingOpenSource: ""
    readonly property int doubleClickInterval: {
        const hints = typeof hicsStyleHints !== "undefined" ? hicsStyleHints : null;
        return hints && hints.mouseDoubleClickInterval > 0 ? hints.mouseDoubleClickInterval : 400;
    }
    /// Flip the setting at runtime (the probe drives the same entry the settings will).
    function setSingleClickOpen(on) {
        singleClickOpen = on;
        cancelPendingOpen();
        return singleClickOpen;
    }
    function cancelPendingOpen(cancelSelection) {
        if (cancelSelection !== false)
            cancelRepresentationCursor();
        pendingOpenRow = -1;
        pendingOpenModel = null;
        pendingOpenSource = "";
        openTimer.stop();
        renameClick.stop();
    }
    /// The single-click model for one row: select now, open after the interval.
    function clickOpen(row) {
        cancelPendingOpen();
        const model = activeDirectoryModel;
        if (!singleClickOpen || row < 0 || model.busy || model.refreshing || model.sorting)
            return;
        const source = model.rowSourceSnapshot(row);
        if (!source.length)
            return;
        pendingOpenModel = model;
        pendingOpenSource = source;
        pendingOpenRow = row;
        openTimer.interval = doubleClickInterval;
        openTimer.restart();
    }
    Timer {
        id: openTimer
        onTriggered: {
            const model = root.pendingOpenModel;
            const source = root.pendingOpenSource;
            root.cancelPendingOpen();
            if (!root.singleClickOpen || !model || model !== root.activeDirectoryModel ||
                    !source.length)
                return;
            const row = model.rowForSourceSnapshot(source);
            if (row >= 0)
                root.activate(row);
        }
        objectName: "singleClickOpenTimer"
        repeat: false
    }
    // pointChanged also reports button/state updates. Only leaving the captured
    // entry cancels: movement or a release inside it must keep the pending click.
    function checkPendingOpenPointer(x, y) {
        if (pendingOpenRow < 0)
            return;
        const model = pendingOpenModel;
        if (!model || model !== activeDirectoryModel) {
            cancelPendingOpen();
            return;
        }
        const row = model.rowForSourceSnapshot(pendingOpenSource);
        const item = row >= 0 && loader.item ? loader.item.itemAtIndex(row) : null;
        if (!item || !item.contains(item.mapFromItem(root, x, y)))
            cancelPendingOpen();
    }
    // New presses, wheel/scroll and keys retain their separate cancellation paths.
    HoverHandler {
        onPointChanged: root.checkPendingOpenPointer(point.position.x, point.position.y)
        onHoveredChanged: if (!hovered)
                              root.cancelPendingOpen(false)
    }
    WheelHandler {
        target: null
        blocking: false
        onWheel: event => {
            root.cancelPendingOpen();
            event.accepted = false;
        }
    }
    property int currentIndex: -1
    readonly property var selectionController: activeDirectoryModel
    property int filterRevision: 0
    property var filterCursorAnchor: null
    /// The row the keyboard cursor is on. REQ-SEL-022: a cursor exists whenever there are
    /// rows, even with nothing selected, so a key pressed before any navigation still has
    /// a target.
    readonly property int cursorRow: currentIndex >= 0 ? currentIndex : (activeDirectoryModel.count
                                                                         > 0 ? 0 : -1)
    readonly property Item currentItem: loader.item ? (loader.item.currentItem || null) : null
    readonly property int columns: icons ? Math.max(1, Math.floor(width / Theme.scaled(Theme.gridWidths[zoomLevel]))) : 1
    readonly property real cellWidth: compactGrid ? Math.max(1, Math.min(width, Theme.scaled(238))) :
                                                   Math.floor(width / columns)
    readonly property real cellHeight: compactGrid ? Math.max(Theme.touchRowMinimum + 2,
        Theme.scaled(32), Theme.fontBodyLarge + Theme.scaled(14), iconSize + 4) :
        gridPixels + Theme.scaled(36) + (tallCaption ? 4 : 3) * Math.ceil(Theme.fontBodyLarge * 1.4)
    readonly property int pageStep: compactGrid ? compactRowsPerColumn * Math.max(1, Math.floor(width / cellWidth)) :
                                    Math.max(1, Math.floor((loader.item ? loader.item.height : height)
                                                           / (icons ? cellHeight : rowHeight + 2)))
                                    * columns
    property bool switching: false
    property int viewGeneration: 0
    signal modeReady
    signal activationRequested(int row)
    signal newTabRequested(int row)
    // View-specific middle click routes by URI so a mixed column never resolves
    // the click against another column's active model. It never pastes PRIMARY.
    signal newTabUriRequested(string uri, bool directory)
    function newTab(row) {
        if (row >= 0 && row < activeDirectoryModel.count)
            newTabRequested(row);
    }
    signal treeActivationRequested(string uri, string name)
    signal treeQuickViewRequested(string uri, string name, bool directory)
    // A mode binding can update before Loader has replaced its previous component.
    // Read the tree projection only after the loaded object is actually a FolderTree.
    readonly property FolderTree readyTreeItem: treeActive && loader.status === Loader.Ready
                                                && loader.item instanceof FolderTree ? loader.item :
                                                                                       null
    readonly property int treeSelectionCount: readyTreeItem ? readyTreeItem.selectedCount : 0
    readonly property string treeCurrentUri: readyTreeItem ? readyTreeItem.currentUri : ""
    function treeSelectedSourcesJson() {
        return readyTreeItem ? readyTreeItem.selectedSourcesJson() : "[]";
    }
    readonly property int selectionCount: treeActive ? treeSelectionCount :
                                                       activeDirectoryModel.selectedCount
    readonly property string selectionSizeBytes: (treeActive
                                                  ? activeDirectoryModel.treeSelectedSizeBytes :
                                                    activeDirectoryModel.selectedSizeBytes) || "0"
    readonly property int entryCount: treeActive ? (readyTreeItem ? readyTreeItem.count : 0) :
                                                   activeDirectoryModel.count
    // The denominator follows the same projection as Select All, including tree expansion.
    readonly property int statusTotal: entryCount
    readonly property string treeCurrentName: readyTreeItem ? readyTreeItem.currentName : ""
    // Section 5 of the interaction spec: the rubber band. Details and Icons only — the
    // tree, Miller columns and the gallery each need their own rule for what a rectangle
    // means (REQ-SEL-044/045), so they keep the current behaviour instead of silently
    // gaining a band with an undefined hit test.
    readonly property bool bandAvailable: !treeActive && !columnsActive && !galleryActive
    /// Where the band started, in viewport content coordinates.
    property point bandStart: Qt.point(0, 0)
    /// The normalized dragged rectangle in viewport content coordinates.
    property rect bandRect: Qt.rect(0, 0, 0, 0)
    readonly property bool bandActive: bandRect.width > 0 && bandRect.height > 0
    /// Pointer positions are viewport-local; all stored geometry is content-local.
    readonly property int scrollLimit: typeof hicsPreferences === "undefined" ? 1200 :
                                                                                hicsPreferences.scrollLimit
    property point bandTip: Qt.point(0, 0)
    readonly property real edgeSpeed: {
        if (!band || !loader.item)
            return 0;
        const pane = loader.item;
        const length = compactGrid ? pane.backgroundWidth : pane.backgroundHeight;
        const point = compactGrid ? bandTip.x : bandTip.y;
        const zone = Math.min(40, length / 2);
        const bottom = length - point;
        const distance = Math.min(point, bottom);
        if (zone <= 0 || distance >= zone)
            return 0;
        const speed = Math.max(40, Math.min(2000, scrollLimit) * (1 - Math.max(0, distance)
                                                                  / zone));


        return point < bottom ? -speed : speed;
    }
    FrameAnimation {
        onTriggered: {
            const pane = loader.item;
            if (!pane || !root.band)
                return;
            const viewport = pane.viewport;
            const delta = root.edgeSpeed * Math.min(frameTime, 0.05);
            if (root.compactGrid) {
                const end = viewport.originX + Math.max(0, viewport.contentWidth - viewport.width);
                viewport.contentX = Math.max(viewport.originX, Math.min(end, viewport.contentX + delta));
            } else {
                const end = pane.originY + Math.max(0, viewport.contentHeight - pane.height);
                pane.contentY = Math.max(pane.originY, Math.min(end, pane.contentY + delta));
            }
            root.bandPointer(root.bandTip.x, root.bandTip.y);
        }
        running: {
            if (!root.edgeSpeed || !root.visible || !loader.item)
                return false;
            const v = loader.item.viewport;
            if (root.compactGrid)
                return root.edgeSpeed < 0 ? !v.atXBeginning : !v.atXEnd;
            return root.edgeSpeed < 0 ? !v.atYBeginning : !v.atYEnd;
        }
    }
    function bandPointer(x, y) {
        const viewport = loader.item;
        if (!band || !viewport)
            return;
        bandTip = Qt.point(x, y);
        updateBand(Math.max(0, Math.min(x, viewport.backgroundWidth)) + viewport.contentX, Math.max(0,
                                                                                                    Math.min(y,
                                                                                                             viewport.backgroundHeight))
                   + viewport.contentY);
    }
    function bandMayStartAt(x, y) {
        const viewport = loader.item;
        if (!viewport || !bandAvailable || newFolderEditing || activeDirectoryModel.busy)
            return false;
        const inside = x >= 0 && y >= 0 && x < viewport.width && y < viewport.height;
        if (!inside || x >= viewport.backgroundWidth || y >= viewport.backgroundHeight)
            return false;
        const index = viewport.indexAt(x + viewport.contentX, y + viewport.contentY);
        if (index < 0)
            return true;
        // GridView.indexAt covers the entire cell, including the gutter.
        const item = viewport.itemAtIndex(index);
        if (!item)
            return false;
        const point = item.mapFromItem(viewport, x, y);
        if (!icons)
            return item.bandSpace(point);
        return point.x < 0 || point.y < 0 || point.x >= item.width || point.y >= item.height;
    }
    /// Let go of a press the band declined to own.
    ///
    /// The handler's node has already claimed the event by the time the position is known,
    /// so a press on the column header would otherwise be swallowed and the header would
    /// stop sorting. Handing the grab back is the same thing the handler does when the
    /// gesture ends without a band.
    function bandPointerRelease() {
        // `QQuickDragHandler` has no `grabPointer` property in Qt 6.12. Assigning it threw
        // "Cannot assign to non-existent property", which aborted this handler mid-update,
        // left the band unusable and is why the drag never published a rectangle. Ending
        // the gesture is the handler's own business: `active` already went false.
        bandStart = Qt.point(0, 0);
        bandRect = Qt.rect(0, 0, 0, 0);
    }
    /// Escape during a band: restore the selection as it stood when the drag began and
    /// drop the marker, without waiting for the button release (REQ-SEL-037).
    function cancelBand() {
        vimBlockStart = -1;
        if (!band) {
            bandCancelled = false;
            return;
        }
        endBand(false);
        bandCancelled = true;
    }
    // Only an explicit Select All arms the bulk confirmation. A paste may also
    // select the whole destination, but must retain the ordinary Undo flow.
    property var explicitAll: null
    readonly property bool confirmingTrash: trashAll.visible
    function selectAllVisible() {
        explicitAll = null;
        if (treeActive) {
            if (readyTreeItem)
                readyTreeItem.selectAll();
        } else {
            const owner = activeDirectoryModel;
            owner.selectAll();
            if (owner.selectedCount > 1 && owner.selectedCount === owner.count)
                explicitAll = {
                    owner: owner,
                    revision: owner.selectionRevision,
                    location: owner.location
                };
        }
    }
    function invertVisibleSelection() {
        if (treeActive) {
            if (readyTreeItem)
                readyTreeItem.invertSelection();
        } else
            activeDirectoryModel.invertSelection();
    }
    function clearVisibleSelection() {
        const model = activeDirectoryModel;
        if (!model || model.busy || switching || newFolderEditing || externalModalOpen
                || typeAheadComposing)
            return;
        model.clearSelection();
    }

    /// Live state of one rubber-band drag (interaction spec §5).
    ///
    /// SelectionContext captures the selection at drag start. Escape restores it
    /// (REQ-SEL-037) and `Shift` adds to it (REQ-SEL-039). The hit test runs over the
    /// fixed metrics of the current projection, so the band never reads the filesystem
    /// (REQ-SEL-040) and only intersects rows instead of testing their centres
    /// (REQ-SEL-036).
    property var band: null
    /// Set by Escape during a drag: the release then restores the start selection instead
    /// of committing the band (REQ-SEL-037).
    property bool bandCancelled: false
    /// Height reserved for the Details header.
    readonly property real headerOffset: paneHeading.height + (mode === "list" && listHeader ? listHeader.height
                                                                         + groupStrip.height : 0)
    function beginBand(startX, startY, modifiers) {
        vimBlockStart = -1;
        const viewport = loader.item;
        if (!viewport || !bandAvailable || newFolderEditing || activeDirectoryModel.busy)
            return false;
        // Reactivation during the same press must never replace the original baseline.
        if (band)
            return true;
        if (bandCancelled || (modifiers & (Qt.AltModifier | Qt.MetaModifier)))
            return false;
        cancelRepresentationCursor();
        bandTip = Qt.point(startX - viewport.contentX, startY - viewport.contentY);
        if (!activeDirectoryModel.beginSelectionPreview(!!(modifiers & (Qt.ControlModifier
                                                                        | Qt.ShiftModifier))))
            return false;
        band = {
            model: activeDirectoryModel,
            startX: startX,
            startY: startY,
            count: activeDirectoryModel.count,
            modifiers: modifiers,
            hits: []
        };
        bandStart = Qt.point(startX, startY);
        bandRect = Qt.rect(0, 0, 0, 0);
        return true;
    }
    /// Intersect loaded delegates in content coordinates, independent of viewport scroll.
    function updateBand(currentX, currentY) {
        const live = band;
        if (!live)
            return;
        bandRect = Qt.rect(Math.min(live.startX, currentX), Math.min(live.startY, currentY), Math.abs(currentX
                                                                                                      - live.startX),
                           Math.abs(currentY - live.startY));
        // A scrolled-out item has no delegate. Use the same fixed metrics as
        // FileDelegate and constrain iteration to the intersected rows.
        const hit = [];
        const pane = loader.item;
        if (!pane)
            return;
        const rtl = pane.viewport.effectiveLayoutDirection === Qt.RightToLeft;
        const stride = compactGrid ? cellWidth : icons ? cellHeight : rowHeight + 2;
        const across = compactGrid ? compactRowsPerColumn : icons ? columns : 1;
        const start = compactGrid ? (rtl ? -bandRect.x - bandRect.width : bandRect.x) :
                                   bandRect.y - pane.originY;
        const first = Math.max(0, Math.floor(start / stride)) * across;
        const end = Math.min(live.count, Math.ceil((start + (compactGrid ? bandRect.width : bandRect.height))
                                                    / stride) * across);
        const w = icons ? cellWidth - 8 : detailsContentWidth;
        const h = compactGrid ? cellHeight - 2 : icons ? cellHeight - 8 : rowHeight;
        for (let row = first; row < end; ++row) {
            const y = pane.originY + (compactGrid ? (row % across) * cellHeight : Math.floor(row / across) * stride);
            const column = compactGrid ? Math.floor(row / across) : row % across;
            const x = icons ? (rtl ? -(column + 1) : column) * cellWidth : 0;
            if (bandRect.x < x + w && x < bandRect.x + bandRect.width && bandRect.y < y + h && y
                    < bandRect.y + bandRect.height)
                hit.push(row);
        }
        if (live.lastHits && hit.length === live.lastHits.length && hit.every((row, i) => row
                                                                                          === live.lastHits[i]))
            return;
        live.lastHits = hit;
        live.hits = hit;
        // Ctrl adds once at release; Shift uses the immutable start selection live.
        if (!(live.modifiers & Qt.ControlModifier))
            live.model.previewRows(JSON.stringify(hit));
    }
    function endBand(commit) {
        const live = band;
        band = null;
        bandStart = Qt.point(0, 0);
        bandRect = Qt.rect(0, 0, 0, 0);
        if (!live)
            return;
        // Escape during the drag restores the selection as it stood at the start
        // (REQ-SEL-037). The rows were never modified, so this is an ordinary selection
        // write and leaves no journal record.
        // Model handoff must finish the owner that admitted the preview, not the
        // new active projection. Structural changes invalidate index-based hits.
        if (!live.model)
            return;
        if (!commit || live.model !== activeDirectoryModel) {
            live.model.finishSelectionPreview(false);
            return;
        }
        if (live.modifiers & Qt.ControlModifier)
            live.model.previewRows(JSON.stringify(live.hits));
        activeDirectoryModel.finishSelectionPreview(true);
        const viewport = loader.item;
        if (!viewport)
            return;
        // The cursor follows the first entry the band caught; a band over empty space
        // leaves both the selection and the anchor empty.
        for (let row = 0; row < activeDirectoryModel.count; ++row)
            if (activeDirectoryModel.isRowSelected(row)) {
                currentIndex = row;
                return;
            }
    }
    property var pendingPublication: null
    function stagePublished(directory, sources) {
        return stagePublishedWithCallback(directory, sources, null);
    }
    function stagePublishedWithCallback(directory, sources, onSelected) {
        const owner = activeDirectoryModel;
        if (!owner || !visible || owner.canonicalLocation(directory) !== owner.canonicalLocation(
                    activeLocation))
            return;
        pendingPublication = {
            owner,
            onSelected,
            sources
        };
        Qt.callLater(applyPublication);
    }
    function applyPublication() {
        const batch = pendingPublication;
        if (!batch || batch.owner !== activeDirectoryModel || !visible)
            return;
        const owner = batch.owner;
        if (owner.busy || owner.sorting || owner.refreshing || loader.status !== Loader.Ready)
            return;
        const row = owner.selectPublished(batch.sources);
        if (row === -1)
            return;
        pendingPublication = null;
        if (row < 0)
            return;
        cancelRepresentationCursor();
        if (readyTreeItem) {
            owner.treeSelectSources(batch.sources);
            const uri = owner.rowUri(row);
            const index = readyTreeItem.indexOfUri(uri);
            if (index < 0)
                return;
            readyTreeItem.currentUri = uri;
            readyTreeItem.currentIndex = index;
            readyTreeItem.positionViewAtIndex(index, ListView.Beginning);
        } else {
            currentIndex = row;
            if (columnsActive || galleryActive)
                loader.item.completeEntryEdit(owner, row);
            else {
                const viewport = loader.item;
                viewport.forceLayout();
                viewport.positionViewAtIndex(row, ListView.Beginning);
                // The selection footer can shrink the viewport during this layout.
                Qt.callLater(() => {
                    if (viewport && loader.item === viewport && owner === activeDirectoryModel
                            && currentIndex === row && owner.isRowSelected(row)) {
                        viewport.forceLayout();
                        viewport.positionViewAtIndex(row, ListView.Contain);
                    }
                });
            }
        }
        if (batch.onSelected)
            batch.onSelected();
    }
    Connections {
        function onRefreshingChanged() {
            Qt.callLater(root.applyPublication);
        }
        function onSortingChanged() {
            Qt.callLater(root.applyPublication);
        }
        function onBusyChanged() {
            Qt.callLater(root.applyPublication);
        }
        target: root.pendingPublication ? root.pendingPublication.owner : null
    }
    function selectionSourcesJson() {
        return treeActive ? treeSelectedSourcesJson() : activeDirectoryModel.selectedSourcesJson();
    }
    Dialog {
        id: trashAll
        property var owner: null
        property string snapshot: ""
        property string directory: ""
        property string revision: ""
        property var names: []
        property int total: 0
        readonly property string prompt: qsTranslate("HicsFileManager", "Selected: %1 of %Ln", "",
                                                     total).arg(Format.number(total))
        function ask(model) {
            const sources = model.selectedSourcesJson();
            if (!sources.length || sources === "[]")
                return;
            owner = model;
            directory = model.location;
            revision = model.selectionRevision;
            total = model.selectedCount;
            snapshot = sources;
            names = JSON.parse(model.sourceNamesJson(sources) || "[]");
            details.expanded = false;
            open();
        }
        function current() {
            return !!owner && owner === root.activeDirectoryModel && !root.treeActive && root.writableLocation &&
                    !owner.busy && !owner.refreshing && !owner.trashing && !owner.creatingDirectory
                    && owner.location === directory && owner.selectionRevision === revision
                    && owner.count === total && owner.selectedCount === total;
        }
        objectName: "trashAllConfirmation"
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(560, parent ? parent.width - 32 : 560)
        padding: Theme.dialogInset
        modal: true
        focus: true
        closePolicy: Popup.CloseOnEscape
        title: qsTr("Move to trash")
        onOpened: {
            cancelTrash.forceActiveFocus();
            root.Window.window.announceOpened(title + ". " + prompt, true);
        }
        onClosed: {
            owner = null;
            names = [];
            snapshot = "";
            root.forceActiveFocus();
        }
        header: Label {
            objectName: "trashAllHeading"
            text: trashAll.title
            font.pixelSize: Theme.fontLarge
            font.bold: true
            color: Theme.mOnSurface
            padding: Theme.dialogInset
            bottomPadding: Theme.spaceM
        }
        contentItem: Column {
            spacing: Theme.spaceM
            Label {
                width: parent.width
                text: trashAll.prompt
                color: Theme.mOnSurface
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
            }
            DeletionNames {
                id: details
                width: parent.width
                names: trashAll.names
                visible: names.length > 0
                prefix: "trashAll"
                availableHeight: trashAll.parent?.height ?? 0
            }
            Flow {
                width: parent.width
                layoutDirection: Qt.application.layoutDirection

                spacing: Theme.spaceS
                ToolbarButton {
                    id: cancelTrash
                    tonal: true
                    objectName: "cancelTrashAll"
                    text: qsTr("Cancel")
                    onClicked: trashAll.close()
                    Keys.onReturnPressed: click()
                    Keys.onEnterPressed: click()
                }
                ToolbarButton {
                    objectName: "confirmTrashAll"
                    highlighted: true
                    text: qsTr("Move to trash")
                    enabled: trashAll.current()
                    onClicked: {
                        if (trashAll.current() && trashAll.owner.selectedSourcesJson()
                                === trashAll.snapshot)
                            root.submitTrash(trashAll.owner);
                        trashAll.close();
                    }
                    Keys.onReturnPressed: click()
                    Keys.onEnterPressed: click()
                }
            }
        }
        background: Rectangle {
            color: Theme.surfaceContainerHigh
            radius: Theme.blobLargeRadius
            border.width: Theme.highContrast ? 1 : 0
            border.color: Theme.outline
        }
    }
    function requestTrash() {
        if (!activeDirectoryModel?.trashing)
            disarmVimTrash();
        if (!writableLocation)
            return;
        const owner = activeDirectoryModel;
        if (!owner || owner.busy || owner.trashing || owner.creatingDirectory || externalModalOpen
                || newFolderEditing || renamingEntry || selectionCount === 0)
            return;
        // Freeze the visible tree selection before closing a focus-taking menu.
        const tree = treeActive;
        const sources = tree ? root.selectionSourcesJson() : "";
        closeContextMenus();
        if (tree)
            owner.trashTreeSources(sources);
        else if (explicitAll && explicitAll.owner === owner && explicitAll.location
                 === owner.location && explicitAll.revision === owner.selectionRevision
                 && selectionCount > 1 && owner.selectedCount === owner.count)
            trashAll.ask(owner);
        else
            submitTrash(owner);
    }
    function copySelectedFiles() {
        disarmVimTrash();
        if (treeActive) {
            if (readyTreeItem)
                activeDirectoryModel.copyUris(readyTreeItem.selectedUris, 2);
        } else
            activeDirectoryModel.copySelectionFiles();
    }
    function cutSelectedFiles() {
        if (!writableLocation)
            return;
        if (treeActive) {
            if (readyTreeItem)
                activeDirectoryModel.copyUris(readyTreeItem.selectedUris, 3);
        } else
            activeDirectoryModel.cutSelectionFiles();
    }
    function copySelectedUri() {
        if (treeActive) {
            if (readyTreeItem)
                activeDirectoryModel.copyUris(readyTreeItem.selectedUris, 4);
        } else
            activeDirectoryModel.copySelectionUri();
    }
    function copySelectedText(names) {
        if (treeActive) {
            if (readyTreeItem)
                activeDirectoryModel.copyUris(readyTreeItem.selectedUris, names ? 1 : 0);
        } else
            activeDirectoryModel.copySelectionText(names);
    }
    signal treeOpenWithRequested(string uri, string name)
    signal treePropertiesRequested(string uri, string name)
    function showTreeContext(index, sceneX, sceneY) {
        if (!treeMenu.item || !readyTreeItem || !readyTreeItem.rows[index])
            return;
        const row = readyTreeItem.rows[index];
        const kind = Layouts.context(root.selectionCount, row.directory);
        const key = kind + JSON.stringify(root.menuProfile?.[kind] || []);
        if (treeMenu.item.layoutKey !== key) {
            if (treeMenu.item.layoutKey) {
                treeMenu.reloading = true;
                treeMenu.reloading = false;
            }
            root.contextProjection.compose(treeMenu, kind, true);
            treeMenu.item.layoutKey = key;
        }
        const menu = treeMenu.item;
        if (!menu.count)
            return;
        entryMenu.item?.close();
        backgroundMenu.item?.close();
        menu.targetUri = row.uri;
        menu.targetName = row.name;
        menu.targetDirectory = row.directory;
        const point = root.mapFromItem(null, sceneX, sceneY);
        menu.popup(point.x, point.y);
    }
    // Keep tree-only controls out of list, grid, columns and gallery startup.
    // Create synchronously on entry so the first pointer or Menu key works.
    Loader {
        id: treeMenu
        property bool reloading: false
        property var sourceMenus: []
        onActiveChanged: if (!active) sourceMenus = []
        active: root.treeActive && !reloading
        sourceComponent: root.treeMenuFactory
    }
    readonly property Component treeMenuFactory: HicsMenu {
        id: treeContext
        // A modal preview takes over the menu grab immediately. Do not leave
        // an exiting menu over the tree when Escape returns to the pane.
        property string targetUri: ""
        property string targetName: ""
        property bool targetDirectory: false
        property string layoutKey: ""
        onClosed: modalHandoff = false
        objectName: "treeContextMenu"
        exitFocusTarget: root
        // showTreeContext maps scene coordinates into this FileView; the popup
        // must use that same item as its positioning/window owner.
        parent: root
        HicsMenuItem {
            onTriggered: root.treeActivationRequested(treeContext.targetUri, treeContext.targetName)
            actionId: "open"
            commands: root.contextCommands
            text: qsTr("Open", "verb")
            symbol: "folder_open"
        }
        HicsMenuItem {
            onTriggered: root.treeOpenWithRequested(treeContext.targetUri, treeContext.targetName)
            actionId: "openWith"
            commands: root.contextCommands
            visible: !treeContext.targetDirectory
            height: visible ? implicitHeight : 0
            text: qsTr("Open with…")
            symbol: "open_in_new"
            enabled: !treeContext.targetDirectory
        }
        HicsMenuItem {
            onPressed: treeContext.modalHandoff = true
            onCanceled: treeContext.modalHandoff = false
            onTriggered: root.treeQuickViewRequested(treeContext.targetUri, treeContext.targetName,
                                                     treeContext.targetDirectory)
            actionId: "quickView"
            commands: root.contextCommands
            text: qsTr("Quick preview")
            symbol: "visibility"
        }
        HicsMenuItem {
            onTriggered: root.newTabUriRequested(treeContext.targetUri, true)
            actionId: "openTab"
            symbol: "tab"
            text: qsTranslate("HicsFileManager", "Open in new tab")
            visible: treeContext.targetDirectory && root.selectionCount <= 1
            height: visible ? implicitHeight : 0
            enabled: visible
        }
        HicsMenuItem {
            onTriggered: root.otherPaneRequested(treeContext.targetUri)
            actionId: "openOtherPane"
            commands: root.contextCommands
            symbol: "view_column"
            text: qsTranslate("HicsFileManager", "Open in other pane")
            visible: treeContext.targetDirectory && root.selectionCount <= 1
            height: visible ? implicitHeight : 0
            enabled: visible
        }
        MenuSeparator {}
        HicsMenuItem {
            onTriggered: root.copySelectedFiles()
            actionId: "copy"
            commands: root.contextCommands
            //: %1 is the number of selected entries.
            text: root.selectionCount > 1 ? qsTr("Copy (%1)").arg(Format.number(root.selectionCount)) : qsTr("Copy")
            symbol: "content_copy"
            enabled: root.selectionCount > 0
        }
        HicsMenuItem {
            onTriggered: root.cutSelectedFiles()
            actionId: "cut"
            commands: root.contextCommands
            objectName: "treeCutFilesAction"
            text: qsTr("Cut", "verb")
            symbol: "content_cut"
            enabled: root.writableLocation && root.selectionCount > 0 &&
                     !root.activeDirectoryModel.busy
        }
        HicsMenuItem {
            onTriggered: root.requestPaste()
            actionId: "paste"
            commands: root.contextCommands
            objectName: "treePasteFilesAction"
            text: qsTr("Paste")
            symbol: "content_paste"
            enabled: root.writableLocation && root.pasteEnabled
        }
        HicsMenu {
            objectName: "treePasteAsMenu"
            actionId: "pasteAs"
            title: qsTr("Paste as")
            HicsMenuItem {
                onTriggered: root.pasteAsRequested("move")
                actionId: "pasteMove"
                text: qsTr("Move")
                symbol: "drive_file_move"
                enabled: root.writableLocation && root.pasteEnabled
            }
            HicsMenuItem {
                onTriggered: root.pasteAsRequested("copy")
                actionId: "pasteCopy"
                text: qsTr("Copy")
                symbol: "content_copy"
                enabled: root.writableLocation && root.pasteEnabled
            }
            HicsMenuItem {
                onTriggered: root.pasteAsRequested("link")
                actionId: "pasteLink"
                text: qsTr("Link")
                symbol: "link"
                enabled: root.writableLocation && root.pasteEnabled
            }
        }
        MenuSeparator {}
        HicsMenuItem {
            onTriggered: root.beginRename()
            actionId: "rename"
            commands: root.contextCommands
            objectName: "treeRenameAction"
            text: qsTr("Rename")
            symbol: "edit"
            enabled: root.writableLocation && root.selectionCount > 0 &&
                     !root.activeDirectoryModel.busy && !root.activeDirectoryModel.trashing &&
                     !root.activeDirectoryModel.creatingDirectory && !root.externalModalOpen &&
                     !root.newFolderEditing && !root.renamingEntry
        }
        HicsMenuItem {
            onTriggered: root.moveToRequested()
            actionId: "moveTo"
            commands: root.contextCommands
            objectName: "treeMoveToAction"
            text: qsTr("Move to…")
            symbol: "drive_file_move"
            enabled: root.writableLocation && root.selectionCount > 0 &&
                     !root.activeDirectoryModel.busy && !root.activeDirectoryModel.trashing
        }
        HicsMenu {
            objectName: "treeContextTransferMenu"
            actionId: "transfer"
            title: qsTr("File actions")
            HicsMenuItem {
                onTriggered: root.copyToRequested()
                actionId: "copyTo"
                commands: root.contextCommands
                text: qsTr("Copy to…")
                symbol: "file_copy"
                enabled: root.selectionCount > 0
            }
            HicsMenuItem {
                onTriggered: root.copySelectedText(false)
                actionId: "copyPath"
                commands: root.contextCommands
                text: qsTr("Copy path")
                symbol: "link"
                enabled: root.selectionCount > 0
            }
            HicsMenuItem {
                onTriggered: root.copySelectedUri()
                actionId: "copyUri"
                commands: root.contextCommands
                text: qsTr("Copy URI")
                symbol: "link"
                enabled: root.selectionCount > 0
            }
            HicsMenuItem {
                onTriggered: root.copySelectedText(true)
                actionId: "copyName"
                commands: root.contextCommands
                text: qsTr("Copy name")
                symbol: "text_fields"
                enabled: root.selectionCount > 0
            }
        }
        HicsMenu {
            objectName: "treeContextSelectionMenu"
            actionId: "selection"
            title: qsTr("Selection")
            HicsMenuItem {
                onTriggered: if (loader.item)
                                 loader.item.selectAll()
                actionId: "all"
                commands: root.contextCommands
                text: qsTr("Select all")
                symbol: "select_all"
            }
            HicsMenuItem {
                onTriggered: if (loader.item)
                                 loader.item.invertSelection()
                actionId: "invert"
                commands: root.contextCommands
                text: qsTr("Invert selection")
                symbol: "flip_to_back"
            }
            HicsMenuItem {
                onTriggered: root.clearVisibleSelection()
                actionId: "clear"
                commands: root.contextCommands
                text: qsTr("Deselect")
                symbol: "deselect"
                enabled: root.retainedSelectionCount > 0
            }
        }
        MenuSeparator {}
        HicsMenuItem {
            onTriggered: root.requestTrash()
            actionId: "trash"
            commands: root.contextCommands
            objectName: "treeTrashAction"
            text: qsTr("Move to trash")
            symbol: "delete"
            enabled: root.writableLocation && root.selectionCount > 0 &&
                     !root.activeDirectoryModel.busy && !root.activeDirectoryModel.trashing
        }
        MenuSeparator {}
        HicsMenuItem {
            onTriggered: root.permanentDeleteRequested()
            actionId: "deletePermanent"
            commands: root.contextCommands
            objectName: "treeDeletePermanentlyAction"
            text: qsTr("Delete permanently…")
            symbol: "delete_forever"
            enabled: root.writableLocation && root.selectionCount > 0 &&
                     !root.activeDirectoryModel.busy && !root.activeDirectoryModel.trashing
        }
        MenuSeparator {}
        HicsMenuItem {
            onTriggered: root.treePropertiesRequested(treeContext.targetUri, treeContext.targetName)
            actionId: "properties"
            commands: root.contextCommands
            text: qsTr("Properties")
            symbol: "info"
        }
    }

    /// Shift+Delete: permanent removal, always confirmed by the window.
    signal permanentDeleteRequested
    /// Space: preview the entry without launching anything (REQ-SEL-015).
    signal quickViewRequested(int row)
    signal patternRequested
    /// A pointer press landed inside; the window uses it to pick the active panel.
    signal activated
    signal contextOpenRequested(int row, bool ask)
    signal propertiesRequested(int row)
    function activate(row) {
        activationRequested(row);
    }
    function hoverMenu(uri, name, directory, point) {
        hoverMenuLoader.active = true;
        const menu = hoverMenuLoader.item;
        menu.uri = uri;
        menu.label = name;
        menu.directory = directory;
        menu.popup(point.x, point.y);
    }
    // These are synchronous, one-shot loaders. First input creates the
    // requested popup with the same coordinate owner. Keep its instance for
    // subsequent input, focus handoff and completion of the exit transition.
    Loader {
        id: hoverMenuLoader
        active: false
        sourceComponent: root.hoverMenuLoaderFactory
    }
    readonly property Component hoverMenuLoaderFactory: HicsMenu {
        id: hoverActions
        parent: root
        property string uri
        property string label
        property bool directory
        objectName: "hoverActions"
        exitFocusTarget: root
        HicsMenuItem {
            onTriggered: root.treeQuickViewRequested(hoverActions.uri, hoverActions.label,
                                                     hoverActions.directory)
            actionId: "quickView"
            commands: root.contextCommands
            text: qsTr("Quick preview")
            symbol: "visibility"
        }
        HicsMenuItem {
            onTriggered: root.treeOpenWithRequested(hoverActions.uri, hoverActions.label)
            actionId: "openWith"
            commands: root.contextCommands
            text: qsTr("Open with…")
            visible: !hoverActions.directory
            symbol: "open_in_new"
        }
        HicsMenuItem {
            onTriggered: root.treePropertiesRequested(hoverActions.uri, hoverActions.label)
            actionId: "properties"
            commands: root.contextCommands
            text: qsTr("Properties")
            symbol: "info"
        }
    }
    function showContext(row, selected, x, y) {
        if (activeDirectoryModel.busy || switching)
            return;
        if (row < 0 || row >= activeDirectoryModel.count) {
            clearTypeAhead();
            forceActiveFocus();
            entryMenu.item?.close();
            treeMenu.item?.close();
            contextProjection.prepare(backgroundMenu, "background")
            if (!backgroundMenu.item.count)
                return;
            backgroundMenu.item.popup(x, y);
            return;
        }
        clearTypeAhead();
        forceActiveFocus();
        currentIndex = row;
        if (!selected)
            activeDirectoryModel.selectRow(row, 0);
        else
            activeDirectoryModel.moveSelectionCursor(row);
        backgroundMenu.item?.close();
        treeMenu.item?.close();
        contextProjection.prepare(entryMenu, Layouts.context(activeDirectoryModel.selectedCount,
                                                            activeDirectoryModel.isDirectoryRow(row)))
        if (!entryMenu.item.count)
            return;
        const menu = entryMenu.item;
        menu.targetUri = activeDirectoryModel.rowUri(row);
        menu.targetIdentity = activeDirectoryModel.rowIdentity(row);
        const item = renameViewport?.itemAtIndex ? renameViewport.itemAtIndex(row) : null;
        menu.present(item, x, y);
    }
    Loader {
        id: backgroundMenu
        property string layoutKey: ""
        property var sourceMenus: []
        active: false
        sourceComponent: root.backgroundMenuFactory
    }
    readonly property Component backgroundMenuFactory: HicsMenu {
        id: backgroundContext
        parent: root
        objectName: "backgroundContextMenu"
        exitFocusTarget: root
        HicsMenuItem {
            onTriggered: root.requestPaste()
            actionId: "paste"
            commands: root.contextCommands
            symbol: "content_paste"
            objectName: "backgroundPasteFilesAction"
            text: qsTr("Paste")
            enabled: root.writableLocation && root.pasteEnabled
        }
        PasteModeMenu {
            objectName: "backgroundPasteAsMenu"
            owner: root
        }
        MenuSeparator {}
        HicsMenuItem {
            onTriggered: root.beginNewFolder()
            actionId: "newFolder"
            commands: root.contextCommands
            symbol: "create_new_folder"
            objectName: "backgroundCreateFolderAction"
            text: qsTr("Create folder")
            enabled: root.writableLocation && !root.activeDirectoryModel.busy &&
                     !root.activeDirectoryModel.creatingDirectory
        }
        HicsMenuItem {
            onTriggered: root.beginNewFile()
            actionId: "newFile"
            commands: root.contextCommands
            objectName: "createFileAction"
            text: qsTr("Create file")
            symbol: "note_add"
            enabled: root.writableLocation && !root.activeDirectoryModel.busy &&
                     !root.activeDirectoryModel.creatingDirectory
        }
        HicsMenuItem {
            onTriggered: root.chooseTemplate()
            actionId: "createTemplate"
            objectName: "createTemplateAction"
            text: qsTr("Create from template…")
            symbol: "note_add"
            enabled: root.writableLocation && !root.activeDirectoryModel.busy &&
                     !root.activeDirectoryModel.creatingDirectory && root.localTemplateTarget
        }
    }
    TapHandler {
        onTapped: point => {
            const item = loader.item;
            if (!item)
                return;
            if (!root.treeActive && !root.columnsActive && !root.galleryActive) {
                const local = item.mapFromItem(root, point.position.x, point.position.y);
                if (local.x < 0 || local.y < 0 || local.x >= item.width || local.y >= item.height)
                    return;
                if (item.indexAt(local.x + item.contentX, local.y + item.contentY) >= 0)
                    return;
            } else if (root.entryCount > 0)
                return;
            root.showContext(-1, false, point.position.x, point.position.y);
        }
        acceptedButtons: Qt.RightButton
        enabled: !root.newFolderEditing && !root.externalModalOpen && !root.contextMenuShowing
    }
    Loader {
        id: entryMenu
        property string layoutKey: ""
        property var sourceMenus: []
        active: false
        sourceComponent: root.entryMenuFactory
    }
    readonly property Component entryMenuFactory: HicsMenu {
        id: contextMenu
        parent: root
        popupType: Popup.Item
        property string targetUri: ""
        property string targetIdentity: ""
        property var attachment: null
        readonly property bool joined: !!attachment && visible
            && Math.abs(x - attachment.body.x) <= 1 && Math.abs(y - attachment.body.y) <= 1
            && Math.abs(width - attachment.body.width) <= 1 && Math.abs(height - attachment.body.height) <= 1
            && membrane.effects.level < HM.MotionEffects.SimpleMask
        // The ListView can measure the last actions only after opening.
        // Recompute from the original contact, never from a recycled row.
        function settle() {
            if (!attachment || !visible || !Overlay.overlay)
                return;
            const overlay = Overlay.overlay;
            const safe = overlay.mapToItem(root, Qt.rect(margins, margins,
                              overlay.width - 2 * margins, overlay.height - 2 * margins));
            const layout = membrane.place(attachment.contact, safe, Qt.RightEdge, 0,
                                          Theme.spaceM, Theme.blobLargeRadius, width, height);
            if (!layout.edge || Math.abs(layout.body.width - width) > 1
                    || Math.abs(layout.body.height - height) > 1) {
                attachment = null;
                return;
            }
            attachment = layout;
            x = layout.body.x;
            y = layout.body.y;
        }
        onOpened: settle()
        onHeightChanged: if (visible && attachment) Qt.callLater(settle)
        onWidthChanged: if (visible && attachment) Qt.callLater(settle)
        function present(item, px, py) {
            attachment = null;
            const overlay = Overlay.overlay;
            if (overlay && item && item.visible && item.width > 0 && item.height > 0) {
                const rect = item.mapToItem(root, Qt.rect(0, 0, item.width, item.height));
                const safe = overlay.mapToItem(root, Qt.rect(margins, margins,
                                  overlay.width - 2 * margins, overlay.height - 2 * margins));
                // Use the tile edge, or a short contact within a full-width list row.
                const size = Math.min(rect.width, rect.height, Theme.iconStandard);
                const left = Math.max(rect.x, Math.min(rect.right - size, px - size / 2));
                const top = Math.max(rect.y, Math.min(rect.bottom - size, py - size / 2));
                const anchor = root.iconsActive ? rect : Qt.rect(left, top, size, size);
                const layout = membrane.place(anchor, safe, Qt.RightEdge, 0, Theme.spaceM,
                                              Theme.blobLargeRadius, width, height);
                if (layout.edge && Math.abs(layout.body.width - width) <= 1
                        && Math.abs(layout.body.height - height) <= 1)
                    attachment = layout;
            }
            popup(attachment ? attachment.body.x : px, attachment ? attachment.body.y : py);
        }
        background: Item {
            // The body and neck share one path. The parent translates from
            // pane coordinates to popup coordinates without changing input.
            Item {
                x: -contextMenu.x
                y: -contextMenu.y
                enabled: false
                visible: contextMenu.joined
                HM.MotionBlobSurface {
                    id: membrane
                    objectName: "fileMenuMembrane"
                    effects: HM.MotionEffects {}
                    placement: contextMenu.attachment ?? ({})
                    readonly property rect area: placement.box ?? Qt.rect(0, 0, 0, 0)
                    x: area.x
                    y: area.y
                    width: area.width
                    height: area.height
                    color: Theme.surfaceContainerHigh
                }
            }
            Rectangle {
                anchors.fill: parent
                visible: !contextMenu.joined
                radius: Theme.blobLargeRadius
                color: Theme.surfaceContainerHigh
                border.color: Theme.outline
            }
        }
        property int refreshRevision: 0
        readonly property int targetRow: {
            const revision = refreshRevision;
            const row = root.activeDirectoryModel.rowForIdentity(targetIdentity);
            return row >= 0 && root.activeDirectoryModel.rowUri(row) === targetUri ? row : -1;
        }
        readonly property bool singleTarget: targetRow >= 0
                                             && root.activeDirectoryModel.selectedCount <= 1 &&
                                             !root.activeDirectoryModel.busy
        objectName: "fileContextMenu"
        exitFocusTarget: root
        palette.window: Theme.surfaceContainerHigh
        palette.windowText: Theme.mOnSurface
        palette.text: Theme.mOnSurface
        palette.highlight: Theme.primaryContainer
        palette.highlightedText: Theme.mOnSurface
        font.family: Theme.fontFamily
        // Chrome (membrane plate, fillet, M03 transitions) comes from HicsMenu.
        HicsMenuItem {
            onTriggered: root.contextOpenRequested(contextMenu.targetRow, false)
            actionId: "open"
            commands: root.contextCommands
            symbol: "folder_open"
            text: qsTr("Open", "verb")
            enabled: contextMenu.singleTarget
        }
        HicsMenuItem {
            onTriggered: if (enabled) root.newTabUriRequested(contextMenu.targetUri, true)
            actionId: "openTab"
            symbol: "tab"
            text: qsTranslate("HicsFileManager", "Open in new tab")
            enabled: contextMenu.singleTarget && root.activeDirectoryModel.isDirectoryRow(contextMenu.targetRow)
        }
        HicsMenuItem {
            onTriggered: if (enabled) root.otherPaneRequested(contextMenu.targetUri)
            actionId: "openOtherPane"
            commands: root.contextCommands
            symbol: "view_column"
            text: qsTranslate("HicsFileManager", "Open in other pane")
            enabled: contextMenu.singleTarget && root.activeDirectoryModel.isDirectoryRow(contextMenu.targetRow)
        }
        HicsMenuItem {
            onTriggered: root.contextOpenRequested(contextMenu.targetRow, true)
            actionId: "openWith"
            commands: root.contextCommands
            symbol: "open_in_new"
            visible: contextMenu.targetRow >= 0 && !root.activeDirectoryModel.isDirectoryRow(
                         contextMenu.targetRow)
            height: visible ? implicitHeight : 0
            text: qsTr("Open with…")
            enabled: contextMenu.singleTarget
        }
        HicsMenuItem {
            onTriggered: root.shareRequested(contextMenu.targetRow)
            actionId: "sendTo"
            symbol: "share"
            visible: contextMenu.singleTarget && !root.activeDirectoryModel.isDirectoryRow(contextMenu.targetRow)
            height: visible ? implicitHeight : 0
            text: qsTr("Send to…")
        }
        HicsMenuItem {
            onTriggered: root.activeDirectoryModel.copySelectionFiles()
            actionId: "copy"
            commands: root.contextCommands
            symbol: "content_copy"
            objectName: "copyFilesAction"
            //: %1 is the number of selected entries.
            text: root.selectionCount > 1 ? qsTr("Copy (%1)").arg(Format.number(root.selectionCount)) : qsTr("Copy")
            enabled: root.activeDirectoryModel.selectedCount > 0 && !root.activeDirectoryModel.busy
        }
        HicsMenuItem {
            onTriggered: root.cutSelectedFiles()
            actionId: "cut"
            commands: root.contextCommands
            symbol: "content_cut"
            objectName: "cutFilesAction"
            text: qsTr("Cut", "verb")
            enabled: root.writableLocation && root.selectionCount > 0 &&
                     !root.activeDirectoryModel.busy
        }
        HicsMenuItem {
            onTriggered: root.requestPaste()
            actionId: "paste"
            commands: root.contextCommands
            symbol: "content_paste"
            objectName: "pasteFilesAction"
            text: qsTr("Paste")
            enabled: root.writableLocation && root.pasteEnabled
        }
        HicsMenu {
            objectName: "PasteAsMenu"
            actionId: "pasteAs"
            title: qsTr("Paste as")
            HicsMenuItem {
                onTriggered: root.pasteAsRequested("move")
                objectName: "pasteMoveAction"
                actionId: "pasteMove"
                text: qsTr("Move")
                symbol: "drive_file_move"
                enabled: root.writableLocation && root.pasteEnabled
            }
            HicsMenuItem {
                onTriggered: root.pasteAsRequested("copy")
                objectName: "pasteCopyAction"
                actionId: "pasteCopy"
                text: qsTr("Copy")
                symbol: "content_copy"
                enabled: root.writableLocation && root.pasteEnabled
            }
            HicsMenuItem {
                onTriggered: root.pasteAsRequested("link")
                objectName: "pasteLinkAction"
                actionId: "pasteLink"
                text: qsTr("Link")
                symbol: "link"
                enabled: root.writableLocation && root.pasteEnabled
            }
        }
        HicsMenuItem {
            onTriggered: {
                const model = root.activeDirectoryModel;
                const row = model.rowForIdentity(contextMenu.targetIdentity);
                if (row < 0 || !model.isDirectoryRow(row)) {
                    root.transferProblem(qsTr("The destination is unavailable."));
                    return;
                }
                root.pasteIntoRequested(model.rowUri(row), row, contextMenu.targetIdentity);
            }
            actionId: "pasteInto"
            commands: root.contextCommands
            height: visible ? implicitHeight : 0
            objectName: "pasteIntoFolderAction"
            text: qsTr("Paste into folder")
            symbol: "content_paste"
            visible: contextMenu.singleTarget && root.activeDirectoryModel.isDirectoryRow(
                         contextMenu.targetRow)
            enabled: visible && root.pasteEnabled && !root.activeDirectoryModel.refreshing
        }
        MenuSeparator {}
        HicsMenuItem {
            onTriggered: root.beginRename()
            actionId: "rename"
            commands: root.contextCommands
            symbol: "edit"
            objectName: "entryRenameAction"
            text: qsTr("Rename")
            enabled: root.writableLocation && root.selectionCount > 0 &&
                     !root.activeDirectoryModel.creatingDirectory
        }
        HicsMenuItem {
            onTriggered: root.beginGroupSelection()
            actionId: "groupSelection"
            commands: root.contextCommands
            symbol: "create_new_folder"
            objectName: "groupSelectionAction"
            text: qsTr("New folder with selection…")
            enabled: root.canGroupSelection
        }
        HicsMenuItem {
            onTriggered: root.moveToRequested()
            actionId: "moveTo"
            commands: root.contextCommands
            symbol: "drive_file_move"
            objectName: "moveToAction"
            text: qsTr("Move to…")
            enabled: root.writableLocation && root.activeDirectoryModel.selectedCount > 0 &&
                     !root.activeDirectoryModel.busy && !root.activeDirectoryModel.trashing
        }
        HicsMenu {
            objectName: "contextMenuTransferMenu"
            actionId: "transfer"
            title: qsTr("File actions")
            HicsMenuItem {
                onTriggered: root.copyToRequested()
                actionId: "copyTo"
                commands: root.contextCommands
                symbol: "file_copy"
                objectName: "copyToAction"
                text: qsTr("Copy to…")
                enabled: root.activeDirectoryModel.selectedCount > 0 &&
                         !root.activeDirectoryModel.busy
            }
            HicsMenuItem {
                onTriggered: root.beginNewFolder()
                actionId: "newFolder"
                commands: root.contextCommands
                symbol: "create_new_folder"
                text: qsTr("Create folder")
                enabled: root.writableLocation && !root.activeDirectoryModel.busy &&
                         !root.activeDirectoryModel.creatingDirectory
            }
            HicsMenuItem {
                onTriggered: root.activeDirectoryModel.copySelectionText(false)
                actionId: "copyPath"
                commands: root.contextCommands
                symbol: "link"
                text: qsTr("Copy path")
                enabled: root.activeDirectoryModel.selectedCount > 0 &&
                         !root.activeDirectoryModel.busy
            }
            HicsMenuItem {
                onTriggered: root.copySelectedUri()
                actionId: "copyUri"
                commands: root.contextCommands
                symbol: "link"
                text: qsTr("Copy URI")
                enabled: root.activeDirectoryModel.selectedCount > 0 &&
                         !root.activeDirectoryModel.busy
            }
            HicsMenuItem {
                onTriggered: root.activeDirectoryModel.copySelectionText(true)
                actionId: "copyName"
                commands: root.contextCommands
                symbol: "text_fields"
                text: qsTr("Copy name")
                enabled: root.activeDirectoryModel.selectedCount > 0 &&
                         !root.activeDirectoryModel.busy
            }
        }
        HicsMenu {
            objectName: "contextMenuSelectionMenu"
            actionId: "selection"
            title: qsTr("Selection")
            HicsMenuItem {
                onTriggered: root.selectAllVisible()
                actionId: "all"
                commands: root.contextCommands
                symbol: "select_all"
                text: qsTr("Select all")
            }
            HicsMenuItem {
                onTriggered: root.activeDirectoryModel.invertSelection()
                actionId: "invert"
                commands: root.contextCommands
                symbol: "flip_to_back"
                text: qsTr("Invert selection")
                enabled: root.activeDirectoryModel.count > 0 && !root.activeDirectoryModel.busy
            }
            HicsMenuItem {
                onTriggered: root.clearVisibleSelection()
                actionId: "clear"
                commands: root.contextCommands
                symbol: "deselect"
                text: qsTr("Deselect")
                enabled: root.retainedSelectionCount > 0
            }
        }
        MenuSeparator {}
        HicsMenuItem {
            onTriggered: root.requestTrash()
            actionId: "trash"
            commands: root.contextCommands
            symbol: "delete"
            objectName: "trashAction"
            text: qsTr("Move to trash")
            enabled: root.writableLocation && root.activeDirectoryModel.selectedCount > 0 &&
                     !root.activeDirectoryModel.busy && !root.activeDirectoryModel.trashing
        }
        HicsMenuItem {
            onTriggered: root.permanentDeleteRequested()
            actionId: "deletePermanent"
            commands: root.contextCommands
            symbol: "delete_forever"
            objectName: "deletePermanentlyAction"
            // Permanent removal is never the default action (REQ-OPS-062): it asks
            // for explicit confirmation and lists the objects.
            text: qsTr("Delete permanently…")
            enabled: root.writableLocation && root.activeDirectoryModel.selectedCount > 0 &&
                     !root.activeDirectoryModel.busy && !root.activeDirectoryModel.trashing
        }
        MenuSeparator {}
        HicsMenuItem {
            onTriggered: root.propertiesRequested(contextMenu.targetRow)
            actionId: "properties"
            commands: root.contextCommands
            symbol: "info"
            text: qsTr("Properties")
            enabled: contextMenu.singleTarget
        }
    }
    Connections {
        function onCreatingDirectoryChanged() {
            const owner = root.entryEditOwner;
            if (!owner)
                return;
            if (owner.creatingDirectory)
                root.entryCompletionInputRevision = root.externalInputRevision;
            if (!owner.creatingDirectory)
                Qt.callLater(() => {
                    if (owner)
                        owner.flushRefresh();
                });
            if (!root.entryEditOwner.creatingDirectory &&
                    !root.entryEditOwner.creationError.length) {
                root.finishEntryEdit();
            } else if (!root.entryEditOwner.creatingDirectory && root.newFolderEditing) {
                root.renameAdvance = null;
                creationEditor.focusAfterError();
            }
        }
        function onEntryEditFinished() {
            root.finishEntryEdit(true);
        }
        function onRenameCommitted(sourceUri, targetUri) {
            root.remapRenameAdvance(sourceUri, targetUri);
        }
        function onRefreshApplied() {
            renameContinuation.restart();
        }
        function onSortApplied() {
            renameContinuation.restart();
        }
        function onTreeRowsChanged() {
            renameContinuation.restart();
        }
        function onBusyChanged() {
            renameContinuation.restart();
        }
        function onRefreshingChanged() {
            renameContinuation.restart();
        }
        function onSortingChanged() {
            renameContinuation.restart();
        }
        function onCreationErrorChanged() {
            if (root.entryEditOwner && root.entryEditOwner.creationError.length) {
                root.renameAdvance = null;
                creationEditor.focusAfterError();
            }
        }
        function onDirectoryCreated(row) {
            if (root.renameAdvance)
                return;
            if (root.entryEditOwner !== root.activeDirectoryModel)
                return;
            ++root.zoomGeneration;
            if ((root.columnsActive || root.galleryActive) && loader.item) {
                loader.item.completeEntryEdit(root.entryEditOwner, row);
                return;
            }
            // Native views batch structural changes until layout. Settle them
            // before publishing this checked URI/identity result, even when its
            // row equals the cursor value before the model changed.
            if (loader.item)
                loader.item.forceLayout();
            root.currentIndex = row;
            if (loader.item)
                loader.item.positionViewAtIndex(row, ListView.Contain);
        }
        target: root.entryEditOwner
    }
    Connections {
        // dataChanged includes our own selection preview; only structural
        // about-to signals invalidate the row indices used by the gesture.
        function onFilterAboutToApply() {
            root.filterCursorAnchor = null;
            if (root.treeActive || root.columnsActive || root.galleryActive || !loader.item)
                return;
            const owner = root.activeDirectoryModel;
            if (owner.busy || owner.refreshing || owner.sorting)
                return;
            root.filterCursorAnchor = {
                owner: owner,
                viewport: loader.item,
                generation: root.viewGeneration,
                snapshot: owner.rowSourceSnapshot(root.currentIndex),
                scroll: root.scrollReceipt(loader.item)
            };
        }
        function onFilterStateChanged() {
            ++root.filterRevision;
            const anchor = root.filterCursorAnchor;
            root.filterCursorAnchor = null;
            if (!anchor || anchor.owner !== root.activeDirectoryModel || anchor.viewport
                    !== loader.item || anchor.generation !== root.viewGeneration || root.treeActive
                    || root.columnsActive || root.galleryActive || anchor.owner.busy
                    || anchor.owner.refreshing || anchor.owner.sorting
                    || anchor.owner.filterError.length)
                return;
            // Resolve only the pre-publication receipt: a retained selection may be
            // off projection, and a numeric fallback could target a different file.
            const row = anchor.snapshot.length ? Math.max(-1, anchor.owner.rowForSourceSnapshot(
                                                              anchor.snapshot)) : -1;
            root.currentIndex = row;
            anchor.viewport.currentIndex = row;
            root.restoreScroll(anchor.viewport, anchor.scroll);
        }
        function onModelAboutToBeReset() {
            fileTarget.invalidateTarget();
            root.cancelBand();
        }
        function onLayoutAboutToBeChanged() {
            fileTarget.invalidateTarget();
            root.cancelBand();
        }
        function onRowsAboutToBeInserted() {
            fileTarget.invalidateTarget();
            root.cancelBand();
        }
        function onRowsAboutToBeRemoved() {
            fileTarget.invalidateTarget();
            root.cancelBand();
        }
        function onRowsAboutToBeMoved() {
            fileTarget.invalidateTarget();
            root.cancelBand();
        }
        function onLocationChanged() {
            root.cancelPendingOpen(false);
            backgroundMenu.item?.close();
            entryMenu.item?.close();
            ++root.zoomGeneration;
            root.clearTypeAhead();
            root.reloadColumnWidths();
            if (!root.activeDirectoryModel.creatingDirectory)
                root.newFolderEditing = false;
        }
        function onCountChanged() {
            // A background refresh changes the row count. Closing the menu here starts an
            // exit transition, and when that transition finishes Qt hands the focus back to
            // the row list — even though an editor has taken the keyboard meanwhile
            // (REQ-KBD-021). While a name is being typed the menu is inert, so leave it
            // alone and let the editor keep the focus.
            if (entryMenu.item?.opened && !root.newFolderEditing)
                entryMenu.item?.close();
            if (!root.activeDirectoryModel.refreshing) {
                ++root.zoomGeneration;
                root.clearTypeAhead();
            }
        }
        function onBusyChanged() {
            if (root.activeDirectoryModel.busy)
                root.cancelPendingOpen(false);
            else
                root.activeDirectoryModel.flushRefresh();
        }
        function onRefreshingChanged() {
            if (root.activeDirectoryModel.refreshing)
                root.cancelPendingOpen(false);
            else
                root.activeDirectoryModel.flushRefresh();
        }
        function onSortAboutToApply() {
            root.cancelBand();
            root.captureRefreshAnchor();
        }
        function onSortApplied() {
            root.restoreRefreshAnchor();
        }
        function onRefreshAboutToApply() {
            root.cancelBand();
            root.captureRefreshAnchor();
        }
        function onRefreshApplied() {
            ++root.detailRevision;
            const menu = entryMenu.item;
            if (menu) {
                menu.refreshRevision = (menu.refreshRevision + 1) % 1048576;
                if (menu.visible && menu.targetRow < 0)
                    menu.close();
            }
            root.restoreRefreshAnchor();
            // A read epoch can cancel an in-flight query. Retry the current live input,
            // without extending its expiry on every background filesystem event.
            if (typeInput.text.length && (root.activeDirectoryModel.typeAheadSearching ||
                                          !root.activeDirectoryModel.typeAheadMatch.length
                                          || root.activeDirectoryModel.typeAheadError.length))
                root.searchPrefix(root.typeAheadIncludeCurrent, false, root.typeAheadReverse);
        }
        function onSortingChanged() {
            if (root.activeDirectoryModel.sorting) {
                root.cancelPendingOpen(false);
                root.clearTypeAhead();
            } else
                root.activeDirectoryModel.flushRefresh();
        }
        function onTypeAheadFound(row) {
            if (!root.activeFocus || typeInput.inputMethodComposing || !typeInput.text.length)
                return;
            const previous = root.refreshMatchIdentity;
            root.refreshMatchIdentity = "";
            if (previous.length && row === root.currentIndex
                    && root.activeDirectoryModel.rowIdentity(row) === previous)
                return;
            ++root.zoomGeneration;
            root.currentIndex = row;
            if (loader.item)
                loader.item.positionViewAtIndex(row, ListView.Contain);
        }
        target: root.activeDirectoryModel
    }
    // SelectionContext already maintains the 16 selections per pane. Keep
    // only cursor and leading-item observations here. Listing IDs expire on
    // navigation, so restore by URI plus observed identity, never row number.
    required property HM.MotionHost motionStage
    // The flight uses window coordinates. Its old bounds can cover another
    // pane when a split opens before the folder transition has finished.
    function invalidateFolderFlight() {
        if (folderFlight) {
            folderFlight.departure = null;
            if (folderFlight.running)
                folderFlight.reset();
        }
    }
    onWidthChanged: invalidateFolderFlight()
    // Clearing the selection can collapse the footer during navigation.
    // Follow the laid-out viewport before sampling instead of snapping.
    onHeightChanged: if (height <= 0) invalidateFolderFlight()
    Connections {
        target: flight.running ? root.motionStage : null
        function onBeforeMotionSample(): void {
            const pane = root.returnViewport();
            if (!pane || pane.height <= 0) {
                root.invalidateFolderFlight();
                return;
            }
            const bounds = pane.mapToItem(null, Qt.rect(0, 0, pane.width, pane.height));
            if (bounds !== flight.targetRect)
                flight.targetRect = bounds;
        }
    }
    onXChanged: invalidateFolderFlight()
    onYChanged: invalidateFolderFlight()
    onVisibleChanged: if (!visible) invalidateFolderFlight()

    readonly property HM.MotionMorph folderFlight: HM.MotionMorph {
        id: flight
        host: root.motionStage
        motionKey: ""
        cornerProfile: Qt.point(Theme.small, 0)
        surfaceColor: Theme.surface
        contentMode: HM.MotionMorph.Contain
        // The list recycles its delegates on navigation. Sample only the
        // destination viewport on entry and the restored row on return.
        property string enteringName: ""
        property Item restoredRow: null
        onRunningChanged: if (!running) restoredRow = null
        content: Item {
            width: flight.windowRect.width
            height: flight.windowRect.height
            ShaderEffectSource {
                anchors.horizontalCenter: parent.horizontalCenter
                width: parent.width
                height: sourceItem && sourceItem.width > 0 ? width * sourceItem.height / sourceItem.width : 0
                y: flight.expanded ? 0 : (parent.height - height) / 2
                sourceItem: flight.expanded ? root.returnViewport() : flight.restoredRow
                hideSource: true
                smooth: true
                opacity: flight.expanded ? flight.blend : 1 - flight.blend
            }
            // Keep the source caption at its normal size while the first
            // rows arrive, even when the new viewport is still empty.
            Row {
                visible: flight.expanded
                opacity: 1 - flight.blend
                anchors.verticalCenter: parent.verticalCenter
                x: Theme.rowInset
                spacing: root.columnGap
                MaterialIcon {
                    id: enteringGlyph
                    symbol: "folder"
                    filled: true
                    color: Theme.primary
                    font.pixelSize: root.listGlyphSize
                    anchors.verticalCenter: parent.verticalCenter
                }
                Label {
                    text: flight.enteringName
                    textFormat: Text.PlainText
                    width: Math.min(implicitWidth, Math.max(0, flight.windowRect.width - enteringGlyph.width - root.columnGap - 2 * Theme.rowInset))
                    color: Theme.onSurface
                    elide: Text.ElideMiddle
                    anchors.verticalCenter: parent.verticalCenter
                }
            }
        }
        property string locationKey: ""
        property var departure: null

        function card() {
            const pane = root.returnViewport();
            const row = root.treeActive && pane ? pane.currentIndex : root.currentIndex;
            if (!pane || row < 0 || !root.visible || root.activeDirectoryModel !== root.directoryModel)
                return null;
            const treeRow = root.treeActive ? pane.rows[row] : null;
            const model = root.directoryModel;
            if (root.treeActive ? !treeRow?.directory : row >= model.count || !model.isDirectoryRow(row))
                return null;
            const item = pane.itemAtIndex(row);
            if (!item || !item.visible || !item.opacity)
                return null;
            const bounds = pane.mapToItem(null, Qt.rect(0, 0, pane.width, pane.height));
            const rect = item.mapToItem(null, Qt.rect(0, 0, item.width, item.height));
            const x = Math.max(bounds.x, rect.x);
            const y = Math.max(bounds.y, rect.y);
            const w = Math.min(bounds.right, rect.right) - x;
            const h = Math.min(bounds.bottom, rect.bottom) - y;
            if (!(w > 0 && h > 0))
                return null;
            return {key: treeRow ? treeRow.uri : model.rowUri(row),
                    name: treeRow ? treeRow.name : model.rowName(row), item: item,
                    box: Qt.rect(x, y, w, h), area: bounds};
        }
        function travel(card, entering) {
            if (root.externalModalOpen)
                return;
            motionKey = "";
            expanded = !entering;
            sourceRect = card.box;
            targetRect = card.area;
            enteringName = entering ? card.name : "";
            motionKey = card.key;
            restoredRow = entering ? null : card.item;
            expanded = entering;
        }
        function navigate(key) {
            const start = departure;
            departure = null;
            motionKey = "";
            locationKey = key;
            if (start && start.key === key)
                travel(start, true);
        }
        function restored(pending) {
            if (pending.input !== root.externalInputRevision || locationKey !== pending.receipt.key)
                return;
            const end = card();
            if (end && end.key === pending.child)
                travel(end, false);
        }
    }
    property var returnHistory: []
    property var pendingReturn: null
    function returnViewport() {
        if (columnsActive || !loader.item)
            return null; // Columns own a separate per-URI cache.
        if (treeActive)
            return readyTreeItem;
        return galleryActive ? loader.item.renameViewport : loader.item.viewport;
    }
    function rememberDirectory() {
        const owner = directoryModel;
        const pane = returnViewport();
        if (!pane || owner !== activeDirectoryModel)
            return;
        const key = owner.canonicalLocation(owner.location);
        if (!key.length)
            return;
        const snapshot = row => treeActive ? (pane.rows[row]?.sourceSnapshot || "") : owner.rowSourceSnapshot(
                                                 row);
        const x = pane.contentX;
        const y = pane.contentY;
        let first = -1;
        for (let gap = 1; first < 0 && gap <= Math.max(10, pane.spacing || 0) + 1; ++gap) {
            first = pane.indexAt(x + (iconsActive ? cellWidth / 2 : gap), y + gap);
        }
        const item = first >= 0 ? pane.itemAtIndex(first) : null;
        const receipt = {
            key: key,
            mode: mode,
            cursor: snapshot(treeActive ? pane.currentIndex : currentIndex),
            first: item ? snapshot(first) : "",
            offset: item ? (galleryActive ? item.x - x : item.y - y) : 0
        };
        returnHistory = [receipt].concat(returnHistory.filter(item => item.key !== key).slice(0,
                                                                                              16));

    }
    function prioritizeVisibleMetadata() {
        const pane = returnViewport();
        if (!pane || !activeDirectoryModel || (!iconsActive && mode !== "list"))
            return;
        const x = pane.contentX + (iconsActive ? cellWidth / 2 : 1);
        for (let gap = 1; gap <= rowHeight; gap += 4) {
            const row = pane.indexAt(x, pane.contentY + gap);
            if (row >= 0) {
                activeDirectoryModel.prioritizeMetadata(row);
                return;
            }
        }
    }
    function restoreDirectoryHistory() {
        const owner = directoryModel;
        const pending = pendingReturn;
        const pane = returnViewport();
        if (!pending || !pane || owner !== activeDirectoryModel || owner.busy || owner.refreshing
                || owner.sorting)
            return;
        pendingReturn = null;
        const saved = pending.receipt;
        if (pending.input !== externalInputRevision || pendingSearchHit || saved.mode !== mode
                || saved.key !== owner.canonicalLocation(owner.location))
            return;
        if (treeActive && pane.rows.some(item => item.loading)) {
            pendingReturn = pending;
            return;
        }
        const lookup = data => !data ? -1 : treeActive ? pane.rows.findIndex(row => row.sourceSnapshot
                                                                                    === data) :
                                                         owner.rowForSourceSnapshot(data);
        // Apply pending reset/insert notifications before choosing the current
        // row. Otherwise ListView may still install its default row zero.
        if (!treeActive && !galleryActive)
            pane.forceLayout();
        const cursor = lookup(saved.cursor);
        const first = lookup(saved.first);
        // -1 is the model's retry signal while a projection is being
        // installed. Never retry a missing or replaced source (-2).
        if (!treeActive && saved.cursor && cursor === -1) {
            pendingReturn = pending;
            return;
        }
        if (cursor >= 0) {
            if (treeActive)
                pane.currentUri = pane.rows[cursor].uri;
            else
                currentIndex = cursor;
            pane.currentIndex = cursor;
            // Resolve the destination only after the saved scroll has been applied.
            if (pending.child)
                Qt.callLater(flight.restored, pending);
        }
        if (first < 0)
            return;
        if (!treeActive && !galleryActive) {
            restoreScroll(pane, {
                              id: owner.rowIdentity(first),
                              offset: saved.offset
                          });
            return;
        }
        pane.forceLayout();
        pane.positionViewAtIndex(first, ListView.Beginning);
        pane.forceLayout();
        const item = pane.itemAtIndex(first);
        if (!item)
            return;
        if (galleryActive) {
            const end = pane.originX + Math.max(0, pane.contentWidth - pane.width);
            pane.contentX = Math.max(pane.originX, Math.min(end, item.x - saved.offset));
        } else {
            const end = pane.originY + Math.max(0, pane.contentHeight - pane.height);
            pane.contentY = Math.max(pane.originY, Math.min(end, item.y - saved.offset));
        }
    }
    Connections {
        function onLeavingDirectory() {
            root.refreshAnchor = null;
            ++root.zoomGeneration;
            flight.departure = flight.card();
            root.rememberDirectory();
        }
        function onLocationChanged() {
            root.pendingReturn = null;
            const key = root.directoryModel.canonicalLocation(root.directoryModel.location);
            const child = flight.locationKey;
            flight.navigate(key);
            const receipt = root.returnHistory.find(item => item.key === key);
            if (!receipt || root.pendingSearchHit)
                return;
            root.pendingReturn = {
                receipt: receipt,
                child: child,
                input: root.externalInputRevision
            };
        }
        function onBusyChanged() {
            if (root.directoryModel.busy || !root.pendingReturn)
                return;
            if (root.directoryModel.error.length || root.directoryModel.creatingDirectory)
                root.pendingReturn = null;
            else
                Qt.callLater(root.restoreDirectoryHistory);
        }
        function onSortingChanged() {
            if (root.pendingReturn && !root.directoryModel.sorting)
                Qt.callLater(root.restoreDirectoryHistory);
        }
        function onFilterStateChanged() {
            if (root.pendingReturn)
                Qt.callLater(root.restoreDirectoryHistory);
        }
        function onTreeRowsChanged() {
            if (root.pendingReturn)
                Qt.callLater(root.restoreDirectoryHistory);
        }
        function onRefreshingChanged() {
            if (root.pendingReturn)
                Qt.callLater(root.restoreDirectoryHistory);
        }
        target: root.directoryModel
    }
    property var refreshAnchor: null
    function captureRefreshAnchor() {
        // Tree and Columns own their identity-based cursor/scroll restoration.
        // An early refresh can see the temporary row zero during navigation.
        // The saved destination receipt takes precedence over that row.
        if (pendingReturn || pendingSearchHit || treeActive || columnsActive || galleryActive) {
            refreshAnchor = null;
            return;
        }
        const viewport = loader.item;
        if (!viewport)
            return;
        refreshAnchor = {
            cursor: activeDirectoryModel.rowIdentity(currentIndex),
            oldCursor: currentIndex,
            scroll: scrollReceipt(viewport),
            mode: viewGeneration
        };
    }
    function scrollReceipt(viewport) {
        let first = -1;
        for (let delta = 1; delta <= 10 && first < 0; ++delta)
            first = viewport.indexAt(viewport.contentX + (iconsActive ? cellWidth / 2 : 1),
                                     viewport.contentY + delta);
        const item = first >= 0 ? viewport.itemAtIndex(first) : null;
        return item ? {
                          id: activeDirectoryModel.rowIdentity(first),
                          offset: item.y - viewport.contentY
                      } : null;
    }
    function restoreScroll(viewport, receipt) {
        if (!receipt)
            return;
        const first = activeDirectoryModel.rowForIdentity(receipt.id);
        // A vanished anchor cannot authorize restoring an unrelated pixel position.
        if (first < 0)
            return;
        viewport.forceLayout();
        viewport.positionViewAtIndex(first, ListView.Beginning);
        viewport.forceLayout();
        const item = viewport.itemAtIndex(first);
        if (!item)
            return;
        const bottom = viewport.originY + Math.max(0, viewport.contentHeight - viewport.height);
        viewport.contentY = Math.max(viewport.originY, Math.min(bottom, item.y - receipt.offset));
    }
    function restoreRefreshAnchor() {
        const anchor = refreshAnchor;
        refreshAnchor = null;
        if (!anchor || treeActive || columnsActive || galleryActive)
            return;
        const generation = ++zoomGeneration;
        const row = activeDirectoryModel.rowForIdentity(anchor.cursor);
        currentIndex = row >= 0 ? row : Math.min(anchor.oldCursor, activeDirectoryModel.count - 1);
        Qt.callLater(() => {
            if (generation !== zoomGeneration || anchor.mode !== viewGeneration || treeActive
                    || columnsActive || galleryActive || !loader.item)
                return;
            const viewport = loader.item;
            viewport.currentIndex = currentIndex;
            restoreScroll(viewport, anchor.scroll);
        });
    }
    /// One place that performs the switch, whatever the target mode.
    function revealCompactCursor() {
        if (!icons || !loader.item || currentIndex < 0)
            return;
        loader.item.forceLayout();
        loader.item.positionViewAtIndex(currentIndex, ListView.Contain);
    }
    onCompactRowsPerColumnChanged: if (compactGrid) Qt.callLater(revealCompactCursor)
    onModeChanged: {
        if (mode !== "icons")
            compactRequested = false;
        resetVim();
        cancelPendingOpen(false);
        clearTypeAhead();
        const generation = ++viewGeneration;
        switching = true;
        Qt.callLater(() => {
            if (generation !== viewGeneration)
                return;
            const index = currentIndex;
            if (loader.item && !treeActive && !columnsActive && !galleryActive) {
                loader.item.forceLayout();
                loader.item.currentIndex = index;
                if (index >= 0)
                    loader.item.positionViewAtIndex(index, ListView.Contain);
            }
            switching = false;
            // A newer popup, field or pane owns its focus. The menu's guarded
            // onClosed handles explicit return after a pointer mode choice.
            if (root.activeFocus && !root.externalModalOpen && !root.newFolderEditing &&
                    !root.renamingEntry)
                focusContent();
            modeReady();
        });
    }
    function selectionModifiers(modifiers) {
        return ((modifiers & Qt.ControlModifier) ? 1 : 0) | ((modifiers & Qt.ShiftModifier) ? 2 :
                                                                                              0);
    }
    // Preserve a Ctrl+Space set while navigating until a new selection replaces it.
    property var keyboardSetRevision: null
    // Input modality only affects painting. AT and key routing retain the cursor.
    property bool pointerSelection: false
    function moveCursor(target, modifiers) {
        if (vimBlockStart >= 0) {
            if (modifiers === Qt.NoModifier && root.Window.window?.vimMode && vimBlockRevision
                    === activeDirectoryModel.selectionRevision) {
                selectVimBlock(target);
                return;
            }
            vimBlockStart = -1;
        }
        if (keyboardSetRevision !== null) {
            if (modifiers === Qt.NoModifier && keyboardSetRevision
                    === activeDirectoryModel.selectionRevision)
                modifiers = Qt.ControlModifier;
            else
                keyboardSetRevision = null;
        }
        cancelRepresentationCursor();
        if (!activeDirectoryModel.count || activeDirectoryModel.busy || switching)
            return;
        clearTypeAhead();
        const jumpOwner = root.Window.window;
        if (jumpOwner && jumpOwner.vimMode && !jumpOwner.secondaryActive && currentIndex >= 0)
            jumpOwner.rememberJump(activeDirectoryModel.rowUri(currentIndex));
        if (modifiers & Qt.ShiftModifier)
            activeDirectoryModel.anchorRange(cursorRow);
        currentIndex = currentIndex < 0 && !(modifiers & Qt.ShiftModifier) ? 0 : Math.max(0,
                                                                                          Math.min(activeDirectoryModel.count
                                                                                                   - 1, target));
        if (!(modifiers & Qt.ControlModifier) || (modifiers & Qt.ShiftModifier))
            activeDirectoryModel.selectRow(currentIndex, selectionModifiers(modifiers));
        else
            activeDirectoryModel.moveSelectionCursor(currentIndex);
        if (jumpOwner && jumpOwner.vimMode && !jumpOwner.secondaryActive)
            jumpOwner.rememberJump(activeDirectoryModel.rowUri(currentIndex));
        if (loader.item) {
            loader.item.positionViewAtIndex(currentIndex, ListView.Contain);
            // Revealing the selection footer can invalidate the first Contain
            // while ListView is laying out a distant keyboard destination.
            if (mode === "list" && !treeActive && !columnsActive && !galleryActive) {
                const pane = loader.item.viewport;
                const row = currentIndex;
                const input = externalInputRevision;
                const generation = zoomGeneration;
                Qt.callLater(() => {
                    if (!pane || !loader.item || pane !== loader.item.viewport || row !== currentIndex
                            || generation !== zoomGeneration || input !== externalInputRevision
                            || pane.moving || pane.dragging || !root.activeFocus)
                        return;
                    pane.forceLayout();
                    // ListView retains currentItem outside its delegate cache,
                    // where itemAtIndex(row) can already be null.
                    const item = pane.currentItem;
                    if (!item || pane.currentIndex !== row)
                        return;
                    const top = item.y;
                    const bottom = top + item.height - pane.height;
                    if (top < pane.contentY || bottom > pane.contentY) {
                        const limit = pane.originY + Math.max(0, pane.contentHeight - pane.height);
                        const next = top < pane.contentY ? top : bottom;
                        pane.contentY = Math.max(pane.originY, Math.min(next, limit));
                    }
                });
            }
        }
    }
    function containVisibleCursorAfterShrink(viewport, previousHeight) {
        if (previousHeight <= 0 || viewport.height >= previousHeight || !root.activeFocus
                || root.switching || root.activeDirectoryModel.busy
                || root.activeDirectoryModel.refreshing)
            return;
        const item = viewport.currentItem;
        // Preserve a cursor that was visible before footer/layout shrink. A
        // manually scrolled-away cursor must not pull the viewport back to it.
        if (!item || item.y < viewport.contentY - 1 || item.y + item.height > viewport.contentY
                + previousHeight + 1)
            return;
        viewport.forceLayout();
        viewport.positionViewAtIndex(root.currentIndex, ListView.Contain);
    }
    onCurrentIndexChanged: if (!root.columnsActive && !root.treeActive && loader.item
                                   && loader.item.currentIndex !== currentIndex)
                               loader.item.currentIndex = currentIndex
    property string appliedLocation: ""
    function startFreshTab() {
        cancelPendingOpen(false);
        clearTypeAhead();
        currentIndex = -1;
        if (loader.item && loader.item.count > 0)
            loader.item.positionViewAtIndex(0, ListView.Beginning);
        Qt.callLater(root.applyPreferredMode);
    }
    function applyPreferredMode() {
        if (!directoryModel || directoryModel.busy || !directoryModel.location.length
                || appliedLocation === directoryModel.location)
            return;
        appliedLocation = directoryModel.location;
        const preferred = directoryModel.preferredMode();
        if (preferred.length)
            setMode(preferred);
    }
    Component.onCompleted: {
        reloadColumnWidths();
        Qt.callLater(root.applyPreferredMode);
    }
    // M06: a live texture displays the sole input/model projection. On replacement
    // its last rendered texture freezes; the second slot displays the new projection.
    // Recursive rendering is off: these layers never request idle animation frames.
    property bool softwareDirectRendering: false
    readonly property bool viewEffectsVisible: visible && width > 0 && height > 0
                                               && Motion.viewDuration > 0 &&
                                               // Software ShaderEffectSource can produce an opaque black viewport
                                               // on scaled displays. Render the live surface directly in that case.
                                               !(GraphicsInfo.api === GraphicsInfo.Software && (
                                                     softwareDirectRendering
                                                     || Screen.devicePixelRatio > 1))
                                               && root.Window.window && root.Window.window.visible
                                               && root.Window.window.visibility !== Window.Minimized
    property int activeViewTexture: 0
    property int outgoingViewTexture: -1
    property real outgoingViewOpacity: 0
    function finishViewCrossfade() {
        viewCrossfade.stop();
        outgoingViewTexture = -1;
        outgoingViewOpacity = 0;
    }
    function beginViewCrossfade() {
        if (!viewEffectsVisible) {
            finishViewCrossfade();
            return;
        }
        // A burst changes the underlying projection immediately and keeps the current
        // alpha. It neither restarts the old image at 1 nor queues obsolete modes.
        if (outgoingViewTexture >= 0)
            return;
        const slot = activeViewTexture === 0 ? viewTexture0 : viewTexture1;
        if (!slot.item || !slot.item.textureReady)
            return;
        outgoingViewTexture = activeViewTexture;
        activeViewTexture = 1 - activeViewTexture;
        outgoingViewOpacity = 1;
        viewCrossfade.start();
    }
    onViewEffectsVisibleChanged: if (!viewEffectsVisible)
                                     finishViewCrossfade()
    NumberAnimation {
        id: viewCrossfade
        onFinished: root.finishViewCrossfade()
        objectName: "viewContentCrossfade"
        target: root
        property: "outgoingViewOpacity"
        from: 1
        to: 0
        duration: Motion.viewDuration
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Motion.viewCurve
    }
    Loader {
        id: viewTexture0
        property int textureIndex: 0
        onLoaded: item.textureIndex = textureIndex
        objectName: "viewTextureSlot0"
        active: root.viewEffectsVisible && (root.activeViewTexture === 0
                                            || root.outgoingViewTexture === 0)
        anchors.fill: parent
        z: root.outgoingViewTexture === textureIndex ? 1 : 0
        sourceComponent: viewTextureComponent
    }
    Loader {
        id: viewTexture1
        property int textureIndex: 1
        onLoaded: item.textureIndex = textureIndex
        objectName: "viewTextureSlot1"
        active: root.viewEffectsVisible && (root.activeViewTexture === 1
                                            || root.outgoingViewTexture === 1)
        anchors.fill: parent
        z: root.outgoingViewTexture === textureIndex ? 1 : 0
        sourceComponent: viewTextureComponent
    }
    Component {
        id: viewTextureComponent
        ShaderEffectSource {
            property int textureIndex: 0
            property bool textureReady: false
            // Initial scheduled capture confirms a rendered frame exists before freeze.
            onScheduledUpdateCompleted: textureReady = true
            objectName: root.outgoingViewTexture === textureIndex ? "viewOutgoingSnapshot" :
                                                                    "viewLiveTexture"
            sourceItem: viewSurface
            hideSource: true
            live: root.activeViewTexture === textureIndex
            recursive: false
            enabled: false
            Accessible.ignored: true
            z: live ? 0 : 1
            opacity: root.outgoingViewTexture === textureIndex ? root.outgoingViewOpacity : 1
        }
    }
    Item {
        id: viewSurface
        objectName: "viewContentSurface"
        anchors.fill: parent
        // Match the ApplicationWindow canvas. Opaque snapshots allow source-over
        // fading without dimming overlapping glyphs or exposing the live old view.
        Rectangle {
            anchors.fill: parent
            color: Theme.surface
            z: -2
        }
        Rectangle {
            id: paneHeading
            objectName: "paneHeading"
            width: parent.width
            height: root.splitPane ? fullTable.implicitHeight : 0
            visible: root.splitPane
            color: root.paneActive ? Theme.primaryContainer : Theme.surface
            Label {
                objectName: "panePath"
                anchors.left: parent.left
                anchors.leftMargin: Theme.rowInset
                anchors.right: fullTable.left
                height: parent.height
                verticalAlignment: Text.AlignVCenter
                text: Format.displayLocation(root.activeLocation)
                textFormat: Text.PlainText
                elide: Text.ElideMiddle
                font.pixelSize: Theme.fontNormal
                font.bold: root.paneActive
                color: root.paneActive ? Theme.onPrimaryContainer : Theme.onSurface
                TapHandler {
                    onTapped: root.focusContent()
                }
            }
            ToolbarButton {
                id: fullTable
                objectName: "fullSplitTable"
                anchors.right: parent.right
                visible: root.mode === "list" && !root.providerActive
                width: visible ? implicitWidth : 0
                symbol: "view_column"
                checkable: true
                toolTipText: qsTr("Show all columns with horizontal scrolling")
                Accessible.name: toolTipText
            }
        }
        // The list view carries a column header (REQ-VIEW-032); the icon grid has none.
        ListHeader {
            id: listHeader
            function showHeaderColumns(owner: Item, x: real, y: real): void {
                root.activated();
                owner.forceActiveFocus(Qt.PopupFocusReason);
                headerMenu.active = true;
                headerMenu.item.exitFocusTarget = owner;
                headerMenu.item.popup(listHeader, x, y);
            }
            Keys.onPressed: event => {
                if (event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && event.modifiers === Qt.ShiftModifier)) {
                    const owner = listHeader.Window.window.activeFocusItem;
                    const point = owner.mapToItem(listHeader, 0, owner.height);
                    showHeaderColumns(owner, point.x, point.y);
                    event.accepted = true;
                }
            }
            providerColumns: root.providerColumns
            providerWidth: root.providerWidth
            onColumnWidthsChanged: widths => {
                // The rows read this same value, so a resize moves the cells with the header
                // (REQ-VIEW-031) instead of leaving them on their built-in defaults.
                root.columnWidths = widths;
                root.activeDirectoryModel.setColumnWidths(JSON.stringify(widths));
            }
            onAutoFitRequested: index => {
                const estimated = root.activeDirectoryModel.autoFitColumn(index);
                if (estimated > 0)
                    listHeader.setColumnWidth(index, estimated);
            }
            paneFrameRadius: root.paneFrameRadius
            objectName: "listHeaderHost"
            anchors.topMargin: paneHeading.height
            anchors.top: parent.top
            anchors.left: parent.left
            anchors.right: parent.right
            // In a short name-only pane the redundant heading can consume the last row.
            visible: root.mode === "list" && !(root.adaptiveTable && !root.sizeColumnWidth
                     && root.height < paneHeading.height + implicitHeight + Theme.scaled(60))
            height: visible ? implicitHeight : 0
            directoryModel: root.directoryModel
            // One source of truth for column widths: the header and the rows both read
            // `root.columnWidths`, so a resize moves them together instead of leaving the
            // header on the new width and the cells on their old built-in defaults.
            widths: root.columnWidths
            columnGap: root.columnGap
            handleWidth: root.resizeGap
            propertyWidth: root.propertyWidth
            propertyHeading: root.propertyHeading
            propertyNumeric: root.propertyNumeric
            ownerWidth: root.ownerWidth
            targetWidth: root.targetWidth
            nameWidth: root.detailsNameWidth
            iconWidth: root.rowIconWidth
            contentWidth: root.detailsContentWidth
            contentX: loader.item && root.mode === "list" ? loader.item.contentX : 0
            columnDefaults: [root.sizeColumnWidth, root.modifiedColumnWidth, root.typeColumnWidth]
            TapHandler {
                onTapped: point => {
                    let owner = listHeader;
                    let hit = listHeader;
                    while (hit) {
                        if (hit.activeFocusOnTab)
                            owner = hit;
                        const p = hit.mapFromItem(listHeader, point.position);
                        hit = hit.childAt(p.x, p.y);
                    }
                    listHeader.showHeaderColumns(owner, point.position.x, point.position.y);
                }
                acceptedButtons: Qt.RightButton
            }
            Loader {
                id: headerMenu
                active: false
                sourceComponent: HicsMenu {
                    objectName: "headerColumnsMenu"
                    HicsMenuItem {
                        onTriggered: root.toggleDetailColumn(1)
                        objectName: "headerOwners"
                        symbol: "person"
                        text: qsTranslate("HicsFileManager", "Owner column")
                        checkable: true
                        checked: root.showOwners
                        enabled: !!root.activeDirectoryModel && !root.activeDirectoryModel.busy
                    }
                    HicsMenuItem {
                        onTriggered: root.toggleDetailColumn(2)
                        objectName: "headerTargets"
                        symbol: "link"
                        text: qsTranslate("HicsFileManager", "Link target column")
                        checkable: true
                        checked: root.showTargets
                        enabled: !!root.activeDirectoryModel && !root.activeDirectoryModel.busy
                    }
                }
            }
        }
        Rectangle {
            id: groupStrip
            readonly property int folded: root.directoryModel.collapsedCount
            readonly property bool ready: !root.directoryModel.busy && !root.directoryModel.sorting
                                          && !root.directoryModel.refreshing &&
                                          !root.directoryModel.filterError.length
            readonly property var viewport: visible && loader.item ? loader.item.viewport : null
            property int revision: 0
            readonly property int firstRow: {
                if (!viewport || !viewport.count)
                    return -1;
                const x = viewport.contentX + viewport.width / 2;
                const y = Math.max(viewport.originY, viewport.contentY);
                const at = viewport.indexAt(x, y);
                return at >= 0 ? at : Math.max(0, viewport.indexAt(x, y + 3));
            }
            readonly property var info: {
                if (firstRow < 0 || !root.directoryModel.groupField)
                    return null;
                const revisionAtRead = revision;
                return JSON.parse(root.directoryModel.groupSummary(firstRow) || "null");
            }
            function title(data) {
                if (!data)
                    return "";
                if (data.kind === "folders")
                    return qsTr("Folders");
                if (data.kind === "untagged")
                    return qsTr("No tags");
                if (data.kind === "none")
                    return qsTr("No extension");
                if (data.label === null)
                    return qsTr("Not available");
                if (data.kind !== "size")
                    return data.label;
                const bounds = ["0", "1", "1000", "1000000", "1000000000"];
                const bucket = Number(data.label);
                if (bucket === 0)
                    return Format.dataSizeText("0");
                const low = Format.dataSizeText(bounds[bucket]);
                if (bucket === 4)
                    return "≥ " + low;
                return low + " – < " + Format.dataSizeText(bounds[bucket + 1]);
            }
            objectName: "folderGroupHeader"
            anchors.top: listHeader.bottom
            anchors.left: parent.left
            anchors.right: parent.right
            color: Theme.surfaceContainerHigh
            radius: Theme.radiusMedium
            visible: root.mode === "list" && root.directoryModel.groupField > 0 && (
                         root.directoryModel.count > 0 || folded > 0)
            height: visible ? Math.max(Theme.touchTargetSize, groupLabel.implicitHeight + 2 * Theme.spaceS) :
                              0

            ToolbarButton {
                id: collapse
                onClicked: root.directoryModel.foldGroup(groupStrip.firstRow)
                objectName: "collapseGroup"
                anchors.left: parent.left
                anchors.verticalCenter: parent.verticalCenter
                visible: groupStrip.firstRow >= 0
                enabled: groupStrip.ready && groupStrip.folded < 256
                compact: true
                symbol: "expand_less"
                text: qsTr("Collapse group")
                Accessible.name: text + " " + groupLabel.text
            }
            ToolbarButton {
                id: expand
                onClicked: root.directoryModel.foldGroup(-1)
                objectName: "expandGroup"
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                visible: groupStrip.folded > 0
                enabled: groupStrip.ready
                compact: true
                symbol: "expand_more"
                text: qsTr("Restore last group")
            }
            Connections {
                function onSortApplied() {
                    ++groupStrip.revision;
                }
                function onRefreshApplied() {
                    ++groupStrip.revision;
                }
                function onFilterStateChanged() {
                    ++groupStrip.revision;
                }
                function onCountChanged() {
                    ++groupStrip.revision;
                }
                target: groupStrip.visible ? root.directoryModel : null
            }
            Label {
                id: groupLabel
                objectName: "folderGroupTitle"
                anchors.verticalCenter: parent.verticalCenter
                anchors.left: collapse.visible ? collapse.right : parent.left
                anchors.right: groupCount.left
                anchors.margins: Theme.spaceM
                textFormat: Text.PlainText
                elide: Text.ElideRight
                text: groupStrip.info ? groupStrip.title(groupStrip.info) : qsTr("Collapsed groups")
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontSmall
                color: Theme.onSurface
                Accessible.name: text + " · " + groupCount.text
            }
            Label {
                id: groupCount
                objectName: "folderGroupCount"
                anchors.right: expand.visible ? expand.left : parent.right
                anchors.rightMargin: Theme.spaceM
                anchors.verticalCenter: parent.verticalCenter
                text: groupStrip.info ? Format.number(groupStrip.info.count) : Format.number(
                                            groupStrip.folded)
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontSmall
                color: Theme.onSurface
            }
        }
        /// REQ-A11Y-011: the tree's accessible container. Details publishes itself as the
        /// Table through `listHost` and the icon grid as the List through `gridHost`; the tree
        /// is a bare `ListView`, and `Accessible.role` on a `ListView` would replace its row
        /// children, so the container is a sibling `AccessibilityHost` that names the mode
        /// instead. It is created only in tree mode: the tree itself is never wrapped, because
        /// its delegate twisty must stay a direct child of the `ListView` for
        /// `delegateModel.itemsIndex` (a second tree anywhere inside the first would be in that
        /// scope, and opening a row would open the wrong tree).
        Loader {
            id: treeContainerLoader
            active: root.treeActive
            anchors.fill: parent
            sourceComponent: AccessibilityHost {
                id: treeContainer
                objectName: "viewAccessibilityHost"
                role: root.accessibilityContainerRole
                Accessible.name: root.accessibilityName
                Accessible.description: root.accessibilityDescription
                Accessible.focusable: true
                // The mode changes before Loader replaces the previous projection.
                // Only a ready FolderTree implements this viewport contract.
                viewport: root.readyTreeItem
            }
        }
        Rectangle {
            id: listingProgress
            objectName: "listingProgress"
            readonly property var owner: root.activeDirectoryModel
            readonly property bool manual: owner?.manualRefreshActive === true
            readonly property bool loading: manual || owner?.listingActive === true
            function cancel() {
                const target = owner;
                const refresh = manual;
                if (!target || !loading || root.externalModalOpen)
                    return;
                root.activated();
                root.forceActiveFocus(Qt.ShortcutFocusReason);
                if (target !== owner || refresh !== manual)
                    return;
                if (refresh && target.manualRefreshActive)
                    target.cancelRefresh();
                else if (!refresh && target.listingActive)
                    target.cancelListing();
            }
            anchors.top: parent.top
            anchors.topMargin: root.headerOffset
            anchors.left: parent.left
            anchors.right: parent.right
            visible: loading && owner?.listingFeedbackDue === true
            height: visible ? Math.max(cancelListingButton.implicitHeight,
                                       listingText.implicitHeight) + Theme.spaceXS * 2 : 0
            color: Theme.surfaceContainerHigh
            radius: Theme.radiusMedium
            BusyIndicator {
                id: listingActivity
                anchors.left: parent.left
                anchors.leftMargin: Theme.spaceS
                anchors.verticalCenter: parent.verticalCenter
                width: Theme.iconStandard
                height: width
                visible: !Motion.reduced && parent.width > Theme.touchTargetSize * 4
                running: listingProgress.visible && visible
                Accessible.ignored: true
            }
            Label {
                id: listingText
                readonly property HM.MotionValue arrival: HM.MotionValue {
                    profile: HM.MotionProfile.Compact
                    target: listingProgress.visible ? 1 : 0
                }
                Component.onCompleted: root.motionStage.track(arrival)
                transform: Translate {
                    y: Theme.spaceXS * (1 - listingText.arrival.value)
                }
                objectName: "listingProgressText"
                anchors.left: listingActivity.visible ? listingActivity.right : parent.left
                anchors.leftMargin: Theme.spaceS
                anchors.right: cancelListingButton.left
                anchors.rightMargin: Theme.spaceXS
                anchors.verticalCenter: parent.verticalCenter
                // Manual refresh keeps the previous snapshot until publication.
                text: listingProgress.manual ? qsTranslate("HicsFileManager", "Refreshing folder…") :
                                               //: %1 is the number of entries received so far. The total is unknown.
                                               qsTr("Loading folder · %1").arg(Format.number(
                                                                                   listingProgress.owner
                                                                                   ?.count ?? 0))
                color: Theme.onSurface
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
                font.family: Theme.fontFamily
                font.pointSize: Theme.bodySmallPointSize
                Accessible.role: Accessible.ProgressBar
                Accessible.name: text
            }
            ToolbarButton {
                id: cancelListingButton
                objectName: "cancelListingButton"
                anchors.right: parent.right
                anchors.rightMargin: Theme.spaceXS
                anchors.verticalCenter: parent.verticalCenter
                symbol: "close"
                compact: true
                text: qsTr("Cancel folder loading (Esc)")
                enabled: listingProgress.visible && !root.externalModalOpen
                onClicked: listingProgress.cancel()
            }
        }
        Loader {
            id: loader
            onLoaded: {
                Qt.callLater(root.restoreRepresentationCursor);
                if (!root.columnsActive && !root.treeActive)
                    item.currentIndex = root.currentIndex;
                if (root.activeFocus && !root.externalModalOpen && !root.newFolderEditing &&
                        !root.renamingEntry)
                    root.focusContent();
            }
            objectName: "activeViewLoader"
            anchors.fill: parent
            anchors.topMargin: (root.newFolderEditing && !root.renamingEntry
                                ? creationEditor.height + Theme.small : 0) + root.headerOffset
                               + listingProgress.height
            enabled: !root.newFolderEditing || root.renamingEntry
            sourceComponent: root.galleryActive ? galleryViewComponent : (root.columnsActive
                                                                          ? columnsViewComponent : (
                                                                                root.treeActive
                                                                                ? tree : (
                                                                                      root.iconsActive
                                                                                      ? grid : list)))
        }
        FileDrop {
            id: fileTarget
            objectName: "fileDropTarget"
            anchors.fill: loader
            z: 4
            host: root.Window.window
            ownerView: root
            viewport: loader.item
            enabled: root.dropAvailable && (root.bandAvailable || !!root.readyTreeItem) &&
                     !root.newFolderEditing && !root.externalModalOpen && !root.contextMenuShowing
        }
        Label {
            objectName: "dropMimeLabel"
            visible: root.directoryModel && root.directoryModel.dropMime.length > 0
                     && (!root.splitPane || parent.height >= root.headerOffset + Theme.scaled(60)
                         + implicitHeight + 2 * Theme.spaceM)
            text: root.directoryModel ? root.directoryModel.dropMime : ""
            color: Theme.onPrimaryContainer
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontLarger
            padding: Theme.spaceS
            z: 5
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.margins: Theme.spaceM
            background: Rectangle {
                color: Theme.primaryContainer
                radius: Theme.radiusMedium
            }
            Accessible.name: text
        }
        FolderPlaceholder {
            onRequested: action => root.handleEmptyAction(owner, action)
            anchors.fill: loader
            owner: root.activeDirectoryModel
            allowPaste: root.pasteEnabled
            visible: !root.columnsActive && !root.newFolderEditing && owner && !owner.busy
                     && owner.count === 0 && !owner.collapsedCount
            enabled: !root.externalModalOpen && owner && !owner.creatingDirectory &&
                     !owner.refreshing
        }
        LoadingSkeleton {
            anchors.fill: loader
            loading: !root.columnsActive && root.activeDirectoryModel.busy
                     && root.activeDirectoryModel.count === 0
            label: qsTr("Loading…")
        }
    } // viewSurface: stable source, independent of Loader item lifetime
    Component {
        id: galleryViewComponent
        GalleryView {
            id: galleryProjection
            onStageImage: root.queueImage()
            onInteracted: {
                root.activated();
                root.cancelRepresentationCursor();
            }
            onCurrentIndexChanged: root.currentIndex = currentIndex
            onActivationRequested: row => root.activationRequested(row)
            onNewTabUriRequested: (uri, directory) => root.newTabUriRequested(uri, directory)
            onQuickViewRequested: row => root.quickViewRequested(row)
            onPropertiesRequested: row => root.propertiesRequested(row)
            onContextMenuRequested: (row, sceneX, sceneY) => {
                // Gallery right-click already selects the card. Menu can arrive
                // with a cursor outside the selection, just like Shift+F10.
                if (!root.activeDirectoryModel.isRowSelected(row)) {
                    root.showKeyboardContext();
                    return;
                }
                const point = root.mapFromItem(null, sceneX, sceneY);
                root.showContext(row, true, point.x, point.y);
            }
            interactionEnabled: !root.newFolderEditing && !root.externalModalOpen
            renameEditingUri: root.newFolderEditing && root.renamingEntry ? root.renameTargetUri :
                                                                            ""
            renameActionHeight: creationEditor.actionBlockHeight
            renameActionsActive: root.newFolderEditing && root.renamingEntry
            renameActionsCoverEntry: creationEditor.anchored && root.renameActionRect.y
                                     + root.renameActionRect.height > root.renameTargetEntryRect.y
            pasteReadPending: root.pasteReadPending
            directoryModel: root.directoryModel
            currentIndex: root.currentIndex
            Connections {
                function onRefreshVisibleThumbnails() {
                    galleryProjection.refreshVisibleThumbnails();
                }
                target: root
            }
        }
    }
    Component {
        id: columnsViewComponent
        ColumnsView {
            id: columnsComponent
            onEmptyAction: (owner, action) => root.handleEmptyAction(owner, action)
            onViewportShrunk: (viewport, previousHeight) => root.containVisibleCursorAfterShrink(
                                                                viewport, previousHeight)
            onInteracted: {
                root.activated();
                root.cancelRepresentationCursor();
            }
            onCurrentIndexChanged: root.currentIndex = currentIndex
            onActivationRequested: row => root.activationRequested(row)
            onNewTabUriRequested: (uri, directory) => root.newTabUriRequested(uri, directory)
            onContextOpenRequested: (row, ask) => root.contextOpenRequested(row, ask)
            onQuickViewRequested: row => root.quickViewRequested(row)
            onPropertiesRequested: row => root.propertiesRequested(row)
            onContextMenuRequested: (row, sceneX, sceneY) => {
                const point = root.mapFromItem(null, sceneX, sceneY);
                root.showContext(row, true, point.x, point.y);
            }
            onCopyToRequested: root.copyToRequested()
            onMoveToRequested: root.moveToRequested()
            allowPaste: root.pasteEnabled
            Accessible.role: Accessible.List
            Accessible.name: root.accessibilityName
            Accessible.description: root.accessibilityDescription
            Accessible.focusable: true
            initialLocation: root.directoryModel.location
            initialCursorUri: root.representationCursorUri
            pathResolver: root.directoryModel
            watchActivity: root.watchActivity
            interactionEnabled: !root.externalModalOpen && !root.newFolderEditing
            renameEditingUri: root.inlineRenameUri
        }
    }
    Component {
        id: tree
        // REQ-A11Y-011: the tree's accessible container is `treeContainer`, created beside
        // the view rather than around it (see its comment above).
        FolderTree {
            id: treeComponent
            onActivationRequested: (uri, name) => root.treeActivationRequested(uri, name)
            onNewTabUriRequested: (uri, directory) => root.newTabUriRequested(uri, directory)
            onPreviewRequested: (uri, name, directory) => root.treeQuickViewRequested(uri, name,
                                                                                      directory)
            onContextMenuRequested: (index, sceneX, sceneY) => root.showTreeContext(index, sceneX,
                                                                                    sceneY)
            onInteracted: root.activated()
            interactionEnabled: !root.newFolderEditing && !root.externalModalOpen
            renameEditingUri: root.inlineRenameUri
            directoryModel: root.directoryModel
            // REQ-VIEW-042: the tree renders only rows whose ancestors are open, so opening
            // a folder asks for its children instead of the tree walking the filesystem.
            Connections {
                function onListingNeeded(uri) {
                    root.listTreeChildren(uri);
                }
                target: treeComponent
            }
            Connections {
                // Every rebuild of the projection rebuilds the tree root too: the tree shows
                // the same entries, so it must not keep a snapshot from an earlier folder.
                function onRefreshApplied() {
                    root.resetTree();
                }
                function onCountChanged() {
                    root.resetTree();
                }
                target: root.directoryModel
            }
        }
    }
    /// Rebuild the tree root from the current listing.
    function resetTree() {
        activeDirectoryModel.treeReset();
        if (readyTreeItem)
            readyTreeItem.refresh();
    }
    /// List one folder for the tree. The model lists it and delivers the children itself;
    /// the tree re-reads its rows on the model's change signals.
    function listTreeChildren(uri) {
        activeDirectoryModel.treeList(uri);
    }
    // Associate the handler with the actual Flickable: Qt delivers its handlers before
    // ListView/GridView mousePressEvent acquires the exclusive grab. A sibling surface
    // is visited too late. Each loaded viewport owns its handler for its whole lifetime.
    component BackgroundTap: TapHandler {
        id: backgroundTap
        required property Item viewport
        required property Item scrollBar
        property Item horizontalScrollBar: null
        function isBackground(scenePosition) {
            const local = viewport.mapFromItem(null, scenePosition.x, scenePosition.y);
            if (local.x < 0 || local.y < 0 || local.x >= viewport.width || local.y
                    >= viewport.height)
                return false;
            for (const bar of [scrollBar, horizontalScrollBar]) {
                if (!bar || !bar.visible)
                    continue;
                const barPoint = bar.mapFromItem(null, scenePosition.x, scenePosition.y);
                if (barPoint.x >= 0 && barPoint.y >= 0 && barPoint.x < bar.width && barPoint.y
                        < bar.height)
                    return false;
            }
            return viewport.indexAt(local.x + viewport.contentX, local.y + viewport.contentY) < 0;
        }
        onPressedChanged: {
            if (pressed && isBackground(point.scenePosition) && !(point.modifiers & (Qt.AltModifier
                                                                                     | Qt.MetaModifier)))
                root.cancelPendingOpen();
        }
        onTapped: (eventPoint, button) => {
            if (!isBackground(eventPoint.scenePosition))
                return;
            if (point.modifiers & (Qt.AltModifier | Qt.MetaModifier))
                return;
            root.clearTypeAhead();
            root.cancelPendingOpen();
            root.forceActiveFocus();
            root.pointerSelection = true;
            if (point.modifiers & Qt.ShiftModifier)
                root.activeDirectoryModel.selectRow(root.activeDirectoryModel.count - 1,
                                                    root.selectionModifiers(point.modifiers));
            else if (!(point.modifiers & Qt.ControlModifier))
                root.activeDirectoryModel.clearSelection();
        }
        parent: viewport
        objectName: "backgroundTap"
        enabled: !root.newFolderEditing && !root.externalModalOpen && !root.contextMenuShowing
        acceptedButtons: Qt.LeftButton
        // Observe passively so delegate buttons and the rubber-band drag keep their grabs.
        gesturePolicy: TapHandler.DragThreshold
    }
    // A cached row can still be incubating when the representation Loader
    // releases its viewport. Keep the creation context on the owning FileView.
    Component {
        id: listRowComponent
        FileDelegate {
            // A pooled delegate can retain its former scene coordinates.
            controller: root
            ListView.onPooled: visible = false
            ListView.onReused: visible = true
        }
    }
    Component {
        id: gridRowComponent
        FileDelegate {
            // A pooled delegate can retain its former scene coordinates.
            controller: root
            GridView.onPooled: visible = false
            GridView.onReused: visible = true
        }
    }
    Component {
        id: list
        AccessibilityHost {
            id: listHost
            rowOwner: root
            objectName: "listAccessibilityHost"
            role: root.accessibilityContainerRole
            Accessible.name: root.accessibilityName
            Accessible.description: root.accessibilityDescription
            Accessible.focusable: true
            viewport: listViewport
            verticalScrollBar: listScrollBar
            horizontalScrollBar: listHorizontalScrollBar
            ListView {
                id: listViewport
                // Start at the name column in RTL even when the canvas overflows.
                // Preserve the distance from that edge while resizing a split pane.
                readonly property real horizontalRange: Math.max(0, contentWidth - width)
                property real previousRange: 0
                property real previousViewportHeight: 0
                onHorizontalRangeChanged: {
                    if (Qt.application.layoutDirection === Qt.RightToLeft) {
                        const distance = Math.max(0, previousRange - contentX);
                        contentX = Math.max(0, horizontalRange - distance);
                    }
                    previousRange = horizontalRange;
                }
                // A first selection reveals footer actions and can shrink this
                // viewport after moveCursor positioned the row in the old geometry.
                onHeightChanged: {
                    const previous = previousViewportHeight;
                    previousViewportHeight = height;
                    root.containVisibleCursorAfterShrink(listViewport, previous);
                }
                onCurrentIndexChanged: if (!root.switching)
                                           root.currentIndex = currentIndex
                // Mouse drags belong to file transfer or band selection, never horizontal flicking.
                acceptedButtons: Qt.NoButton
                anchors.fill: parent
                objectName: "listViewport"
                clip: true
                reuseItems: true
                // One screen of cache (REQ-VIEW-020); guarded because a negative value is an error.
                cacheBuffer: Math.max(0, height)
                keyNavigationEnabled: false
                focus: false
                spacing: Theme.rowGap
                model: root.directoryModel
                boundsBehavior: Flickable.StopAtBounds
                contentWidth: root.detailsContentWidth
                flickableDirection: Flickable.HorizontalAndVerticalFlick
                ScrollBar.vertical: ScrollBar {
                    id: listScrollBar
                }
                ScrollBar.horizontal: ScrollBar {
                    id: listHorizontalScrollBar
                    objectName: "detailsHorizontalScrollBar"
                }
                delegate: listRowComponent
                WheelHandler {
                    acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
                    onWheel: event => root.handleZoomWheel(event)
                    target: null
                    acceptedModifiers: Qt.ControlModifier
                }
                BackgroundTap {
                    viewport: listViewport
                    scrollBar: listScrollBar
                    horizontalScrollBar: listHorizontalScrollBar
                }
            }
        }
    }
    Component {
        id: grid
        AccessibilityHost {
            id: gridHost
            rowOwner: root
            objectName: "gridAccessibilityHost"
            role: root.accessibilityContainerRole
            Accessible.name: root.accessibilityName
            Accessible.description: root.accessibilityDescription
            Accessible.focusable: true
            viewport: gridViewport
            verticalScrollBar: root.compactGrid ? null : gridScrollBar
            horizontalScrollBar: root.compactGrid ? compactScroll : null
            GridView {
                id: gridViewport
                property real previousViewportHeight: 0
                onHeightChanged: {
                    const previous = previousViewportHeight;
                    previousViewportHeight = height;
                    root.containVisibleCursorAfterShrink(gridViewport, previous);
                }
                onCurrentIndexChanged: if (!root.switching)
                                           root.currentIndex = currentIndex
                // Mouse drags belong to file transfer or band selection, never horizontal flicking.
                acceptedButtons: Qt.NoButton
                anchors.fill: parent
                objectName: "gridViewport"
                anchors.bottomMargin: root.compactGrid ? compactScroll.implicitHeight : 0
                flow: root.compactGrid ? GridView.FlowTopToBottom : GridView.FlowLeftToRight
                ScrollBar.horizontal: ScrollBar {
                    id: compactScroll
                    parent: gridHost
                    anchors.bottom: parent.bottom
                    anchors.left: parent.left
                    anchors.right: parent.right
                    policy: root.compactGrid ? ScrollBar.AsNeeded : ScrollBar.AlwaysOff
                }
                WheelHandler {
                    enabled: root.compactGrid
                    target: null
                    acceptedModifiers: Qt.NoModifier
                    onWheel: event => {
                        const pixel = event.pixelDelta;
                        const angle = event.angleDelta;
                        const delta = pixel.x || pixel.y || (angle.x || angle.y) * root.cellWidth / 120;
                        const start = gridViewport.originX;
                        const limit = start + Math.max(0, gridViewport.contentWidth - gridViewport.width);
                        gridViewport.contentX = Math.max(start, Math.min(limit, gridViewport.contentX - delta));
                        event.accepted = true;
                    }
                }
                clip: true
                reuseItems: true
                // One screen of cache (REQ-VIEW-020); guarded because a negative value is an error.
                cacheBuffer: Math.max(0, height)
                keyNavigationEnabled: false
                focus: false
                cellWidth: root.cellWidth
                cellHeight: root.cellHeight
                model: root.directoryModel
                boundsBehavior: Flickable.StopAtBounds
                ScrollBar.vertical: ScrollBar {
                    id: gridScrollBar
                    policy: root.compactGrid ? ScrollBar.AlwaysOff : ScrollBar.AsNeeded
                }
                delegate: gridRowComponent
                WheelHandler {
                    acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
                    onWheel: event => root.handleZoomWheel(event, point.scenePosition)
                    target: null
                    acceptedModifiers: Qt.ControlModifier
                }
                BackgroundTap {
                    viewport: gridViewport
                    scrollBar: gridScrollBar
                }
            }
        }
    }
    /// Background drag surface for the rubber band (§5). Background taps are handled
    /// by the actual list/grid viewport before Flickable takes its mouse grab.
    Item {
        id: backgroundSurface
        objectName: "viewBackground"
        parent: viewSurface
        anchors.fill: parent
        // Below the scrolling viewport: a plain Item does not hit-test, but a press has to
        // reach the row's own TapHandler before this surface's handlers consider it, and a
        // surface declared after the Loader would otherwise sit on top of every row.
        z: -1
        enabled: !root.newFolderEditing && !root.columnsActive && !root.treeActive && !root.galleryActive
                 && !root.externalModalOpen
        // Follow the real viewport. A header, editor or Stop button must never admit a drag.
        // Checking bandMayStartAt after activeChanged is too late for its controls.
        Item {
            anchors.left: parent.left
            anchors.top: parent.top
            anchors.topMargin: loader.y
            width: root.bandAvailable && loader.item ? loader.item.backgroundWidth : parent.width
            height: root.bandAvailable && loader.item ? loader.item.backgroundHeight : loader.height
            DragHandler {
                id: backgroundDrag
                // Qt 6.12 sets active=false before emitting grabChanged. Finish here,
                // never from onActiveChanged, which can also run during grab arbitration.
                property point admittedStart: Qt.point(0, 0)
                property bool admitted: false
                onGrabChanged: (transition, point) => {
                    // A selection change can resize the footer before the drag
                    // threshold is crossed. Hit-test the original viewport now.
                    if (transition === PointerDevice.GrabPassive && point.state
                            === EventPoint.Pressed) {
                        root.bandCancelled = false;
                        const viewport = loader.item;
                        admitted = false;
                        if (!viewport)
                            return;
                        const start = viewport.mapFromItem(null, point.scenePosition.x,
                                                           point.scenePosition.y);
                        admitted = root.bandMayStartAt(start.x, start.y);
                        if (admitted)
                            admittedStart = Qt.point(start.x + viewport.contentX, start.y
                                                     + viewport.contentY);
                    }
                    if ((transition === PointerDevice.UngrabExclusive || transition
                         === PointerDevice.UngrabPassive) && point.state === EventPoint.Released) {
                        if (root.band && !root.bandCancelled && loader.item) {
                            const local = loader.item.mapFromItem(null, point.scenePosition.x,
                                                                  point.scenePosition.y);
                            root.bandPointer(local.x, local.y);
                        }
                        if (root.band)
                            root.endBand(!root.bandCancelled);
                        root.bandCancelled = false;
                        root.bandPointerRelease();
                    } else if (transition === PointerDevice.CancelGrabExclusive) {
                        if (root.band)
                            root.cancelBand();
                    }
                }
                onActiveChanged: {
                    const item = loader.item;
                    if (!active || !item || root.bandCancelled)
                        return;
                    if (!root.band) {
                        if (!admitted || !root.beginBand(admittedStart.x, admittedStart.y,
                                                         centroid.modifiers))
                            return;
                        root.clearTypeAhead();
                        root.cancelPendingOpen();
                        root.forceActiveFocus();
                        root.pointerSelection = true;
                    }
                    const local = item.mapFromItem(null, centroid.scenePosition.x,
                                                   centroid.scenePosition.y);
                    root.bandPointer(local.x, local.y);
                }
                onCentroidChanged: {
                    const item = loader.item;
                    // Qt resets the centroid when the released point becomes ineligible,
                    // before grabChanged. That reset is not a pointer move. The release
                    // branch samples its actual QEventPoint instead.
                    if (!item || !root.band || !(centroid.pressedButtons & Qt.LeftButton))
                        return;
                    const local = item.mapFromItem(null, centroid.scenePosition.x,
                                                   centroid.scenePosition.y);
                    root.bandPointer(local.x, local.y);
                }
                objectName: "rubberBandDrag"
                target: null
                // The band starts only from the viewport background: a press on a row, the
                // header or a hover button is claimed by that item's own handler first, and
                // this handler takes over only a press nobody else wanted (REQ-SEL-038).
                dragThreshold: Qt.styleHints.startDragDistance
                // Allow takeover once background movement exceeds the system threshold.
                grabPermissions: PointerHandler.CanTakeOverFromAnything
                enabled: root.bandAvailable && root.activeDirectoryModel.count > 0 &&
                         !root.contextMenuShowing && !root.externalModalOpen
            }
        }
        Rectangle {
            id: rubberBand
            objectName: "rubberBand"
            // The surface sits below the viewport so rows keep their presses; the band is
            // the one thing it must draw over them (§5.1).
            z: 1
            visible: root.bandActive
            x: root.bandRect.x + (loader.item ? loader.x + loader.item.x - loader.item.contentX : 0)
            y: root.bandRect.y + (loader.item ? loader.y + loader.item.y - loader.item.contentY : 0)
            width: root.bandRect.width
            height: root.bandRect.height
            color: Theme.primaryContainer
            opacity: 0.35
            radius: Theme.radiusSmall
            border.color: Theme.primary
            border.width: 1
        }
    }
    // Qt Wayland reports XKB positions (evdev + 8). Do not fall back
    // to translated letters: a layout switch must never turn text into dd.
    property int vimCount: 0
    property int vimPrefix: 0
    property string vimSelection: ""
    property bool vimRange: false
    Timer {
        id: vimTimeout
        onTriggered: root.resetVimPrefix()
        interval: 1500
    }
    function resetVimPrefix() {
        vimTimeout.stop();
        vimPrefix = 0;
        vimCount = 0;
        vimSelection = "";
    }
    function resetVim() {
        resetVimPrefix();
        vimRange = false;
        vimBlockStart = -1;
    }
    function vimKey(event) {
        const owner = root.Window.window;
        if (!owner || !owner.vimMode || externalModalOpen || contextMenuShowing || band
                || newFolderEditing)
            return false;
        // Consume Ctrl+V even when this projection cannot start a block.
        // Never fall through to a file paste while Vim owns the view.
        if (event.modifiers === Qt.ControlModifier && (event.nativeScanCode === 55 || event.key
                                                       === Qt.Key_V)) {
            if (!event.isAutoRepeat && !typeInput.inputMethodComposing) {
                const starting = vimBlockStart < 0;
                resetVim();
                clearTypeAhead();
                if (starting && bandAvailable && cursorRow >= 0) {
                    keyboardSetRevision = null;
                    vimBlockStart = cursorRow;
                    selectVimBlock(cursorRow);
                }
            }
            return true;
        }
        if (event.modifiers === Qt.ControlModifier && (event.key === Qt.Key_O || event.key
                                                       === Qt.Key_I) &&
                !typeInput.inputMethodComposing && !typeInput.text.length &&
                !owner.secondaryActive) {
            owner.revisit(event.key === Qt.Key_O ? -1 : 1);
            return true;
        }
        if (event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier
                               | Qt.GroupSwitchModifier)) {
            resetVimPrefix();
            return false;
        }
        if (event.key === Qt.Key_Escape) {
            resetVim();
            owner.vimMode = false;
            return true;
        }
        if (!bandAvailable || typeInput.text.length || typeInput.inputMethodComposing)
            return false;
        // Virtual keyboards may lack a scan code. Keep physical layout authoritative.
        const letters = "qwertyuiop" + "asdfghjkl" + "zxcvbnm";
        const positions = [24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 38, 39, 40, 41, 42, 43, 44, 45,
                           46, 52, 53, 54, 55, 56, 57, 58];
        let scan = event.nativeScanCode;
        if (!scan) {
            if (event.key >= Qt.Key_A && event.key <= Qt.Key_Z)
                scan = positions[letters.indexOf(String.fromCharCode(event.key).toLowerCase())];
            else if (event.key === Qt.Key_QuoteLeft || event.key === Qt.Key_AsciiTilde)
                scan = 49;
            else if (event.key === Qt.Key_Slash)
                scan = 61;
        }
        if (event.key === Qt.Key_Shift)
            return false;
        const shift = !!(event.modifiers & Qt.ShiftModifier);
        if (event.key === Qt.Key_Colon || (shift && (scan === 47 || event.key
                                                     === Qt.Key_Semicolon))) {
            if (!typeInput.activeFocus)
                return false;
            if (!event.isAutoRepeat && !switching) {
                resetVim();
                vimCommandRequested = true;
                try {
                    owner.dispatchRowAction(root, "palette");
                } finally {
                    vimCommandRequested = false;
                }
            }
            return true;
        }
        if (vimPrefix === 58 || vimPrefix === 49) {
            const setting = vimPrefix === 58;
            const letter = letters[positions.indexOf(scan)];
            if (!event.isAutoRepeat) {
                resetVimPrefix();
                if (letter) {
                    if (setting)
                        setMark(letter);
                    else
                        gotoMark(letter);
                }
            }
            return !!letter;
        }
        if (!shift && (scan === 58 || scan === 49)) {
            if (!event.isAutoRepeat) {
                resetVimPrefix();
                vimPrefix = scan;
                vimTimeout.restart();
            }
            return true;
        }
        if (!shift && scan >= 10 && scan <= 19) {
            vimCount = Math.min(1000000, vimCount * 10 + (scan - 9) % 10);
            vimTimeout.restart();
            return true;
        }
        const prefix = vimPrefix;
        const receipt = vimSelection;
        const count = vimCount;
        resetVimPrefix();
        if (!shift && (scan === 60 || (!scan && event.key === Qt.Key_Period))) {
            const model = activeDirectoryModel;
            if (!event.isAutoRepeat && !prefix && !count && typeInput.activeFocus && !switching
                    && vimRepeatAction && selectionCount > 0 && !model.busy && !model.refreshing &&
                    !model.sorting && !model.trashing && !model.creatingDirectory &&
                    !model.clipboardBusy && (vimRepeatAction !== "rename" || selectionCount === 1))
                owner.dispatchRowAction(root, vimRepeatAction);
            return true;
        }
        if (!shift && (scan === 40 || scan === 29 || scan === 42 || scan === 52) && scan
                !== prefix) {

            if (!event.isAutoRepeat) {
                vimPrefix = scan;
                vimSelection = activeDirectoryModel.selectionRevision;
                vimTimeout.restart();
            }
            return true;
        }
        if (!shift && (scan === 40 || scan === 29)) {
            if (!event.isAutoRepeat && receipt === activeDirectoryModel.selectionRevision
                    && selectionCount > 0) {
                if (scan === 40)
                    requestTrash();
                else
                    copySelectedFiles();
            }
            return true;
        }
        if (shift && scan === 49 || !shift && prefix === 42 && scan === 43) {
            navigateHome();
            return true;
        }
        if (!shift && prefix === 52 && scan === 31) {
            if (!event.isAutoRepeat)
                owner.dispatchRowAction(root, "sidePreview");
            return true;
        }
        if (!shift && prefix === 52 && scan === 32) {
            changeZoom(1);
            return true;
        }
        if (!shift && scan === 61) {
            owner.vimFilter();
            return true;
        }
        if (!shift && scan === 33) {
            if (!event.isAutoRepeat)
                requestPaste();
            return true;
        }
        if (shift && scan === 27) {
            if (!event.isAutoRepeat)
                beginRename();
            return true;
        }
        if (scan === 55 && !shift) {
            if (!event.isAutoRepeat) {
                if (root.vimBlockStart >= 0)
                    root.vimBlockStart = -1;
                else
                    vimRange = !vimRange;
            }
            return true;
        }
        if (!shift && !icons && (scan === 43 || scan === 46)) {
            if (!event.isAutoRepeat) {
                if (scan === 43)
                    navigateUp();
                else if (cursorRow >= 0)
                    activate(cursorRow);
            }
            return true;
        }
        let target = cursorRow;
        if (scan === 42 && (shift || prefix === 42))
            target = count ? count - 1 : shift ? activeDirectoryModel.count - 1 : 0;
        else if (shift && scan === 55)
            target = activeDirectoryModel.count - 1;
        else if (!shift && scan >= 43 && scan <= 46)
            target += (count || 1) * (scan === 44 ? columns : scan === 45 ? -columns : scan === 43 ?
                                                                                -1 : 1);
        else
            return false;
        if (cursorRow >= 0) {
            if (currentIndex < 0)
                currentIndex = cursorRow;
            moveCursor(target, vimRange || scan === 55 ? Qt.ShiftModifier : Qt.NoModifier);
        }
        return true;
    }
    function addressGesture(event) {
        const host = root.Window.window;
        return typeInput.activeFocus && host && !host.anyModalOpen && !root.newFolderEditing &&
                !typeInput.inputMethodComposing && event.key === Qt.Key_L && event.modifiers
                === Qt.ControlModifier && host.keysFor("address", ["Ctrl+L"]).includes("Ctrl+L");
    }
    Keys.onPressed: event => {
        if (root.pointerSelection && event.key !== Qt.Key_Shift && event.key !== Qt.Key_Control
                && event.key !== Qt.Key_Alt && event.key !== Qt.Key_Meta)
            root.pointerSelection = false;
        const hostWindow = root.Window.window;
        if (root.addressGesture(event)) {
            event.accepted = true;
            if (!event.isAutoRepeat)
                hostWindow.focusAddress();
            return;
        }
        if (hostWindow && hostWindow.fileShortcutScope && hostWindow.retiredFileKeys.length
                && hostWindow.retiredFileKeys.includes(Format.chord(event.key, event.modifiers))) {
            event.accepted = true;
            return;
        }
        // Escape dismisses only the topmost layer. Capture ownership before
        // invalidation clears the delegate's preview flag.
        const dismissPreview = event.key === Qt.Key_Escape && root.hoverPreviewOwner !== null;
        ++root.hoverEpoch;
        root.lastPlainClick = "";
        if (dismissPreview) {
            event.accepted = true;
            return;
        }
        // REQ-SEL-003: any key cancels a single-click opening that is still waiting, so a
        // user who starts typing or navigating is not launched somewhere mid-keystroke.
        if (root.pendingOpenRow >= 0)
            root.cancelPendingOpen();
        if (newFolderEditing) {
            // Escape can arrive before the queued focus handoff to the name field.
            event.accepted = event.key === Qt.Key_Escape && !creationEditor.inputMethodComposing;
            if (event.accepted)
                cancelNewFolder();
            return;
        }
        if (typeInput.inputMethodComposing && event.key !== Qt.Key_Escape) {
            event.accepted = false;
            return;
        }
        if (event.key === root.windowKey("typeAheadPreviousKey") && typeInput.text.length &&
                !root.externalModalOpen && (event.modifiers === Qt.ControlModifier
                                            || event.modifiers === (Qt.ControlModifier
                                                                    | Qt.ShiftModifier))) {
            if (!event.isAutoRepeat)
                root.searchPrefix(false, true, !!(event.modifiers & Qt.ShiftModifier));
            event.accepted = true;
            return;
        }
        if (root.vimKey(event)) {
            event.accepted = true;
            return;
        }
        if (event.key === Qt.Key_S && event.modifiers === (Qt.ControlModifier | Qt.ShiftModifier)
                && !root.externalModalOpen) {
            event.accepted = true;
            if (!event.isAutoRepeat) {
                root.clearTypeAhead();
                root.patternRequested();
            }
            return;
        }
        if (event.key === Qt.Key_Z && event.modifiers === Qt.ControlModifier &&
                !typeInput.text.length && !root.externalModalOpen && !event.isAutoRepeat) {
            root.batchUndoRequested();
            event.accepted = true;
            return;
        }
        if (event.key === Qt.Key_Escape && root.pasteReadPending) {
            root.cancelPasteRequested();
            event.accepted = true;
            return;
        }
        if (root.galleryActive && loader.item && loader.item.handleKey(event)) {
            event.accepted = true;
            return;
        }
        if (root.readyTreeItem && root.readyTreeItem.handleKey(event)) {
            event.accepted = true;
            return;
        }
        // Modal returnFocusItem can put focus on this scope rather than the
        // Columns child. A key already consumed by that child must not run twice.
        if (root.columnsActive && loader.item && !event.accepted && loader.item.handleKey(event)) {
            event.accepted = true;
            return;
        }
        if ((event.modifiers & Qt.ControlModifier) && !(event.modifiers & (Qt.AltModifier
                                                                           | Qt.MetaModifier))) {
            if (event.key === Qt.Key_Equal || event.key === Qt.Key_Plus || event.key
                    === Qt.Key_Minus || event.key === Qt.Key_0) {
                if (event.key === Qt.Key_0)
                    resetZoom();
                else
                    changeZoom(event.key === Qt.Key_Minus ? -1 : 1);
                event.accepted = true;
                return;
            }
        }
        if (event.matches(StandardKey.Paste) || (event.key === Qt.Key_Insert && event.modifiers
                                                 === Qt.ShiftModifier)) {
            if (!event.isAutoRepeat && root.pasteEnabled && !root.externalModalOpen)
                root.requestPaste();
            event.accepted = true;
            return;
        }
        // REQ-OPS-062: on this platform `QKeySequence::Cut` is bound to Shift+Delete, so
        // `matches(StandardKey.Cut)` swallowed the permanent-delete gesture before it could
        // reach the Delete case: the dialog never opened, and Delete did nothing at all.
        // The explicit Delete key is therefore handled first, and Ctrl+X keeps working.
        if (event.matches(StandardKey.Cut) && event.key !== Qt.Key_Delete) {
            if (!event.isAutoRepeat && !activeDirectoryModel.busy && root.selectionCount > 0)
                root.cutSelectedFiles();
            event.accepted = true;
            return;
        }
        if (event.matches(StandardKey.Copy)) {
            if (!event.isAutoRepeat && !activeDirectoryModel.busy && root.selectionCount > 0)
                root.copySelectedFiles();
            event.accepted = true;
            return;
        }
        if (event.key === Qt.Key_C && (event.modifiers === (Qt.ControlModifier | Qt.ShiftModifier)
                                       || event.modifiers === (Qt.ControlModifier
                                                               | Qt.AltModifier))) {
            if (!event.isAutoRepeat)
                root.copySelectedText(event.modifiers === (Qt.ControlModifier | Qt.AltModifier));
            event.accepted = true;
            return;
        }
        if (event.modifiers & (Qt.AltModifier | Qt.MetaModifier))
            return;
        if (event.key === root.windowKey("contextMenuKey") || (event.key === root.windowKey(
                                                                   "contextMenuKeyAlt")
                                                               && event.modifiers
                                                               === Qt.ShiftModifier)) {
            if (!event.isAutoRepeat)
                root.showKeyboardContext();
            event.accepted = true;
            return;
        }
        if (event.key === root.windowKey("typeAheadNextKey")) {
            if (!typeInput.text.length || typeInput.inputMethodComposing)
                return;
            root.searchPrefix(false, true, !!(event.modifiers & Qt.ShiftModifier));
            event.accepted = true;
            return;
        }
        if (![Qt.Key_Left, Qt.Key_Right, Qt.Key_Up, Qt.Key_Down, Qt.Key_Control, Qt.Key_Space].includes(
                    event.key))
            keyboardSetRevision = null;
        if (arrowRepeat.consume(event)) {
            event.accepted = true;
            return;
        }
        if (compactGrid && [Qt.Key_Left, Qt.Key_Right, Qt.Key_Up, Qt.Key_Down].includes(event.key)) {
            const direction = loader.item?.viewport?.effectiveLayoutDirection === Qt.RightToLeft ? -1 : 1;
            const delta = event.key === Qt.Key_Up ? -1 : event.key === Qt.Key_Down ? 1 :
                          (event.key === Qt.Key_Right ? direction : -direction) * compactRowsPerColumn;
            moveCursor(currentIndex + delta, event.modifiers);
            event.accepted = true;
            return;
        }
        switch (event.key) {
        case Qt.Key_Down:
            if (event.modifiers & Qt.ShiftModifier) {
                // In a one-row grid there is no cell below. Extend in display order.
                const delta = icons && columns < activeDirectoryModel.count ? columns : 1;
                moveCursor(cursorRow + delta, event.modifiers);
                break;
            }
            if (icons && currentIndex >= 0 && Math.floor(currentIndex / columns) === Math.floor((
                                                                                                    activeDirectoryModel.count
                                                                                                    - 1) / columns))
                break;
            moveCursor(currentIndex + columns, event.modifiers);
            break;
        case Qt.Key_Up:
            if (icons && currentIndex >= 0 && currentIndex < columns)
                break;
            moveCursor(currentIndex - columns, event.modifiers);
            break;
        case Qt.Key_Right:
            if (!icons)
                return;
            moveCursor(currentIndex + 1, event.modifiers);
            break;
        case Qt.Key_Left:
            if (!icons)
                return;
            moveCursor(currentIndex - 1, event.modifiers);
            break;
        case Qt.Key_PageDown:
            if (event.modifiers & Qt.ControlModifier)
                // Reserved for next tab.
                return;
            moveCursor(currentIndex + pageStep, event.modifiers);
            break;
        case Qt.Key_PageUp:
            if (event.modifiers & Qt.ControlModifier)
                // Reserved for previous tab.
                return;
            moveCursor(currentIndex - pageStep, event.modifiers);
            break;
        case Qt.Key_Backspace:
            if (typeInput.text.length || event.modifiers !== Qt.NoModifier)
                return;
            if (!event.isAutoRepeat && !activeDirectoryModel.busy && !switching) {
                if (!root.columnsActive || !loader.item || !loader.item.dismissRightColumns())
                    root.navigateUp();
            }
            break;
        case Qt.Key_Home:
            moveCursor(0, event.modifiers);
            break;
        case Qt.Key_End:
            moveCursor(activeDirectoryModel.count - 1, event.modifiers);
            break;
        case Qt.Key_A:
            if (!(event.modifiers & Qt.ControlModifier))
                return;
            if (event.isAutoRepeat) {
                event.accepted = true;
                return;
            }
            clearTypeAhead();
            if (event.modifiers & Qt.ShiftModifier)
                activeDirectoryModel.invertSelection();
            else
                root.selectAllVisible();
            break;
        case Qt.Key_H:
            // K-14: both chords use the same persistent folder setting.
            if (event.modifiers !== Qt.ControlModifier && event.modifiers !== (Qt.ControlModifier
                                                                               | Qt.ShiftModifier))
                return;
            if (event.isAutoRepeat) {
                event.accepted = true;
                return;
            }
            clearTypeAhead();
            // The model returns the cursor to keep; dropping it loses the selection.
            root.currentIndex = root.activeDirectoryModel.toggleHidden(root.currentIndex);
            break;
        case Qt.Key_Space:
            if (!(event.modifiers & (Qt.ControlModifier | Qt.ShiftModifier))) {
                // Plain Space previews the entry and must never launch it (REQ-SEL-015).
                // IME must win while a composition is active (REQ-SEL-018).
                if (event.isAutoRepeat || typeInput.inputMethodComposing)
                    return;
                if (cursorRow < 0)
                    return;
                root.quickViewRequested(cursorRow);
                break;
            }
            if (event.isAutoRepeat) {
                event.accepted = true;
                return;
            }
            clearTypeAhead();
            if ((event.modifiers & Qt.ControlModifier) && (event.modifiers & Qt.ShiftModifier))
                root.clearVisibleSelection();
            else {
                if (event.modifiers & Qt.ControlModifier)
                    activeDirectoryModel.anchorRange(currentIndex);
                activeDirectoryModel.selectRow(currentIndex, (event.modifiers & Qt.ControlModifier)
                                               ? 1 : 2);
                keyboardSetRevision = event.modifiers === Qt.ControlModifier && selectionCount
                        ? activeDirectoryModel.selectionRevision : null;
            }
            break;
        case Qt.Key_F8:
            // REQ-KBD-040: F8 is the alternative to Delete for moving to the trash.
            if (event.modifiers !== Qt.NoModifier)
                return;
            if (event.isAutoRepeat) {
                event.accepted = true;
                return;
            }
            if (typeInput.text.length || root.selectionCount === 0)
                return;
            clearTypeAhead();
            root.requestTrash();
            break;
        case Qt.Key_Delete:
            // Delete means "move to the trash" (REQ-OPS-060). Shift+Delete is
            // permanent and therefore goes through an explicit confirmation dialog
            // opened by the window; the view only reports the intent.
            if (event.isAutoRepeat) {
                event.accepted = true;
                return;
            }
            if (typeInput.text.length || root.selectionCount === 0)
                return;
            clearTypeAhead();
            if (!root.writableLocation)
                return;
            if (event.modifiers & Qt.ShiftModifier)
                root.permanentDeleteRequested();
            else
                root.requestTrash();
            break;
        case Qt.Key_Escape:
        {
            // REQ-KBD-013: exactly one layer per press, in the documented order. The order
            // lives in the model so it can be tested; this switch only performs it.
            // Bit values match `escape_flags` in the model: filter, quick view, dialog,
            // menu, rename, new folder, type-ahead.
            let flags = 0;
            if (root.externalModalOpen)
                flags |= 4;
            if (root.contextMenuVisible)
                flags |= 8;
            if (root.renamingEntry)
                flags |= 16;
            if (root.newFolderEditing)
                flags |= 32;
            if (typeInput.text.length > 0)
                flags |= 64;
            const layer = activeDirectoryModel.escapeLayer(flags);
            if (layer === 7) {
                clearTypeAhead();
                Qt.inputMethod.reset();
            } else
                // Both the rename and the new-folder field are the same editor; dismissing it
                // is one action either way.
                if (layer === 5 || layer === 6) {
                    cancelNewFolder();
                } else if (layer === 8 || layer === 0) {
                    // A band in progress is the innermost layer: Escape restores the selection
                    // it started from and keeps everything else untouched (REQ-SEL-037).
                    if (root.band) {
                        root.cancelBand();
                        event.accepted = true;
                        return;
                    }
                    if (listingProgress.loading) {
                        if (!event.isAutoRepeat)
                            listingProgress.cancel();
                        event.accepted = true;
                        return;
                    }
                    if (!cutLifecycle.cancelCut()) {
                        if (root.treeActive) {
                            if (root.readyTreeItem)
                                root.readyTreeItem.clearSelection();
                        } else if (root.retainedSelectionCount > 0)
                            activeDirectoryModel.clearSelection();
                    }
                } else
                    return;
            break;
        }
        default:
            return;
        }
        event.accepted = true;
    }
    Keys.onReturnPressed: event => {
        if (newFolderEditing) {
            event.accepted = false;
            return;
        }
        if (typeInput.inputMethodComposing) {
            event.accepted = false;
            return;
        }
        if (event.isAutoRepeat) {
            event.accepted = true;
            return;
        }
        if (event.modifiers & (Qt.ControlModifier | Qt.ShiftModifier | Qt.AltModifier
                               | Qt.MetaModifier)) {
            event.accepted = false;
            return;
        }
        if (root.readyTreeItem) {
            root.readyTreeItem.activateCurrent();
            event.accepted = true;
            return;
        }
        if (!typeAheadActivationReady) {
            event.accepted = true;
            return;
        }
        activate(currentIndex);
    }
    Keys.onEnterPressed: event => {
        if (newFolderEditing) {
            event.accepted = false;
            return;
        }
        if (typeInput.inputMethodComposing) {
            event.accepted = false;
            return;
        }
        if (event.isAutoRepeat) {
            event.accepted = true;
            return;
        }
        if (event.modifiers & (Qt.ControlModifier | Qt.ShiftModifier | Qt.AltModifier
                               | Qt.MetaModifier)) {
            event.accepted = false;
            return;
        }
        if (root.readyTreeItem) {
            root.readyTreeItem.activateCurrent();
            event.accepted = true;
            return;
        }
        if (!typeAheadActivationReady) {
            event.accepted = true;
            return;
        }
        activate(currentIndex);
    }
    signal disposing
    signal transferProblem(string text)
    signal pasteRequested
    signal pasteIntoRequested(string destination, int row, string identity)
    signal cancelPasteRequested
    signal pasteAsRequested(string mode)
    signal copyToRequested
    /// Move the selection to a destination chosen by the user (REQ-OPS-040/041).
    signal moveToRequested
    signal batchUndoRequested
    signal batchRenameRequested(string sources, var owner)
    signal searchEverywhere(string query)
    function slowRename(row, selected, modifiers) {
        const previous = lastPlainClick;
        const elapsed = Date.now() - lastPlainTime;
        const target = activeDirectoryModel.rowIdentity(row);
        lastPlainTime = Date.now();
        lastPlainClick = modifiers || singleClickOpen ? "" : target;
        if (!lastPlainClick || previous !== target || !selected || selectionCount !== 1 || elapsed
                <= Math.max(600, Qt.styleHints.mouseDoubleClickInterval)
                || activeDirectoryModel.busy)
            return false;
        lastPlainClick = "";
        renameClick.identity = target;
        renameClick.restart();
        return true;
    }
    Timer {
        id: renameClick
        property string identity: ""
        interval: root.doubleClickInterval
        onTriggered: {
            if (root.activeFocus && !root.externalModalOpen && !root.contextMenuShowing
                    && root.selectionCount === 1 && !root.activeDirectoryModel.busy
                    && root.currentIndex >= 0 && identity.length
                    && root.activeDirectoryModel.rowIdentity(root.currentIndex) === identity)
                root.beginRename();
        }
    }
    function queueImage() {
        imagesPending = true;
        if (root.Window.window)
            root.Window.window.update();
    }
    function recordColumnsLocation() {
        if (!columnsActive || !activeLocation || columnsHistory[columnsHistoryIndex]
                === activeLocation)
            return;
        let visits = columnsHistory.slice(0, columnsHistoryIndex + 1);
        visits.push(activeLocation);
        if (visits.length > 256)
            visits.shift();
        columnsHistory = visits;
        columnsHistoryIndex = visits.length - 1;
    }
    function navigateHistory(delta) {
        cancelRepresentationCursor();
        cancelBand();
        if (!columnsActive) {
            if (delta < 0)
                directoryModel.goBack();
            else
                directoryModel.goForward();
            return true;
        }
        const target = columnsHistoryIndex + delta;
        if (target < 0 || target >= columnsHistory.length || !loader.item)
            return false;
        const previous = columnsHistoryIndex;
        columnsHistoryIndex = target;
        if (!loader.item.navigate(columnsHistory[target])) {
            columnsHistoryIndex = previous;
            return false;
        }
        focusContent();
        return true;
    }
    function navigateBack() {
        return navigateHistory(-1);
    }
    function navigateForward() {
        return navigateHistory(1);
    }
    // Key codes live on the window so the palette registry and the view share one
    // logical-key definition (REQ-KBD-005) without duplicating handler aliases.
    function windowKey(name) {
        const host = root.Window.window;
        if (!host)
            return -1;
        switch (name) {
        case "contextMenuKey":
            return host.contextMenuKey;
        case "contextMenuKeyAlt":
            return host.contextMenuKeyAlt;
        case "typeAheadPreviousKey":
            return host.typeAheadPreviousKey;
        case "typeAheadNextKey":
            return host.typeAheadNextKey;
        default:
            return -1;
        }
    }
    function showKeyboardContext() {
        if (switching || externalModalOpen || newFolderEditing || activeDirectoryModel.busy)
            return;
        // The palette and remapped shortcuts bypass FolderTree.handleKey.
        // Flat row numbers cannot address children of expanded directories.
        if (treeActive) {
            if (readyTreeItem?.rows.length)
                readyTreeItem.keyboardContext();
            else if (readyTreeItem)
                showContext(-1, false, 0, 0);
            return;
        }
        if ((columnsActive || galleryActive) && !loader.item)
            return;
        const projected = columnsActive || galleryActive ? loader.item.currentIndex : cursorRow;
        let target = Math.max(0, projected);
        if (activeDirectoryModel.selectedCount && !activeDirectoryModel.isRowSelected(target)) {
            for (let i = 0; i < activeDirectoryModel.count; ++i) {
                if (activeDirectoryModel.isRowSelected(i)) {
                    target = i;
                    break;
                }
            }
        }
        const item = renameViewport && renameViewport.itemAtIndex ? renameViewport.itemAtIndex(
                                                                        target) : null;
        const position = item ? item.mapToItem(root, 0, item.height) : Qt.point(0, 0);
        showContext(target, activeDirectoryModel.selectedCount > 0, position.x, position.y);
    }
    function focusContent() {
        if (root.treeActive) {
            if (root.readyTreeItem)
                root.readyTreeItem.forceActiveFocus();
        } else if ((root.columnsActive || root.galleryActive) && loader.item)
            loader.item.forceActiveFocus();
        else
            typeInput.forceActiveFocus();
    }
    function navigateTo(location) {
        cancelRepresentationCursor();
        cancelBand();
        return columnsActive && loader.item ? loader.item.navigate(location) :
                                              directoryModel.openDirectory(location);
    }
    function navigateHome() {
        const uri = directoryModel.homeLocation();
        if (uri.length)
            return navigateTo(uri);
        directoryModel.goHome();
        return false;
    }
    readonly property string parentTarget: columnsActive ? (readyColumnsItem?.parentTarget ?? "") :
                                           activeLocation ? directoryModel.parentLocation(activeLocation) : ""
    readonly property bool canNavigateUp: parentTarget.length > 0 && !switching
                                          && !activeDirectoryModel.busy && !activeDirectoryModel.creatingDirectory
    function navigateUp() {
        if (!canNavigateUp)
            return false;
        cancelRepresentationCursor();
        cancelBand();
        if (columnsActive && loader.item)
            return loader.item.goUp();
        directoryModel.goUp();
        return true;
    }
    function touchDirectoryWatchers() {
        directoryModel.touchWatcher();
        if (readyColumnsItem)
            readyColumnsItem.touchDirectoryWatchers();
    }
    function setWatchActivity(state) {
        watchActivity = state;
        activeDirectoryModel.setWatchActivity(state);
    }
    function cancelRepresentationCursor() {
        representationCursorUri = "";
    }
    function projectionContainsUri(uri) {
        if (!uri.length)
            return false;
        if (readyTreeItem)
            return readyTreeItem.indexOfUri(uri) >= 0;
        for (let row = 0; row < activeDirectoryModel.count; ++row)
            if (activeDirectoryModel.rowUri(row) === uri)
                return true;
        return false;
    }
    function restoreRepresentationCursor() {
        if (!representationCursorUri.length || columnsActive || activeDirectoryModel.busy
                || loader.status !== Loader.Ready)
            return;
        let restored = false;
        if (readyTreeItem) {
            const row = readyTreeItem.indexOfUri(representationCursorUri);
            if (row >= 0) {
                readyTreeItem.currentUri = representationCursorUri;
                readyTreeItem.currentIndex = row;
                readyTreeItem.positionViewAtIndex(row, ListView.Contain);
                restored = true;
            }
        } else if (!columnsActive) {
            for (let row = 0; row < activeDirectoryModel.count; ++row)
                if (activeDirectoryModel.rowUri(row) === representationCursorUri) {
                    currentIndex = row;
                    if (loader.item)
                        loader.item.positionViewAtIndex(row, ListView.Contain);
                    restored = true;
                    break;
                }
        }
        if (restored)
            cancelRepresentationCursor();
    }
    function renameNameSlot(uri) {
        const view = renameViewport;
        if (!view || !view.contentItem)
            return null;
        for (const row of view.contentItem.children) {
            if (row.renameAnchorUri === uri && row.renameNameSlot && view.itemAtIndex(row.index)
                    === row)
                return row.renameNameSlot;
        }
        return null;
    }
    function startFileDrag(uri, index, selected) {
        if (!bandAvailable || band || newFolderEditing || contextMenuShowing || externalModalOpen
                || directoryModel.busy || !uri.length || directoryModel.rowUri(index) !== uri)
            return;
        cancelPendingOpen();
        const snapshot = selected ? directoryModel.selectedUrisJson() : "";
        const urls = selected ? (snapshot ? JSON.parse(snapshot) : []) : [uri];
        // A search row carries a URI, not a local identity. Like the search
        // dialog, request a fresh no-follow observation during hover. The
        // destination must pin it before accepting a copy-only drop.
        if (directoryModel.location.startsWith("search://")) {
            offerFileDrag(uri, urls);
            return;
        }
        const pinned = selected ? directoryModel.selectedSourcesJson() :
                                  directoryModel.sourcesSnapshotForRows(JSON.stringify([index]));
        offerFileDrag(uri, urls, pinned, urls.length === 1 && directoryModel.isDirectoryRow(index));
    }
    function offerFileDrag(uri, urls, pinned = "", singleFolder = false) {
        const owner = root.Window.window;
        if (!owner || owner.draggingUris)
            return;
        // Both panes share the native drag lifetime. This set only vetoes
        // unsafe hover targets. The actual drop payload is always revalidated.
        // The separate search dialog offers a URI without a pinned source.
        // Never grant move/trash using the writable folder behind that dialog.
        owner.dragWriteOwner = pinned.length && writableLocation ? activeDirectoryModel : null;
        owner.dragWriteLocation = owner.dragWriteOwner?.location ?? "";
        owner.draggingUris = new Set(urls);
        owner.dragSnapshot = pinned;
        owner.draggedFolderUri = singleFolder && urls[0] === uri ? uri : "";
        try {
            if (!owner.draggingUris.has(uri) || !Format.dragFiles(urls, Theme.primaryContainer,
                                                                  Theme.onPrimaryContainer))
                transferProblem(qsTr("Cannot drag this selection. Try fewer files."));
        } finally {
            if (owner) {
                owner.draggedFolderUri = "";
                owner.draggingUris = null;
                owner.dragSnapshot = "";
                owner.dragWriteOwner = null;
                owner.dragWriteLocation = "";
            }
        }
    }
    function pasteIntoSelectedFolder() {
        if (!writableLocation)
            return;
        const model = activeDirectoryModel;
        const row = currentIndex;
        if (!model || model.selectedCount !== 1 || row < 0 || row >= model.count || !model.isDirectoryRow(
                    row) || !pasteEnabled || model.refreshing || model.busy || model.trashing
                || model.creatingDirectory)
            return;
        const identity = model.rowIdentity(row);
        const resolved = model.rowForIdentity(identity);
        if (resolved < 0 || !model.isDirectoryRow(resolved))
            return;
        pasteIntoRequested(model.rowUri(resolved), resolved, identity);
    }
    component PasteModeMenu: HicsMenu {
        required property Item owner
        actionId: "pasteAs"
        title: qsTr("Paste as")
        HicsMenuItem {
            onTriggered: owner.pasteAsRequested("move")
            actionId: "pasteMove"
            text: qsTr("Move")
            symbol: "drive_file_move"
            enabled: owner.writableLocation && owner.pasteEnabled
        }
        HicsMenuItem {
            onTriggered: owner.pasteAsRequested("copy")
            actionId: "pasteCopy"
            text: qsTr("Copy")
            symbol: "content_copy"
            enabled: owner.writableLocation && owner.pasteEnabled
        }
        HicsMenuItem {
            onTriggered: owner.pasteAsRequested("link")
            actionId: "pasteLink"
            text: qsTr("Link")
            symbol: "link"
            enabled: owner.writableLocation && owner.pasteEnabled
        }
    }
    PasteModeMenu {
        id: pasteModes
        owner: root
        objectName: "keyboardPasteAsMenu"
        parent: root
        exitFocusTarget: root
    }
    function openPasteAs() {
        if (!writableLocation || !pasteEnabled)
            return;
        closeContextMenus();
        pasteModes.popup(Math.max(0, (width - pasteModes.width) / 2), Math.max(0, (height
                                                                                   - pasteModes.height)
                                                                               / 2));
        pasteModes.currentIndex = 0;
        pasteModes.itemAt(0).forceActiveFocus(Qt.ShortcutFocusReason);
    }
    function closeContextMenus() {
        headerMenu.item?.close();
        pasteModes.close();
        entryMenu.item?.close();
        treeMenu.item?.close();
        backgroundMenu.item?.close();
    }
    function requestPaste() {
        if (!writableLocation)
            return;
        closeContextMenus();
        pasteRequested();
    }
    function armRenameAdvance(direction) {
        renameAdvance = null;
        if (!direction)
            return true;
        if (!renamingEntry || entryEditOwner !== activeDirectoryModel ||
                !entryEditSourceSnapshot.length)
            return false;
        const owner = entryEditOwner;
        if (owner.busy || owner.refreshing || owner.sorting || owner.creatingDirectory)
            return false;
        let snapshot = "";
        if (treeActive) {
            if (!readyTreeItem)
                return false;
            const rows = readyTreeItem.rows;
            const current = rows.findIndex(item => item.sourceSnapshot === entryEditSourceSnapshot);
            if (current < 0)
                return false;
            const next = current + direction;
            if (next >= 0 && next < rows.length) {
                snapshot = rows[next].sourceSnapshot || "";
                if (!snapshot.length)
                    return false;
            }
        } else {
            const current = owner.rowForSourceSnapshot(entryEditSourceSnapshot);
            if (current < 0)
                return false;
            const next = current + direction;
            if (next >= 0 && next < owner.count) {
                snapshot = owner.rowSourceSnapshot(next);
                if (!snapshot.length)
                    return false;
            }
        }
        renameAdvance = {
            owner: owner,
            snapshot: snapshot,
            sourceSnapshot: entryEditSourceSnapshot,
            sourceUri: renameTargetUri,
            generation: entryEditGeneration,
            location: owner.location,
            mode: mode,
            tree: treeActive,
            finished: false,
            phase: "awaitingCommit"
        };
        return true;
    }
    function remappedRenameReceipt(snapshot, sourceUri, targetUri) {
        if (!snapshot.length)
            return snapshot;
        const sources = JSON.parse(snapshot);
        for (const source of sources) {
            if (source.uri === sourceUri || source.uri.startsWith(sourceUri + "/"))
                source.uri = targetUri + source.uri.slice(sourceUri.length);
        }
        return JSON.stringify(sources);
    }
    function remapRenameAdvance(sourceUri, targetUri) {
        const next = renameAdvance;
        if (!next || next.phase !== "awaitingCommit" || next.sourceUri !== sourceUri || next.owner
                !== entryEditOwner || next.owner !== activeDirectoryModel || next.generation
                !== entryEditGeneration || next.location !== next.owner.location || next.mode
                !== mode || next.tree !== treeActive || (!next.cancelled && (!newFolderEditing ||
                                                                             !renamingEntry)))
            return;
        // Only the authoritative committed mapping can change frozen receipt URIs.
        // The identity remains the one admitted before the rename.
        next.sourceSnapshot = remappedRenameReceipt(next.sourceSnapshot, sourceUri, targetUri);
        if (next.tree)
            next.snapshot = remappedRenameReceipt(next.snapshot, sourceUri, targetUri);
        next.phase = "awaitingProjection";
        renameContinuation.restart();
    }
    function outsideRenameCurrent(intent) {
        return intent && newFolderEditing && renamingEntry && visible && enabled &&
                !externalModalOpen && !contextMenuShowing && !creationEditor.nativeMenuVisible
                && entryEditOwner === intent.owner && activeDirectoryModel === intent.owner
                && intent.location === intent.owner.location && intent.mode === mode && intent.tree
                === treeActive && intent.generation === entryEditGeneration && intent.uri
                === renameTargetUri && intent.source === entryEditSourceSnapshot
                && root.Window.window && root.Window.window.active;
    }
    function outsideRenameMayRestore() {
        const intent = outsideRenameAttempt;
        return paneActive && outsideRenameCurrent(intent) && intent.inputRevision
                === externalInputRevision && intent.focus === root.Window.window.activeFocusItem;
    }
    // The top-level passive handler observes the press before its target can
    // synchronously take the field's focus.
    function armOutsideRenamePress(scenePosition, buttons) {
        outsideRenameAttempt = null;
        outsideRenamePress = null;
        if (buttons !== Qt.LeftButton || !newFolderEditing || !renamingEntry ||
                !creationEditor.nameOwnsFocus || creationEditor.inputMethodComposing
                || creationEditor.nativeMenuVisible || creationEditor.containsEditingPoint(
                    scenePosition))
            return;
        const owner = entryEditOwner;
        if (!owner || owner.creatingDirectory || renameAdvance)
            return;
        const intent = {
            owner: owner,
            location: owner.location,
            mode: mode,
            tree: treeActive,
            generation: entryEditGeneration,
            uri: renameTargetUri,
            source: entryEditSourceSnapshot,
            selection: creationEditor.selectionSnapshot(),
            inputRevision: externalInputRevision
        };
        if (outsideRenameCurrent(intent))
            outsideRenamePress = intent;
    }
    function finishEntryEdit(noop = false) {
        const next = renameAdvance;
        if (!next) {
            let focusOwner = root.Window.window ? root.Window.window.activeFocusItem : null;
            while (focusOwner && focusOwner !== creationEditor)
                focusOwner = focusOwner.parent;
            const editorOwnsFocus = focusOwner === creationEditor;
            const mayFocusContent = editorOwnsFocus && paneActive && visible && enabled &&
                  !externalModalOpen && !contextMenuShowing && !creationEditor.nativeMenuVisible
                  && root.Window.window && root.Window.window.active
                  && entryCompletionInputRevision === externalInputRevision;
            outsideRenameAttempt = null;
            newFolderEditing = false;
            renamingEntry = false;
            if (mayFocusContent)
                focusContent();
            return;
        }
        next.finished = true;
        if (noop)
            next.phase = "awaitingProjection";
        // The native success callback still has to reset its rename target and
        // start publication. Never admit a new rename reentrantly inside it.
        renameContinuation.restart();
    }
    function continueRename() {
        const next = renameAdvance;
        if (!next || !next.finished || next.phase !== "awaitingProjection")
            return;
        if ((!newFolderEditing && !next.cancelled) || entryEditOwner !== next.owner
                || activeDirectoryModel !== next.owner || next.location !== next.owner.location
                || next.mode !== mode || next.tree !== treeActive || next.generation
                !== entryEditGeneration) {
            renameAdvance = null;
            newFolderEditing = false;
            renamingEntry = false;
            entryEditOwner = null;
            return;
        }
        const owner = next.owner;
        if (owner.busy || owner.refreshing || owner.sorting || owner.creatingDirectory)
            return;
        let focusOwner = root.Window.window ? root.Window.window.activeFocusItem : null;
        while (focusOwner && focusOwner !== creationEditor)
            focusOwner = focusOwner.parent;
        const editorOwnsFocus = focusOwner === creationEditor;
        if (next.cancelled || !next.snapshot.length || !editorOwnsFocus || externalModalOpen
                || contextMenuVisible || !visible || !enabled) {
            // A click in another field cancels next-rename, but not the committed
            // entry's cursor. Do not select, move focus, or infer a new identity.
            if (visible && enabled && !externalModalOpen && !contextMenuVisible
                    && selectionSourcesJson() === next.sourceSnapshot) {
                if (next.tree && readyTreeItem) {
                    const committed = readyTreeItem.rows.findIndex(item => item.sourceSnapshot
                                                                           === next.sourceSnapshot);
                    if (committed < 0 && readyTreeItem.rows.some(item => item.loading))
                        return;
                    if (committed >= 0) {
                        readyTreeItem.currentUri = readyTreeItem.rows[committed].uri;
                        readyTreeItem.currentIndex = committed;
                        readyTreeItem.positionViewAtIndex(committed, ListView.Contain);
                    }
                } else if (!next.tree) {
                    const committed = owner.rowForSourceSnapshot(next.sourceSnapshot);
                    if (committed === -1)
                        return;
                    if (committed >= 0) {
                        currentIndex = committed;
                        if ((columnsActive || galleryActive) && loader.item)
                            loader.item.completeEntryEdit(owner, committed);
                        else if (loader.item)
                            loader.item.positionViewAtIndex(committed, ListView.Contain);
                    }
                }
            }
            renameAdvance = null;
            newFolderEditing = false;
            renamingEntry = false;
            entryEditOwner = null;
            if (editorOwnsFocus && !externalModalOpen && !contextMenuVisible)
                focusContent();
            return;
        }
        let row = -2;
        if (next.tree) {
            if (!readyTreeItem)
                return;
            row = readyTreeItem.rows.findIndex(item => item.sourceSnapshot === next.snapshot);
            if (row < 0 && readyTreeItem.rows.some(item => item.loading))
                return;
        } else
            row = owner.rowForSourceSnapshot(next.snapshot);
        if (row === -1 && !next.tree)
            return;
        renameAdvance = null;
        if (row < 0) {
            cancelNewFolder();
            return;
        }
        if (next.tree) {
            if (owner.treeSelectSources(next.snapshot) !== 1) {
                cancelNewFolder();
                return;
            }
            readyTreeItem.currentUri = readyTreeItem.rows[row].uri;
            readyTreeItem.currentIndex = row;
            readyTreeItem.positionViewAtIndex(row, ListView.Contain);
        } else {
            owner.selectRow(row, 0);
            currentIndex = row;
            if ((columnsActive || galleryActive) && loader.item)
                loader.item.completeEntryEdit(owner, row);
            else if (loader.item)
                loader.item.positionViewAtIndex(row, ListView.Contain);
        }
        newFolderEditing = false;
        renamingEntry = false;
        beginRename();
    }
    function batchRenameSourcesJson() {
        const owner = activeDirectoryModel;
        if (!owner)
            return "[]";
        if (treeActive) {
            if (!readyTreeItem)
                return "[]";
            const selected = JSON.parse(treeSelectedSourcesJson());
            const byUri = new Map(selected.map(source => [source.uri, source]));
            return JSON.stringify(readyTreeItem.rows.filter(row => byUri.has(row.uri)).map(row
                                                                                           => byUri.get(
                                                                                                  row.uri)));
        }
        const rows = [];
        for (let row = 0; row < owner.count; ++row)
            if (owner.isRowSelected(row))
                rows.push(row);
        return owner.sourcesSnapshotForRows(JSON.stringify(rows));
    }
    function beginRename() {
        disarmVimTrash();
        if (!writableLocation)
            return;
        const owner = activeDirectoryModel;
        if (selectionCount > 1) {
            if (!owner || owner.busy || owner.trashing || owner.creatingDirectory
                    || externalModalOpen || newFolderEditing || renamingEntry)
                return;
            const location = owner.location;
            const sources = batchRenameSourcesJson();
            if (JSON.parse(sources).length !== selectionCount)
                return;
            closeContextMenus();
            if (owner !== activeDirectoryModel || location !== owner.location || externalModalOpen)
                return;
            clearTypeAhead();
            batchRenameRequested(sources, owner);
            return;
        }
        if (!owner || owner.busy || owner.trashing || owner.creatingDirectory || externalModalOpen
                || newFolderEditing || renamingEntry || selectionCount !== 1)
            return;
        // Freeze the visible selection before closing a focus-taking menu.
        const tree = treeActive;
        const viewMode = mode;
        const location = owner.location;
        const sources = selectionSourcesJson();
        const selected = JSON.parse(sources);
        if (selected.length !== 1 || !selected[0].uri)
            return;
        cancelRepresentationCursor();
        owner.clearCreationError();
        if (!(tree ? owner.prepareTreeRename(sources) : owner.prepareRename()))
            return;
        clearTypeAhead();
        closeContextMenus();
        // Closing a popup can synchronously change the active pane/model.
        if (owner !== activeDirectoryModel || tree !== treeActive || viewMode !== mode || location
                !== owner.location || externalModalOpen)
            return;
        const generation = ++entryEditGeneration;
        renameAdvance = null;
        entryEditOwner = owner;
        renameTargetUri = selected[0].uri;
        entryEditSourceSnapshot = sources;
        newFileMode = false;
        renamingEntry = true;
        newFolderEditing = true;
        creationEditor.renameSelectBasenameOnly = typeof hicsPreferences === "undefined"
                || hicsPreferences.renameSelectBasenameOnly;
        creationEditor.text = owner.renameName;
        // Native menus hand focus back before their exit transition. Finish the
        // synchronous admission before the next key can reach the old endpoint.
        if (generation === entryEditGeneration && newFolderEditing && renamingEntry
                && entryEditOwner === owner && owner === activeDirectoryModel && viewMode === mode
                && tree === treeActive && location === owner.location && renameTargetUri
                === selected[0].uri && visible && enabled && !externalModalOpen &&
                !contextMenuVisible && root.Window.window)
            creationEditor.focusName();
    }
    function revealSearchHit(hit) {
        if (treeActive || columnsActive)
            setMode("list");
        // openDirectory emits locationChanged synchronously. Reserve the explicit
        // destination before history can queue a competing cursor restoration.
        const pending = {
            owner: activeDirectoryModel,
            hit: hit,
            input: externalInputRevision
        };
        pendingSearchHit = pending;
        if (!navigateTo(hit.parentUri)) {
            if (pendingSearchHit === pending)
                pendingSearchHit = null;
            return;
        }
        pendingReturn = null;
        Qt.callLater(finishSearchHit);
    }
    function finishSearchHit() {
        const pending = pendingSearchHit;
        if (!pending || switching)
            return;
        const owner = activeDirectoryModel;
        if (owner !== pending.owner || (pending.hit.snapshot && pending.input
                                        !== externalInputRevision) || owner.canonicalLocation(
                    owner.location) !== pending.hit.parentUri) {
            pendingSearchHit = null;
            return;
        }
        if (owner.busy || owner.refreshing || owner.sorting)
            return;
        // A failed refresh leaves the previous rows visible. Their receipts
        // cannot establish that a marked file still exists at this location.
        if (pending.hit.snapshot && owner.listingFailure) {
            pendingSearchHit = null;
            return;
        }
        // A cached preview may have queued a reset followed by a fresh
        // projection. Drain the view's default-row assignment before the jump.
        const pane = returnViewport();
        if (pane && !treeActive && !galleryActive)
            pane.forceLayout();
        const snapshot = pending.hit.snapshot || JSON.stringify([
                                                                    {
                                                                        uri: pending.hit.uri,
                                                                        identity: pending.hit.identity
                                                                    }
                                                                ]);
        const row = owner.rowForSourceSnapshot(snapshot);
        if (row === -1)
            return;
        pendingSearchHit = null;
        if (row >= 0) {
            currentIndex = row;
            if (pane && !treeActive && !galleryActive)
                pane.currentIndex = row;
            moveCursor(row, Qt.NoModifier);
        }
    }
    function handleEmptyAction(owner, action) {
        if (!owner || owner !== activeDirectoryModel || owner.busy || owner.count
                || externalModalOpen || newFolderEditing)
            return;
        root.activated();
        root.forceActiveFocus();
        if (action === "search")
            root.searchEverywhere(JSON.parse(owner.filterStateJson()).text);
        else if (action === "up")
            navigateUp();
        else if (action === "properties") {
            const uri = owner.canonicalLocation(owner.location);
            if (uri.length)
                root.treePropertiesRequested(uri, owner.location);
        } else if (action === "retry") {
            if (owner.listingFailure === "cancelled")
                owner.retryListing();
            else
                owner.refresh();
        } else if (action === "clear")
            owner.clearFilter();
        else if (action === "hidden")
            root.currentIndex = owner.toggleHidden(root.currentIndex);
        else if (action === "paste" && pasteEnabled)
            requestPaste();
        else if (action === "create")
            beginNewFolder();
    }
    function chooseTemplate() {
        const owner = activeDirectoryModel;
        if (!owner || owner.busy || owner.creatingDirectory || newFolderEditing
                || externalModalOpen || owner.volumeReadOnly || !localTemplateTarget)
            return;
        const picker = templatePickerFactory.createObject(root, {
                                                              owner: owner,
                                                              directory: owner.location
                                                          });
        if (picker)
            picker.open();
    }
    readonly property Component templatePickerFactory: Dialog {
        id: picker
        required property FolderModel owner
        required property string directory
        property string key: ""
        property string suggested: ""
        readonly property var catalog: owner && owner.templateChoices.length ? JSON.parse(
                                                                                   owner.templateChoices) :
                                                                               ({
                                                                                    state: "loading"
                                                                                })
        readonly property bool validScope: owner && owner === root.activeDirectoryModel
                                           && owner.location === directory && root.visible
        onValidScopeChanged: if (!validScope && visible)
                                 close()
        property string catalogRequest: ""
        function dismissCatalog() {
            if (owner && catalogRequest.length && !key.length)
                owner.cancelTemplates(catalogRequest);
            catalogRequest = "";
        }
        onAboutToShow: catalogRequest = owner.loadTemplates()
        onAboutToHide: dismissCatalog()
        Component.onDestruction: dismissCatalog()
        onOpened: {
            if (choices.count)
                choices.forceActiveFocus();
            else
                cancelTemplate.forceActiveFocus();
        }
        onClosed: {
            if (validScope && key.length)
                root.beginCreationWithTemplate(true, key, suggested);
            else if (validScope)
                root.forceActiveFocus();
            destroy();
        }
        objectName: "templatePicker"
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(Theme.scaled(500), parent.width - Theme.space2XL)
        height: Math.min(Theme.scaled(400), parent.height - Theme.space2XL)
        padding: Theme.spaceL
        modal: true
        focus: true
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
        font.family: Theme.fontFamily
        background: Rectangle {
            color: Theme.surfaceContainerHigh
            radius: Theme.radiusDialog
            border.color: Theme.outline
            border.width: 1
        }
        header: Label {
            text: qsTr("Create from template…")
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontHeadline
            color: Theme.mOnSurface
            padding: Theme.spaceL
            bottomPadding: Theme.spaceS
            wrapMode: Text.Wrap
        }
        contentItem: Item {
            ListView {
                id: choices
                anchors.fill: parent
                anchors.bottomMargin: cancelTemplate.height + Theme.spaceS
                clip: true
                spacing: Theme.spaceS
                model: picker.catalog.rows || []
                activeFocusOnTab: count > 0
                onCountChanged: if (count && picker.opened)
                                    forceActiveFocus()
                ScrollBar.vertical: ScrollBar {}
                delegate: ToolbarButton {
                    required property int index
                    required property var modelData
                    onClicked: {
                        picker.key = modelData.key;
                        picker.suggested = modelData.name;
                        picker.close();
                    }
                    objectName: "templateChoice" + index
                    text: modelData.name
                    textAlignment: Text.AlignLeft
                    symbol: "description"
                    width: choices.width - Theme.spaceL
                    checked: ListView.isCurrentItem && choices.activeFocus
                    Keys.onReturnPressed: click()
                    Keys.onEnterPressed: click()
                }
                Label {
                    anchors.fill: parent
                    visible: choices.count === 0 && picker.catalog.state !== "loading"
                             && picker.catalog.state !== "cancelled"
                    text: {
                        switch (picker.catalog.state) {
                        case "error":
                            return qsTr("Cannot read the templates folder.");
                        case "disabled":
                            return qsTr("The templates folder is disabled in system settings.");
                        case "limit":
                            return qsTr("The templates folder contains more than 4096 entries.");
                        default:
                            return qsTr(
                                        "Add a regular file to your Templates folder to use it here.");
                        }
                    }
                    textFormat: Text.PlainText
                    font.family: Theme.fontFamily
                    font.pixelSize: Theme.fontBodyMedium
                    color: Theme.mOnSurface
                    wrapMode: Text.Wrap
                }
            }
            LoadingSkeleton {
                objectName: "templateLoading"
                anchors.fill: choices
                loading: picker.visible && picker.catalog.state === "loading"
                label: qsTr("Loading templates…")
                Accessible.role: Accessible.ProgressBar
            }
            ToolbarButton {
                id: cancelTemplate
                objectName: "cancelTemplateCatalog"
                onClicked: picker.close()
                anchors.bottom: parent.bottom
                anchors.right: parent.right
                text: qsTr("Cancel")
                symbol: "close"
                width: Math.min(implicitWidth, parent.width)
            }
        }
    }
    function beginNewFolder() {
        beginCreationWithTemplate(false);
    }
    function beginNewFile() {
        beginCreationWithTemplate(true);
    }
    function beginGroupSelection() {
        if (!canGroupSelection)
            return;
        const captured = selectionSourcesJson();
        if (!captured || captured === "[]") {
            transferProblem(qsTranslate("HicsFileManager",
                                        "The selection could not be captured. Select the files again."));
            return;
        }
        beginCreationWithTemplate(false, "", "", captured);
    }
    function beginCreation(file) {
        return beginCreationWithTemplate(file);
    }
    function beginCreationWithTemplate(file, key = "", suggested = "", group = "") {
        if (!writableLocation)
            return;
        const owner = activeDirectoryModel;
        const viewMode = mode;
        const tree = treeActive;
        const location = owner ? owner.location : "";
        cancelRepresentationCursor();
        if (!owner || owner.busy || owner.creatingDirectory || newFolderEditing
                || externalModalOpen)
            return;
        clearTypeAhead();
        owner.clearCreationError();
        closeContextMenus();
        if (owner !== activeDirectoryModel || viewMode !== mode || tree !== treeActive || location
                !== owner.location || externalModalOpen)
            return;
        const generation = ++entryEditGeneration;
        renameAdvance = null;
        entryEditOwner = owner;
        renamingEntry = false;
        templateKey = key;
        groupingSnapshot = group;
        newFileMode = file;
        newFolderEditing = true;
        creationEditor.text = suggested || (file ? qsTr("New file.txt") : qsTr("New folder"));
        if (generation === entryEditGeneration && newFolderEditing && !renamingEntry
                && entryEditOwner === owner && owner === activeDirectoryModel && viewMode === mode
                && tree === treeActive && location === owner.location && visible && enabled &&
                !externalModalOpen && !contextMenuVisible && root.Window.window)
            creationEditor.focusName();
    }
    function cancelNewFolder() {
        if (entryEditOwner && entryEditOwner.creatingDirectory) {
            entryEditOwner.cancelNamespaceEdit();
            return;
        }
        const next = renameAdvance;
        if (next)
            next.cancelled = true;
        newFolderEditing = false;
        renamingEntry = false;
        if (entryEditOwner)
            entryEditOwner.clearCreationError();
        if (next) {
            // Escape cancels the next editor, not an already committed mutation.
            // Keep its original receipt and result listener through publication.
            next.generation = entryEditGeneration;
            renameContinuation.restart();
        } else
            entryEditOwner = null;
        root.focusContent();
    }
    /// Re-read the folder's widths; called on navigation and after the model restores them.
    function reloadColumnWidths() {
        let parsed = [0, 0, 0, 0];
        try {
            const raw = activeDirectoryModel ? activeDirectoryModel.columnWidthsJson() : "";
            const value = JSON.parse(raw);
            // A stored value is only useful if it is an array of four numbers; anything
            // else (empty string, older format) falls back to the defaults.
            if (Array.isArray(value) && value.length >= 4)
                parsed = [Number(value[0]) || 0, Number(value[1]) || 0, Number(value[2]) || 0, Number(
                              value[3]) || 0];
        } catch (error) {
            parsed = [0, 0, 0, 0];
        }
        viewPurpose = activeDirectoryModel ? activeDirectoryModel.viewPurpose() : 0;
        columnWidths = parsed;
        propertyId = activeDirectoryModel ? activeDirectoryModel.propertyColumn() : "";
        detailMask = activeDirectoryModel ? activeDirectoryModel.detailColumns() : 0;
    }
    function setMode(value) {
        // A Columns projection owns the edit model: keep it alive until the draft
        // is committed or discarded, even for callers outside the toolbar.
        if (newFolderEditing)
            return;
        if (value === "provider" && !provider)
            return;
        const compact = value === "compactGrid";
        if (compact)
            value = "icons";
        if (compactRequested !== compact) {
            cancelBand();
            compactRequested = compact;
            if (mode === "icons" && value === mode)
                Qt.callLater(revealCompactCursor);
        }
        useProvider = value === "provider";
        if (useProvider)
            value = "list";
        if (mode === value || !["list", "icons", "tree", "columns", "gallery"].includes(value))
            return;
        cancelBand();
        const previousLocation = activeLocation;
        const lead = directoryModel.selectionLeadUri;
        const visualCursor = readyTreeItem ? readyTreeItem.currentUri : readyColumnsItem
                                             ? readyColumnsItem.currentUri :
                                               activeDirectoryModel.rowUri(currentIndex);
        representationCursorUri = lead.length && !projectionContainsUri(lead) ? lead : visualCursor
                                                                                || lead;
        representationLeadAtStage = lead;
        beginViewCrossfade();
        clearTypeAhead();
        if (columnsActive && value !== "columns") {
            if (!directoryModel.copyFilterFrom(activeDirectoryModel) ||
                    !directoryModel.loadProjection(previousLocation))
                return;
        }
        mode = value;
    }
    /// Kept for the existing call sites and probes.
    function setIcons(value) {
        setMode(value ? "icons" : "list");
    }
    function restoreZoom(pixels) {
        const index = Theme.iconSizes.indexOf(pixels);
        zoomLevel = index < 0 ? Theme.defaultZoom : index;
    }
    function selectProperty(key) {
        if (mode !== "list" || !activeDirectoryModel || activeDirectoryModel.busy ||
                !activeDirectoryModel.rememberProperty(key))
            return false;
        propertyId = key;
        ++detailRevision;
        return true;
    }
    function toggleDetailColumn(bit) {
        if (!activeDirectoryModel || activeDirectoryModel.busy)
            return;
        detailMask ^= bit;
        activeDirectoryModel.rememberColumns(showOwners, showTargets);
    }
    function changeZoom(steps) {
        setZoom(zoomLevel + steps);
    }
    function resetZoom() {
        setZoom(Theme.defaultZoom);
    }
    function setZoom(level, pointerRow = -1) {
        const next = Math.max(0, Math.min(Theme.iconSizes.length - 1, level));
        if (zoomLevel === next)
            return;
        const generation = ++zoomGeneration;
        const identity = activeDirectoryModel.rowIdentity(pointerRow >= 0 ? pointerRow :
                                                                            currentIndex);
        const owner = activeDirectoryModel;
        const pane = loader.item;
        zoomLevel = next;
        if (zoomFolder.length && typeof hicsPreferences !== "undefined")
            hicsPreferences.setFolderZoom(zoomFolder, Theme.iconSizes[next]);
        if (loader.item)
            loader.item.forceLayout();
        zoomNotice.restart();
        Qt.callLater(() => {
            if (generation !== zoomGeneration || owner !== activeDirectoryModel || pane
                    !== loader.item)
                return;
            const row = activeDirectoryModel.rowForIdentity(identity);
            if (loader.item && row >= 0) {
                loader.item.forceLayout();
                loader.item.positionViewAtIndex(row, ListView.Contain);
            }
        });
    }
    function handleZoomWheel(event, scenePoint = null) {
        if (event.angleDelta.y !== 0)
            wheelRemainder += event.angleDelta.y / 120;
        else
            wheelRemainder += event.pixelDelta.y / 40;
        const steps = Math.trunc(wheelRemainder);
        if (steps !== 0) {
            wheelRemainder -= steps;
            const grid = iconsActive && loader.item ? (loader.item.viewport || null) : null;
            const point = grid && scenePoint ? grid.contentItem.mapFromItem(null, scenePoint.x,
                                                                            scenePoint.y) : null;
            const row = point ? grid.indexAt(point.x, point.y) : -1;
            setZoom(zoomLevel + steps, row);
        }
        event.accepted = true;
    }
    onActiveLocationChanged: {
        keyboardSetRevision = null;
        pendingPublication = null;
        resetVim();
        cancelPendingOpen(false);
        recordColumnsLocation();
    }
    onActiveDirectoryModelChanged: {
        pendingPublication = null;
        reloadColumnWidths();
        filterCursorAnchor = null;
        cancelBand();
        cancelPendingOpen(false);
    }
    onNewFolderEditingChanged: if (!newFolderEditing) {
                                   groupingSnapshot = "";
                                   newFileMode = false;
                                   ++entryEditGeneration;
                                   outsideRenamePress = null;
                                   outsideRenameAttempt = null;
                               }
    Component.onDestruction: {
        directoryModel.finishSelectionPreview(false);
        disposing();
    }
    onExternalInputRevisionChanged: {
        outsideRenamePress = null;
        outsideRenameAttempt = null;
    }
    onPaneActiveChanged: if (!paneActive)
                             outsideRenameAttempt = null
    onExternalModalOpenChanged: if (externalModalOpen) {
                                    flight.departure = null;
                                    flight.reset();
                                    outsideRenameAttempt = null;
                                    if (band)
                                        cancelBand();
                                }
    onContextMenuShowingChanged: if (contextMenuShowing)
                                     outsideRenameAttempt = null
    onReloadTickChanged: reloadColumnWidths()
    onZoomFolderChanged: {
        ++zoomGeneration;
        wheelRemainder = 0;
        zoomNotice.stop();
        restoreZoom(zoomFolder.length && typeof hicsPreferences !== "undefined"
                    ? hicsPreferences.folderZoom(zoomFolder) : 0);
    }
    Connections {
        function onFilesCopiedToClipboard(count) {
            if (count > 0)
                root.vimRepeatAction = "copy";
        }
        function onRenameCommitted(sourceUri, targetUri) {
            if (sourceUri !== targetUri)
                root.vimRepeatAction = "rename";
        }
        function onTrashingChanged() {
            const model = root.directoryModel;
            if (model.trashing || !root.vimTrashPending)
                return;
            root.vimTrashPending = false;
            if (model.trashDone > 0 && model.trashDone === model.trashTotal && !model.trashError)
                root.vimRepeatAction = "trash";
        }
        target: root.vimRecording ? root.directoryModel : null
    }
    ArrowRepeat {
        id: arrowRepeat
    }
    Connections {
        function onContentYChanged() {
            ++root.hoverEpoch;
            if (root.activeDirectoryModel && root.activeDirectoryModel.count > 5000)
                Qt.callLater(root.prioritizeVisibleMetadata);
        }
        function onContentXChanged() {
            ++root.hoverEpoch;
            if (root.compactGrid && root.activeDirectoryModel.count > 5000)
                Qt.callLater(root.prioritizeVisibleMetadata);
        }
        target: loader.item && (root.mode === "list" || root.icons) ? (loader.item.viewport || null) :
                                                                      null
        ignoreUnknownSignals: true
    }
    Connections {
        function onAfterAnimating() {
            if (!root.imagesPending)
                return;
            root.imagesPending = false;
            root.directoryModel.flushThumbnailBatch();
        }
        target: root.Window.window
    }
    Connections {
        function onLocationChanged() {
            Qt.callLater(root.applyPreferredMode);
        }
        function onBusyChanged() {
            if (!root.directoryModel.busy)
                Qt.callLater(root.applyPreferredMode);
        }
        function onSelectionLeadUriChanged() {
            if (root.representationCursorUri.length && root.directoryModel.selectionLeadUri
                    !== root.representationLeadAtStage)
                root.cancelRepresentationCursor();
        }
        target: root.directoryModel
    }
    Connections {
        function onBusyChanged() {
            Qt.callLater(root.restoreRepresentationCursor);
        }
        function onCountChanged() {
            Qt.callLater(root.restoreRepresentationCursor);
        }
        function onTreeRowsChanged() {
            Qt.callLater(root.restoreRepresentationCursor);
        }
        target: root.activeDirectoryModel
    }
    // A transparent surface above ordinary controls receives a passive grab
    // before those controls accept the press. Popup overlays remain above it.
    Item {
        id: outsideInputLayer
        objectName: "renameOutsideInputLayer"
        parent: root.Window.contentItem
        anchors.fill: parent
        z: root.Overlay.overlay ? root.Overlay.overlay.z - 1 : 1
        visible: root.newFolderEditing && root.renamingEntry && root.visible && root.enabled
        enabled: visible && !creationEditor.nativeMenuVisible && !root.contextMenuShowing &&
                 !root.externalModalOpen
        containmentMask: QtObject {
            function contains(point: point): bool {
                return !creationEditor.containsEditingPoint(outsideInputLayer.mapToItem(null,
                                                                                        point.x, point.y));
            }
        }
        PassiveTapObserver {
            onPressedChanged: if (pressed)
                                  root.armOutsideRenamePress(point.scenePosition,
                                                             point.pressedButtons)
            onCanceled: root.outsideRenamePress = null
            onTapped: (eventPoint, button) => {
                const intent = root.outsideRenamePress;
                root.outsideRenamePress = null;
                if (button !== Qt.LeftButton || !root.outsideRenameCurrent(intent)
                        || intent.inputRevision !== root.externalInputRevision
                        || creationEditor.inputMethodComposing || intent.selection.text
                        !== creationEditor.text || creationEditor.containsEditingPoint(
                            point.scenePosition))
                    return;
                intent.focus = root.Window.window.activeFocusItem;
                root.outsideRenameAttempt = intent;
                creationEditor.submit(0, intent.selection);
            }
            objectName: "renameOutsideTapHandler"
            acceptedButtons: Qt.LeftButton
            gesturePolicy: TapHandler.DragThreshold
        }
    }
    Connections {
        function onActiveFocusItemChanged() {
            const intent = root.outsideRenameAttempt;
            if (intent && intent.focus !== root.Window.window.activeFocusItem)
                root.outsideRenameAttempt = null;
        }
        function onActiveChanged() {
            root.outsideRenameAttempt = null;
            root.outsideRenamePress = null;
        }
        target: root.Window.window
    }
    Timer {
        id: renameContinuation
        onTriggered: root.continueRename()
        interval: 0
    }
    Connections {
        function onFilterStateChanged() {
            if (root.pendingSearchHit)
                Qt.callLater(root.finishSearchHit);
        }
        function onBusyChanged() {
            if (root.pendingSearchHit)
                Qt.callLater(root.finishSearchHit);
        }
        function onRefreshingChanged() {
            if (root.pendingSearchHit)
                Qt.callLater(root.finishSearchHit);
        }
        function onSortingChanged() {
            if (root.pendingSearchHit)
                Qt.callLater(root.finishSearchHit);
        }
        target: root.activeDirectoryModel
    }
    Connections {
        function onSwitchingChanged() {
            if (!root.switching && root.pendingSearchHit)
                Qt.callLater(root.finishSearchHit);
        }
        target: root
    }
    // Keep the draft outside the recyclable content. Moving the viewport here
    // would change the very clipping decision which attaches the editor again.
    Rectangle {
        objectName: "detachedRenameSurface"
        visible: creationEditor.visible && creationEditor.renameMode && !creationEditor.anchored
        z: 1
        x: 0
        y: loader.y
        width: root.width
        height: Math.min(Math.max(0, root.height - y), creationEditor.height + Theme.small * 2)
        color: Theme.surfaceContainerHigh
        // Rows behind the shelf cannot accept a press, but wheel input must
        // still be able to bring the original file back into view.
        MouseArea {
            onWheel: event => event.accepted = false
            anchors.fill: parent
            acceptedButtons: Qt.AllButtons
        }
    }
    NewFolderEditor {
        id: creationEditor
        readonly property rect targetRect: root.renameTargetRect
        readonly property bool anchored: renameMode && targetRect.width > 0 && (!root.galleryActive
                                                                                || root.renameActionRect.width
                                                                                > 0)
        onCancelRequested: root.cancelNewFolder()
        onSynchronousRenameRejected: root.renameAdvance = null
        objectName: "newFolderEditor"
        z: 2
        targetUri: root.renameTargetUri
        inputRevision: root.externalInputRevision
        x: anchored ? Math.max(0, Math.min(root.width - width, targetRect.x)) : renameMode
                      ? Theme.small : 0
        // Keep the input frame inside the viewport; the taller action row may
        // use the existing gap above the pane without displacing the name.
        y: anchored ? Math.max(-fieldTop, Math.min(root.height - fieldBottom, targetRect.y
                                                   + targetRect.height / 2 - fieldCenter.y)) :
                      renameMode ? loader.y + Theme.small : 0
        width: anchored ? Math.min(root.width, targetRect.width, preferredRenameWidth) : renameMode
                          ? Math.min(Math.max(0, root.width - Theme.small * 2),
                                     preferredRenameWidth) : root.width
        anchoredPlacement: anchored
        viewportHeight: root.height
        viewportWidth: root.width
        sourceEntryRect: root.galleryActive && !anchored ? Qt.rect(0, 0, 0, 0) :
                                                           root.renameTargetEntryRect
        // A clipped ribbon never exports actions into window chrome. Keep the
        // same editor/draft in a measured, explicit pane surface until it fits.
        reservedActionRect: !root.galleryActive || !renameMode ? Qt.rect(0, 0, 0, 0) : anchored
                                                                 ? root.renameActionRect : Qt.rect(
                                                                       Theme.small, y + fieldBottom
                                                                       + Theme.small, Math.max(0,
                                                                                               root.width
                                                                                               - Theme.small
                                                                                               * 2), actionBlockHeight)
        viewportTop: loader.y
        visible: root.newFolderEditing
        directoryModel: root.entryEditOwner || root.activeDirectoryModel
        templateKey: root.templateKey
        groupingSnapshot: root.groupingSnapshot
        fileMode: root.newFileMode
        renameMode: root.renamingEntry
        galleryPlacement: root.galleryActive
        continuationPending: root.renameAdvance !== null
        outsideFocusAdmission: () => root.outsideRenameMayRestore()
        renameSubmissionAdmission: (direction, outside) => {
            if (!root.armRenameAdvance(direction))
                return false;
            root.entryCompletionInputRevision = root.externalInputRevision;
            return true;
        }
    }
    /// Width of a row's type icon. The header leaves the same space empty in its Name
    /// column, so a name starts at the same x in the header and in every row
    /// (REQ-VIEW-031). It is measured on the row's own symbol font, not assumed.
    TextMetrics {
        id: rowIconMetrics
        text: "folder"
        font.family: Theme.symbolFamily
        font.pixelSize: root.listGlyphSize
    }
    Timer {
        id: zoomNotice
        interval: 1200
    }
    Label {
        objectName: "zoomIndicator"
        z: 2
        visible: zoomNotice.running
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        padding: Theme.small
        //: %1 is a pixel measurement. Keep the unit separate.
        text: qsTr("Icon size: %1 px").arg(Format.number(root.icons && !root.compactGrid ? Theme.gridIcons[root.zoomLevel] : root.iconSize))
        color: Theme.mOnSurface
        background: Rectangle {
            color: Theme.surfaceContainerHigh
            radius: Theme.radiusMedium
            border.width: 1
            border.color: Theme.outline
        }
        Accessible.role: Accessible.StaticText
    }
}
