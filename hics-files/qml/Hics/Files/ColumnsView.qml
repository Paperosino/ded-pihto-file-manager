pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

// Miller columns. Directory data, identities, selection and mutations belong to the
// existing FolderModel. This component owns only the bounded chain and its viewport.
FocusScope {
    id: columns
    property string renameEditingUri: ""
    readonly property Item renameViewport: {
        // itemAtIndex() alone is not observable when the delegate appears later.
        // Follow the live children and admit only the current, unpooled card.
        if (!viewport.contentItem)
            return null;
        for (const card of viewport.contentItem.children) {
            if (card.index === activeColumn && viewport.itemAtIndex(activeColumn) === card)
                return card.renameViewport;
        }
        return null;
    }
    property string initialCursorUri: ""
    property string initialLocation: ""
    // Pure URI normalization is delegated to the core-backed model invokable. JavaScript
    // decodeURIComponent would corrupt raw Linux bytes, and encodeURIComponent has a
    // different unreserved-character set from the application's canonical URI format.
    property var pathResolver: null
    property bool interactionEnabled: true
    property int watchActivity: 0
    readonly property int cacheLimit: 32
    readonly property int depthLimit: 64
    readonly property int defaultColumnWidth: 220
    readonly property int minimumColumnWidth: Theme.scaled(140)
    readonly property int maximumColumnWidth: 480
    readonly property int rowHeight: Math.max(Theme.touchRowMinimum, Math.round(
                                                  Theme.rowHeights[Theme.defaultZoom]
                                                  * Theme.uiScale))
    property int activeColumn: 0
    property int currentIndex: -1
    property string error: ""
    property var cache: []
    property int cacheRevision: 0
    property int useCounter: 0
    readonly property int columnCount: chain.count
    readonly property int cachedModelCount: cache.length
    readonly property var activeDirectoryModel: {
        cacheRevision;
        return activeColumn >= 0 && activeColumn < chain.count ? chain.get(activeColumn).folderModel :
                                                                 null;
    }
    readonly property string activeLocation: activeColumn >= 0 && activeColumn < chain.count
                                             ? chain.get(activeColumn).uri : ""
    /// Starting point of the cached chain. A representation change uses activeLocation
    /// instead, so the active directory and its selected entries remain representable.
    readonly property string rootLocation: chain.count > 0 ? chain.get(0).uri : ""
    readonly property string currentUri: {
        previewRevision;
        cacheRevision;
        // A filter can remove the row before the deferred cursor restore.
        return activeDirectoryModel && currentIndex >= 0 && currentIndex
                < activeDirectoryModel.count ? activeDirectoryModel.rowUri(currentIndex) : "";
    }
    property bool previewEnabled: true
    property int previewRevision: 0
    property bool previewImageFailed: false
    property string previewImageSource: ""
    property string renderedPreviewSnapshot: ""
    readonly property string previewSnapshot: {
        previewRevision;
        const model = activeDirectoryModel;
        if (!previewEnabled || !visible || !model || model.busy || model.refreshing || currentIndex
                < 0 || model.selectedCount !== 1 || model.isDirectoryRow(currentIndex) ||
                !selectedOnly(model, currentIndex))
            return "";
        return model.rowSourceSnapshot(currentIndex);
    }
    readonly property string previewUri: previewSnapshot.length ? currentUri : ""
    property string previewName: ""
    readonly property real contentX: 0
    readonly property real contentY: 0
    property bool allowPaste: false
    signal interacted
    signal viewportShrunk(var viewport, real previousHeight)
    signal activeDirectoryChanged(var directoryModel)
    signal emptyAction(var owner, string action)
    signal activationRequested(int row)
    signal newTabUriRequested(string uri, bool directory)
    signal contextOpenRequested(int row, bool ask)
    signal quickViewRequested(int row)
    signal propertiesRequested(int row)
    signal contextMenuRequested(int row, real sceneX, real sceneY)
    signal copyToRequested
    signal moveToRequested

    function invalidatePreview() {
        ++previewRevision;
    }
    function updatePreview(retry) {
        const snapshot = previewSnapshot;
        if (!retry && snapshot === renderedPreviewSnapshot)
            return;
        // Clear the old payload before publishing the next identifying fields.
        filePreview.cancel();
        previewImageSource = "";
        previewImageFailed = false;
        renderedPreviewSnapshot = "";
        previewName = "";
        if (!snapshot.length || !activeDirectoryModel || activeDirectoryModel.rowForSourceSnapshot(
                    snapshot) !== currentIndex)
            return;
        renderedPreviewSnapshot = snapshot;
        previewName = activeDirectoryModel.rowName(currentIndex);
        if (retry)
            filePreview.inspect(activeDirectoryModel.rowUri(currentIndex));
        else
            filePreview.inspectPassive(activeDirectoryModel.rowUri(currentIndex));
        previewLayout.restart();
    }
    function deferNavigation(index, reveal, activate, takeFocus) {
        deferredNavigation.requests = deferredNavigation.requests.concat([
                                                                             {
                                                                                 index: index,
                                                                                 uri: chain.get(
                                                                                          index).uri,
                                                                                 reveal: reveal,
                                                                                 activate: activate,
                                                                                 takeFocus:
                                                                                 takeFocus
                                                                             }
                                                                         ]);
        deferredNavigation.restart();
    }
    function previewErrorText(code) {
        switch (code) {
        case "cloud":
            const size = Format.dataSizeText(previewSnapshot.length ? activeDirectoryModel.selectedSizeBytes : "");
            //: %1 is the file size reported by the directory listing, before any download.
            return size ? qsTr("Cloud file · %1. Load preview to view contents.").arg(size)
                        : qsTr("Cloud file. Load the preview to view its contents.");
        case "unsupported":
            return qsTr("No preview is available for this type. Open the file to view it.");
        case "encoding_unsupported":
            return qsTr("This text encoding is not supported by quick preview.");
        case "image_too_large":
            return qsTr("The image is too large for quick preview.");
        case "source_changed":
            return qsTr("The file changed while the preview was being prepared. Try again.");
        case "not_regular":
            return qsTr(
                        "Quick preview supports regular files. Symbolic links and special files are not followed.");
        case "timeout":
            return qsTr("Preparing the preview took too long. Try again.");
        case "helper_unavailable":
            return qsTr("The preview helper is not installed or could not be started.");
        case "read_failed":
            return qsTr("The file could not be read for preview.");
        case "decode_failed":
            return qsTr("The image could not be decoded.");
        default:
            return qsTr("The preview could not be prepared.");
        }
    }

    // Raw names never pass through decodeURIComponent: a Linux name need not be UTF-8.
    // FolderModel accepts exact file URIs, or an absolute Unicode path from the address bar.
    function locationKey(value) {
        if (typeof value !== "string" || value.length === 0 || !pathResolver)
            return "";
        return pathResolver.canonicalLocation(value);
    }

    function cached(uri) {
        return cache.find(entry => entry.uri === uri) || null;
    }
    function chainIndex(uri) {
        for (let index = 0; index < chain.count; ++index)
            if (chain.get(index).uri === uri)
                return index;
        return -1;
    }
    function stateFor(uri) {
        const index = chainIndex(uri);
        if (index >= 0)
            return chain.get(index);
        const entry = cached(uri);
        return entry || ({
                             cursorIdentity: "",
                             anchorIdentity: "",
                             offset: 0,
                             widthPx: defaultColumnWidth
                         });
    }
    function visibleColumn(index) {
        let left = 0;
        for (let i = 0; i < index; ++i)
            left += chain.get(i).widthPx;
        return index >= 0 && index < chain.count && left < viewport.leadingOffset + viewport.width
                && left + chain.get(index).widthPx > viewport.leadingOffset;
    }
    function touchDirectoryWatchers() {
        if (!visible)
            return;
        for (const entry of cache) {
            const index = chainIndex(entry.uri);
            if (index >= 0 && (index === activeColumn || visibleColumn(index)))
                entry.folderModel.touchWatcher();
        }
    }
    function syncActivity() {
        for (const entry of cache) {
            const index = chainIndex(entry.uri);
            entry.folderModel.setWatchActivity(index === activeColumn ? watchActivity : index >= 0
                                                                        && visibleColumn(index)
                                                                        ? Math.max(1,
                                                                                   watchActivity) :
                                                                          3);
        }
    }
    function savePosition(index) {
        if (index < 0 || index >= chain.count)
            return;
        const card = viewport.itemAtIndex(index);
        if (card)
            card.savePosition();
    }
    function copyState(index, cursor, anchor, offset) {
        if (index < 0 || index >= chain.count)
            return;
        const item = chain.get(index);
        chain.setProperty(index, "cursorIdentity", cursor);
        chain.setProperty(index, "anchorIdentity", anchor);
        chain.setProperty(index, "offset", offset);
        const entry = cached(item.uri);
        if (entry) {
            entry.cursorIdentity = cursor;
            entry.anchorIdentity = anchor;
            entry.offset = offset;
        }
    }
    function rememberCursor(index, model, row) {
        // A key can arrive after listing publication but before the delegate's
        // first restore. Commit identity independently of scroll geometry.
        const snapshot = model.rowSourceSnapshot(row);
        if (!snapshot.length || index < 0 || index >= chain.count)
            return;
        const item = chain.get(index);
        if (item.folderModel === model && item.cursorIdentity !== snapshot)
            copyState(index, snapshot, item.anchorIdentity, item.offset);
    }
    function makeRoom() {
        if (cache.length < cacheLimit)
            return true;
        let victim = null;
        for (const entry of cache) {
            const index = chainIndex(entry.uri);
            if (index === activeColumn || (index >= 0 && visibleColumn(index)))
                continue;
            // Never cancel a user's admitted mutation merely to make a column cache slot.
            if (entry.folderModel.trashing || entry.folderModel.creatingDirectory)
                continue;
            if (!victim || entry.used < victim.used)
                victim = entry;
        }
        if (!victim) {
            error = qsTr(
                        "All cached folders are in use. Finish an operation or narrow the window before opening another folder.");
            return false;
        }
        const index = chainIndex(victim.uri);
        if (index >= 0) {
            savePosition(index);
            // Cursor and scroll anchors are exact URI + local identity snapshots;
            // unlike listing-local EntryIds they remain safe across model eviction.
            chain.setProperty(index, "folderModel", null);
        }
        cache = cache.filter(entry => entry !== victim);
        victim.folderModel.stopWatching();
        victim.folderModel.destroy();
        ++cacheRevision;
        return true;
    }
    function acquire(uri) {
        let entry = cached(uri);
        if (entry) {
            entry.used = ++useCounter;
            return entry.folderModel;
        }
        if (!makeRoom())
            return null;
        const directory = directoryFactory.createObject(columns);
        if (!directory) {
            error = qsTr("Could not create a directory column.");
            return null;
        }
        directory.setWatchActivity(watchActivity);
        if (!directory.attachSelectionContext(pathResolver) || !directory.loadProjection(uri)) {
            error = directory.error || qsTr("Choose an absolute local folder.");
            directory.destroy();
            return null;
        }
        const previous = stateFor(uri);
        entry = {
            uri: uri,
            folderModel: directory,
            used: ++useCounter,
            cursorIdentity: previous.cursorIdentity,
            anchorIdentity: previous.anchorIdentity,
            offset: previous.offset,
            widthPx: previous.widthPx
        };
        cache = cache.concat([entry]);
        ++cacheRevision;
        return directory;
    }
    function ensureColumn(index) {
        if (index < 0 || index >= chain.count)
            return null;
        const item = chain.get(index);
        if (item.folderModel)
            return item.folderModel;
        const model = acquire(item.uri);
        if (model)
            chain.setProperty(index, "folderModel", model);
        return model;
    }
    function navigate(location, representationOnly) {
        if (chain.count > 0)
            interacted();
        const uri = locationKey(location);
        if (!uri) {
            error = qsTr("Choose an absolute local folder.");
            return false;
        }
        error = "";
        for (let i = 0; i < chain.count; ++i)
            savePosition(i);
        const previousModel = activeDirectoryModel;
        const model = acquire(uri);
        if (!model)
            return false;
        if (previousModel && model !== previousModel && !model.copyFilterFrom(previousModel))
            return false;
        if (!representationOnly && !pathResolver.beginSelectionNavigation(uri))
            return false;
        const previous = stateFor(uri);
        chain.clear();
        chain.append({
                         uri: uri,
                         folderModel: model,
                         widthPx: previous.widthPx,
                         cursorIdentity: previous.cursorIdentity,
                         anchorIdentity: previous.anchorIdentity,
                         offset: previous.offset
                     });
        activeColumn = 0;
        currentIndex = -1;
        viewport.scrollFromStart(0);
        ++cacheRevision;
        syncActivity();
        deferNavigation(0, false, true, false);
        return true;
    }
    function truncateAfter(index) {
        if (index + 1 >= chain.count)
            return;
        for (let i = index + 1; i < chain.count; ++i)
            savePosition(i);
        chain.remove(index + 1, chain.count - index - 1);
        if (activeColumn > index)
            activeColumn = index;
        ++cacheRevision;
        syncActivity();
    }
    function activateColumn(index, takeFocus) {
        if (takeFocus)
            interacted();
        if (index < 0 || index >= chain.count)
            return;
        const changing = index !== activeColumn;
        const previouslyLoaded = chain.get(index).folderModel !== null;
        if (changing)
            savePosition(activeColumn);
        const previousModel = activeDirectoryModel;
        const target = ensureColumn(index);
        if (!target)
            return;
        if (changing && previousModel && !target.copyFilterFrom(previousModel))
            return;
        if (changing && !pathResolver.beginSelectionNavigation(chain.get(index).uri))
            return;
        activeColumn = index;
        const entry = cached(chain.get(index).uri);
        if (entry)
            entry.used = ++useCounter;
        const card = viewport.itemAtIndex(index);
        if (card && (changing || !previouslyLoaded))
            card.restorePosition();
        else if (card)
            currentIndex = card.cursorIndex;
        else
            currentIndex = -1;
        ensureVisible(index);
        syncActivity();
        if (takeFocus)
            forceActiveFocus(Qt.OtherFocusReason);
    }
    function ensureVisible(index) {
        if (index < 0 || index >= chain.count)
            return;
        // Appending a column queues ListView layout. Flush it before clamping
        // against contentWidth, otherwise the new child can remain clipped.
        viewport.forceLayout();
        let left = 0;
        for (let i = 0; i < index; ++i)
            left += chain.get(i).widthPx;
        const right = left + chain.get(index).widthPx;
        const maximum = Math.max(0, viewport.contentWidth - viewport.width);
        if (left < viewport.leadingOffset)
            viewport.scrollFromStart(Math.max(0, left));
        else if (right > viewport.leadingOffset + viewport.width)
            viewport.scrollFromStart(Math.min(maximum, Math.max(0, right - viewport.width)));
        syncActivity();
    }
    function selectedOnly(model, row) {
        if (!model || row < 0 || model.selectedCount !== 1)
            return false;
        try {
            const selected = JSON.parse(model.selectedSourcesJson());
            return selected.length === 1 && selected[0].uri === model.rowUri(row);
        } catch (failure) {
            return false;
        }
    }
    function followSelection(index, row, takeFocus) {
        if (index < 0 || index >= chain.count)
            return false;
        const model = chain.get(index).folderModel;
        if (!selectedOnly(model, row) || !model.isDirectoryRow(row)) {
            truncateAfter(index);
            return false;
        }
        const uri = model.rowUri(row);
        if (index + 1 < chain.count && chain.get(index + 1).uri === uri) {
            if (takeFocus)
                activateColumn(index + 1, true);
            return true;
        }
        if (index + 1 >= depthLimit) {
            error = qsTr(
                        "The maximum depth is 64 columns. Open this folder as a new starting point to continue.");
            return false;
        }
        const next = acquire(uri);
        if (!next)
            return false;
        truncateAfter(index);
        const previous = stateFor(uri);
        chain.append({
                         uri: uri,
                         folderModel: next,
                         widthPx: previous.widthPx,
                         cursorIdentity: previous.cursorIdentity,
                         anchorIdentity: previous.anchorIdentity,
                         offset: previous.offset
                     });
        syncActivity();
        deferNavigation(index + 1, true, takeFocus, true);
        return true;
    }
    function choose(index, row, modifiers, follow) {
        interacted();
        if (!interactionEnabled || index < 0 || index >= chain.count)
            return;
        const model = ensureColumn(index);
        if (!model || model.busy || row < 0 || row >= model.count)
            return;
        activateColumn(index, false);
        const card = viewport.itemAtIndex(index);
        if (card)
            card.setCursor(row);
        currentIndex = row;
        rememberCursor(index, model, row);
        model.selectRow(row, ((modifiers & Qt.ControlModifier) ? 1 : 0) | ((modifiers
                                                                            & Qt.ShiftModifier) ? 2 :
                                                                                                  0));
        if (card)
            card.savePosition();
        if (follow)
            followSelection(index, row, false);
        forceActiveFocus(Qt.MouseFocusReason);
    }
    function moveCursor(delta, edge, modifiers) {
        interacted();
        const model = activeDirectoryModel;
        if (!model || model.busy || model.count === 0)
            return;
        const row = edge < 0 ? 0 : edge > 0 ? model.count - 1 : Math.max(0, Math.min(model.count - 1,
                                                                                     (currentIndex
                                                                                      < 0 ? 0 : currentIndex)
                                                                                     + delta));
        const card = viewport.itemAtIndex(activeColumn);
        if ((modifiers & Qt.ControlModifier) && !(modifiers & Qt.ShiftModifier)) {
            // Ctrl+navigation moves only the cursor, never toggles the visited row.
            if (card)
                card.setCursor(row);
            currentIndex = row;
            rememberCursor(activeColumn, model, row);
            model.moveSelectionCursor(row);
            if (card)
                card.savePosition();
        } else {
            // Keyboard range extension starts at the pre-move cursor. Mouse Shift-click
            // deliberately does not invent an anchor when the selection has none.
            if (modifiers & Qt.ShiftModifier)
                model.anchorRange(currentIndex >= 0 ? currentIndex : 0);
            choose(activeColumn, row, modifiers, true);
        }
        if (card)
            card.revealCursor();
    }
    function openCurrent(ask) {
        interacted();
        const model = activeDirectoryModel;
        if (!model || model.busy || currentIndex < 0)
            return;
        if (model.isDirectoryRow(currentIndex)) {
            if (!selectedOnly(model, currentIndex))
                model.selectRow(currentIndex, 0);
            // Keyboard Right admits the child independently of whether a card is visible.
            followSelection(activeColumn, currentIndex, true);
        } else {
            if (ask)
                contextOpenRequested(currentIndex, true);
            else
                activationRequested(currentIndex);
        }
    }
    function dismissRightColumns() {
        if (activeColumn + 1 >= chain.count)
            return false;
        truncateAfter(activeColumn);
        ensureVisible(activeColumn);
        forceActiveFocus(Qt.OtherFocusReason);
        return true;
    }
    readonly property string parentTarget: activeColumn > 0 && activeColumn < chain.count ?
          chain.get(activeColumn - 1).uri : pathResolver && activeLocation ?
          pathResolver.parentLocation(activeLocation) : ""
    function goUp() {
        interacted();
        if (activeColumn > 0) {
            activateColumn(activeColumn - 1, true);
            return true;
        }
        return parentTarget.length > 0 && navigate(parentTarget);
    }
    function setColumnWidth(index, width) {
        if (index < 0 || index >= chain.count || !Number.isFinite(width))
            return;
        const bounded = Math.max(minimumColumnWidth, Math.min(maximumColumnWidth, Math.round(
                                                                  width)));
        chain.setProperty(index, "widthPx", bounded);
        const entry = cached(chain.get(index).uri);
        if (entry)
            entry.widthPx = bounded;
        activeReveal.restart();
    }
    function indexAt(x, y) {
        const card = viewport.itemAtIndex(activeColumn);
        if (!card)
            return -1;
        const point = card.mapFromItem(columns, x, y);
        return card.indexAt(point.x, point.y);
    }
    function positionViewAtIndex(index, mode) {
        const card = viewport.itemAtIndex(activeColumn);
        if (card)
            card.positionViewAtIndex(index, mode);
    }
    function cancelEntryCompletion() {
        if (!entryCompletion)
            return;
        entryCompletion.stop();
        entryCompletion.snapshot = "";
        entryCompletion.owner = null;
    }
    function completeEntryEdit(owner, row) {
        if (!owner || owner !== activeDirectoryModel || activeColumn < 0 || activeColumn
                >= chain.count)

            return;
        const snapshot = owner.rowSourceSnapshot(row);
        if (!snapshot.length)
            return;
        entryCompletion.owner = owner;
        entryCompletion.column = activeColumn;
        entryCompletion.uri = chain.get(activeColumn).uri;
        entryCompletion.snapshot = snapshot;
        entryCompletion.restart();
    }
    function forceLayout() {
        viewport.forceLayout();
    }
    function refresh() {
        if (activeDirectoryModel)
            activeDirectoryModel.refresh();
    }
    function setWatchActivity(state) {
        watchActivity = state;
        syncActivity();
    }
    function handleKey(event) {
        if (!interactionEnabled || (event.modifiers & (Qt.AltModifier | Qt.MetaModifier)))
            return false;
        if (arrowRepeat.consume(event))
            return true;
        switch (event.key) {
        case Qt.Key_Up:
            moveCursor(-1, 0, event.modifiers);
            break;
        case Qt.Key_Down:
            moveCursor(1, 0, event.modifiers);
            break;
        case Qt.Key_Home:
            moveCursor(0, -1, event.modifiers);
            break;
        case Qt.Key_End:
            moveCursor(0, 1, event.modifiers);
            break;
        case Qt.Key_PageUp:
            moveCursor(-Math.max(1, Math.floor(viewport.height / rowHeight)), 0, event.modifiers);
            break;
        case Qt.Key_PageDown:
            moveCursor(Math.max(1, Math.floor(viewport.height / rowHeight)), 0, event.modifiers);
            break;
        case Qt.Key_Left:
            if (event.modifiers & (Qt.ControlModifier | Qt.ShiftModifier))
                return false;
            goUp();
            break;
        case Qt.Key_Right:
            if (event.modifiers & (Qt.ControlModifier | Qt.ShiftModifier))
                return false;
            if (activeDirectoryModel && currentIndex >= 0 && activeDirectoryModel.isDirectoryRow(
                        currentIndex))
                openCurrent(false);
            break;
        case Qt.Key_Return:
        case Qt.Key_Enter:
            if (event.isAutoRepeat || event.modifiers)
                return false;
            openCurrent(false);
            break;
        case Qt.Key_Space:
            if (event.isAutoRepeat || event.modifiers || currentIndex < 0)
                return false;
            quickViewRequested(currentIndex);
            break;
        default:
            return false;
        }
        event.accepted = true;
        return true;
    }
    onInteracted: cancelEntryCompletion()

    onPreviewSnapshotChanged: updatePreview(false)
    onCurrentIndexChanged: {
        const card = viewport.itemAtIndex(activeColumn);
        if (card && activeDirectoryModel && currentIndex >= -1 && currentIndex
                < activeDirectoryModel.count)
            card.setCursor(currentIndex);
    }
    onActiveDirectoryModelChanged: {
        cancelEntryCompletion();
        activeDirectoryChanged(activeDirectoryModel);
    }
    onActiveLocationChanged: cancelEntryCompletion()
    onWatchActivityChanged: syncActivity()
    onVisibleChanged: {
        if (!visible)
            for (const entry of cache)
                entry.folderModel.setWatchActivity(3);
        else
            syncActivity();
    }
    Component.onCompleted: if (initialLocation.length)
                               navigate(initialLocation, true)
    Component.onDestruction: {
        previewLayout.stop();
        previewInvalidation.stop();
        activeReveal.stop();
        deferredNavigation.stop();
        deferredNavigation.requests = [];
        filePreview.cancel();
        for (const entry of cache)
            entry.folderModel.stopWatching();
    }
    Keys.onPressed: event => {
        if (handleKey(event))
            event.accepted = true;
    }
    objectName: "columnsView"
    ArrowRepeat {
        id: arrowRepeat
    }

    ListModel {
        id: chain
        dynamicRoles: true
    }
    Component {
        id: directoryFactory
        FolderModel {}
    }
    PreviewModel {
        id: filePreview
        objectName: "columnsPreviewModel"
    }
    Connections {
        function onImageSourceChanged() {
            columns.previewImageFailed = false;
            columns.previewImageSource = filePreview.imageSource;
        }
        target: filePreview
    }
    // Unlike engine-wide callLater callbacks, these deferred tasks die with the view.
    Timer {
        id: previewLayout
        onTriggered: {
            if (!renderedPreviewSnapshot.length)
                return;
            viewport.forceLayout();
            let right = viewport.footerItem ? viewport.footerItem.width : 0;
            for (let i = 0; i < chain.count; ++i)
                right += chain.get(i).widthPx;
            // Reveal the optional final column without moving the active directory.
            if (right > viewport.leadingOffset + viewport.width)
                viewport.scrollFromStart(Math.min(Math.max(0, viewport.contentWidth
                                                           - viewport.width), Math.max(0, right
                                                                                       - viewport.width)));
            // Preview is optional: on a narrow pane it must not scroll the
            // active directory entirely outside the clipped viewport.
            columns.ensureVisible(columns.activeColumn);
        }
        interval: 0
    }
    Timer {
        id: previewInvalidation
        onTriggered: columns.invalidatePreview()
        interval: 0
    }
    Timer {
        id: activeReveal
        onTriggered: columns.ensureVisible(columns.activeColumn)
        interval: 0
    }
    Timer {
        id: deferredNavigation
        property var requests: []
        onTriggered: {
            const pending = requests;
            requests = [];
            for (const request of pending) {
                if (request.index < 0 || request.index >= chain.count || chain.get(
                            request.index).uri !== request.uri)
                    continue;
                if (request.reveal)
                    columns.ensureVisible(request.index);
                if (request.activate)
                    columns.activateColumn(request.index, request.takeFocus);
            }
        }
        interval: 0
    }
    Timer {
        id: entryCompletion
        property FolderModel owner: null
        property int column: -1
        property string uri: ""
        property string snapshot: ""
        onTriggered: {
            if (!snapshot.length)
                return;
            if (!owner || owner !== columns.activeDirectoryModel || column !== columns.activeColumn
                    || column < 0 || column >= chain.count || chain.get(column).uri !== uri
                    || chain.get(column).folderModel !== owner) {
                snapshot = "";
                owner = null;
                return;
            }
            // directoryCreated can precede refreshing=false. Resolve the captured
            // new identity only after publication, never reuse its transient row.
            const row = owner.rowForSourceSnapshot(snapshot);
            if (row === -1)
                return;
            const state = chain.get(column);
            const anchor = state.anchorIdentity.length ? owner.rowForSourceSnapshot(
                                                             state.anchorIdentity) : -2;
            if (anchor === -1)
                return;
            if (row >= 0) {
                columns.copyState(column, snapshot, anchor >= 0 ? state.anchorIdentity : snapshot,
                                  anchor >= 0 ? state.offset : 0);
                columns.ensureVisible(column);
                const card = viewport.itemAtIndex(column);
                if (card && card.ownsSlot() && card.folderModel === owner) {
                    card.restorePosition();
                    card.setCursor(row);
                    columns.currentIndex = row;
                    card.revealCursor();
                    card.savePosition();
                } else {
                    // A future live card must restore the completed entry visibly.
                    columns.copyState(column, snapshot, snapshot, 0);
                    columns.currentIndex = row;
                }
            }
            snapshot = "";
            owner = null;
        }
        interval: 0
    }
    Connections {
        // A single-selection change need not change selectedCount. Re-evaluate
        // after the whole model publication, including identity/projection updates.
        function onDataChanged() {
            previewInvalidation.restart();
        }
        function onRefreshApplied() {
            previewInvalidation.restart();
            if (entryCompletion.snapshot.length)
                entryCompletion.restart();
        }
        function onSortApplied() {
            previewInvalidation.restart();
            if (entryCompletion.snapshot.length)
                entryCompletion.restart();
        }
        function onBusyChanged() {
            if (entryCompletion.snapshot.length)
                entryCompletion.restart();
        }
        function onRefreshingChanged() {
            if (entryCompletion.snapshot.length)
                entryCompletion.restart();
        }
        function onSortingChanged() {
            if (entryCompletion.snapshot.length)
                entryCompletion.restart();
        }
        target: columns.activeDirectoryModel
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0
        RowLayout {
            Layout.fillWidth: true
            Item {
                Layout.fillWidth: true
            }
            ToolbarButton {
                onClicked: columns.previewEnabled = !columns.previewEnabled
                objectName: "columnsPreviewToggle"
                text: columns.previewEnabled ? qsTr("Hide preview") : qsTr("Show preview")
                Accessible.name: text
            }
        }
        CopyableMessage {
            objectName: "columnsError"
            Layout.fillWidth: true
            visible: columns.error.length > 0
            text: columns.error
            textFormat: Text.PlainText
            wrapMode: Text.Wrap
            color: Theme.error
            padding: Theme.spaceM
        }
        ListView {
            id: viewport
            // The first RTL card ends at zero. Its leading edge is at the
            // right side of the viewport, so a reset must place contentX at -width.
            readonly property bool reverseFlow: effectiveLayoutDirection === Qt.RightToLeft
            readonly property real leadingOffset: reverseFlow ? -contentX - width : contentX
            function scrollFromStart(offset) {
                contentX = reverseFlow ? -width - offset : offset;
            }
            onMovementEnded: columns.syncActivity()
            onWidthChanged: {
                columns.ensureVisible(columns.activeColumn);
                columns.syncActivity();
            }
            objectName: "columnsViewport"
            Layout.fillWidth: true
            Layout.fillHeight: true
            orientation: ListView.Horizontal
            model: chain
            clip: true
            // Keep horizontal cards out of a reuse pool while each owns a
            // nested DelegateModel and a replaceable cached FolderModel.
            reuseItems: false
            cacheBuffer: Math.max(0, width)
            boundsBehavior: Flickable.StopAtBounds
            keyNavigationEnabled: false
            ScrollBar.horizontal: ScrollBar {
                policy: ScrollBar.AsNeeded
            }
            add: Transition {
                ParallelAnimation {
                    NumberAnimation {
                        property: "opacity"
                        from: 0
                        to: 1
                        duration: Motion.viewDuration
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Motion.viewCurve
                    }
                    NumberAnimation {
                        property: "revealOffset"
                        from: Theme.spaceS
                        to: 0
                        duration: Motion.viewDuration
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Motion.viewCurve
                    }
                }
            }
            footer: Rectangle {
                id: previewPanel
                objectName: "columnsPreviewPanel"
                width: columns.renderedPreviewSnapshot.length ? 320 : 0
                height: viewport.height
                visible: width > 0
                opacity: columns.renderedPreviewSnapshot.length ? 1 : 0
                clip: true
                color: Theme.surfaceContainerLow
                border.width: 1
                border.color: Theme.outline
                Behavior on opacity {
                    NumberAnimation {
                        duration: Motion.viewDuration
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Motion.viewCurve
                    }
                }
                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: Theme.spaceM
                    spacing: Theme.spaceM
                    Label {
                        Layout.fillWidth: true
                        text: columns.previewName
                        textFormat: Text.PlainText
                        elide: Text.ElideMiddle
                        font.family: Theme.fontFamily
                        font.pixelSize: Theme.fontLarge
                        color: Theme.mOnSurface
                    }
                    BusyIndicator {
                        Layout.alignment: Qt.AlignHCenter
                        visible: filePreview.busy || previewImage.status === Image.Loading
                        running: visible && !Motion.reduced
                        Accessible.name: qsTr("Preparing preview")
                    }
                    Item {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        Image {
                            id: previewImage
                            onStatusChanged: if (status === Image.Error) {
                                                 columns.previewImageFailed = true;
                                                 columns.previewImageSource = "";
                                             }
                            objectName: "columnsPreviewImage"
                            anchors.fill: parent
                            visible: !filePreview.busy && filePreview.kind === "image" &&
                                     !columns.previewImageFailed
                            asynchronous: true
                            cache: false
                            source: columns.previewImageSource
                            fillMode: Image.PreserveAspectFit
                            sourceSize.width: 1600
                            sourceSize.height: 1200
                            Accessible.role: Accessible.Graphic
                            Accessible.name: columns.previewName
                        }
                        DocumentScroll {
                            id: columnsTextScroll
                            anchors.fill: parent
                            visible: !filePreview.busy && filePreview.kind === "text"
                            clip: true
                            TextArea {
                                id: columnsText
                                objectName: "columnsPreviewText"
                                text: filePreview.text
                                ContextMenu.menu: ReadOnlyTextMenu { editor: columnsText }
                                onTextChanged: {
                                    cursorPosition = 0;
                                    columnsTextScroll.rewind();
                                }
                                readOnly: true
                                selectByMouse: true
                                persistentSelection: true
                                implicitHeight: Math.min(Math.max(Theme.touchTargetSize,
                                                                  contentHeight + topPadding
                                                                  + bottomPadding), Math.max(
                                                             Theme.touchTargetSize, 40
                                                             * columnsMetrics.height + topPadding
                                                             + bottomPadding))
                                height: implicitHeight
                                font.pixelSize: Theme.fontNormal
                                wrapMode: TextEdit.Wrap
                                textFormat: TextEdit.PlainText
                                font.family: Theme.fontFamily
                                color: Theme.mOnSurface
                                selectionColor: Theme.primaryContainer
                                selectedTextColor: Theme.mOnPrimaryContainer
                                Accessible.name: qsTr("File text preview")
                                background: Rectangle {
                                    color: Theme.surfaceContainer
                                    radius: Theme.radiusSmall
                                    border.width: parent.activeFocus ? Theme.focusStrokeWidth : 0
                                    border.color: Theme.focusRingColor
                                }
                                FontMetrics {
                                    id: columnsMetrics
                                    font: columnsText.font
                                }
                            }
                        }
                        Label {
                            objectName: "columnsPreviewStatus"
                            anchors.fill: parent
                            visible: filePreview.busy || columns.previewImageFailed || (
                                         filePreview.kind !== "image" && filePreview.kind
                                         !== "text")
                            text: filePreview.busy ? qsTr("Preparing preview…") :
                                                     columns.previewImageFailed ? qsTr(
                                                                                      "The image could not be decoded.") :
                                                                                  columns.previewErrorText(
                                                                                      filePreview.errorCode)
                            wrapMode: Text.Wrap
                            textFormat: Text.PlainText
                            font.family: Theme.fontFamily
                            color: Theme.mOnSurfaceVariant
                        }
                    }
                    Label {
                        Layout.fillWidth: true
                        visible: filePreview.kind === "text" && filePreview.truncated
                        text: qsTr("Only the first 64 KiB or 40 lines are shown.")
                        wrapMode: Text.Wrap
                        color: Theme.mOnSurfaceVariant
                    }
                    RowLayout {
                        Layout.fillWidth: true
                        ToolbarButton {
                            onClicked: columns.updatePreview(true)
                            objectName: "columnsPreviewRetry"
                            text: filePreview.errorCode === "cloud" ? qsTr("Load preview") : qsTr("Retry")
                            visible: !filePreview.busy && (filePreview.kind === "error"
                                                           || columns.previewImageFailed)
                        }
                        Item {
                            Layout.fillWidth: true
                        }
                        ToolbarButton {
                            onClicked: {
                                if (columns.activeDirectoryModel
                                        && columns.activeDirectoryModel.rowForSourceSnapshot(
                                            columns.renderedPreviewSnapshot)
                                        === columns.currentIndex)
                                    columns.activationRequested(columns.currentIndex);
                            }
                            objectName: "columnsPreviewOpen"
                            text: qsTr("Open", "verb")
                            enabled: columns.interactionEnabled && columns.previewSnapshot.length
                                     > 0
                        }
                    }
                }
            }
            delegate: Rectangle {
                id: card
                required property int index
                required property string uri
                required property FolderModel folderModel
                required property real widthPx
                required property string cursorIdentity
                required property string anchorIdentity
                required property real offset
                readonly property Item renameViewport: files
                property int refreshCursor: -1
                property string refreshIdentity: ""
                property bool inPool: false
                property FolderModel positionedModel: null
                property string positionedUri: ""
                property bool restoringPosition: false
                property bool restoreReady: false
                property real revealOffset: 0
                readonly property int cursorIndex: files.currentIndex
                readonly property bool active: index === columns.activeColumn
                function scheduleRestore() {
                    // Required roles can change before the child timer is constructed.
                    if (!restoreReady)
                        return;
                    positionRestore.stop();
                    if (!inPool)
                        positionRestore.start();
                }
                function ownsSlot() {
                    return !inPool && index >= 0 && index < chain.count && chain.get(index).uri
                            === uri && chain.get(index).folderModel === folderModel;
                }
                function savePosition(allowRefreshing) {
                    // A pooled/offscreen or newly rebound ListView can already have
                    // reset contentY while its model roles still name this slot. Its
                    // transient geometry must never replace the last admitted anchor.
                    if (!ownsSlot() || restoringPosition || positionedModel !== folderModel
                            || positionedUri !== uri || !columns.visibleColumn(index) ||
                            !folderModel || folderModel.busy || (!allowRefreshing
                                                                 && folderModel.refreshing)
                            || folderModel.count < 1)
                        return;
                    const first = files.indexAt(1, files.contentY + 1);
                    if (first < 0)
                        return;
                    const item = files.itemAtIndex(first);
                    if (!item)
                        return;
                    const cursor = folderModel.rowSourceSnapshot(files.currentIndex);
                    const anchor = folderModel.rowSourceSnapshot(first);
                    // A temporary refresh/sort cannot replace a valid saved anchor
                    // with an unavailable snapshot. Retry after the model settles.
                    if (!anchor.length)
                        return;
                    columns.copyState(index, cursor.length ? cursor : cursorIdentity, anchor,
                                      files.contentY - (item ? item.y : first * columns.rowHeight));
                }
                function restorePosition() {
                    if (!ownsSlot())
                        return;
                    if (!folderModel || folderModel.busy || folderModel.refreshing
                            || folderModel.count < 1) {
                        if (active)
                            columns.currentIndex = -1;
                        return;
                    }
                    files.forceLayout();
                    const cursor = cursorIdentity.length ? folderModel.rowForSourceSnapshot(
                                                               cursorIdentity) : -2;
                    const anchor = anchorIdentity.length ? folderModel.rowForSourceSnapshot(
                                                               anchorIdentity) : -2;
                    if (cursor === -1 || anchor === -1)
                        return;
                    restoringPosition = true;
                    let fallback = 0;
                    const lead = columns.initialCursorUri || folderModel.selectionLeadUri;
                    for (let row = 0; row < folderModel.count; ++row)
                        if (folderModel.rowUri(row) === lead) {
                            fallback = row;
                            break;
                        }
                    // REQ-A11Y-017 applies to removal during a live refresh.
                    // An evicted model has no focused neighbour to inherit.
                    const removed = cursor === -2 && cursorIdentity.length > 0;
                    const advance = removed && active && columns.activeFocus && positionedModel
                          === folderModel && positionedUri === uri && refreshCursor >= 0
                          && refreshIdentity === cursorIdentity;
                    files.currentIndex = advance ? Math.min(refreshCursor, folderModel.count - 1) :
                                                   removed ? -1 : cursor >= 0 ? cursor : fallback;
                    refreshCursor = -1;
                    refreshIdentity = "";
                    if (advance)
                        columns.rememberCursor(index, folderModel, files.currentIndex);
                    if (anchor >= 0) {
                        files.positionViewAtIndex(anchor, ListView.Beginning);
                        files.contentY = Math.max(files.originY, Math.min(files.originY + Math.max(0,
                                                                                                   files.contentHeight
                                                                                                   - files.height),
                                                                          files.contentY + offset));
                    }
                    if (active)
                        columns.currentIndex = files.currentIndex;
                    positionedUri = uri;
                    positionedModel = folderModel;
                    restoringPosition = false;
                }
                function setCursor(row) {
                    if (files.currentIndex === row)
                        return;
                    files.currentIndex = row;
                }
                function revealCursor() {
                    files.positionViewAtIndex(files.currentIndex, ListView.Contain);
                }
                function indexAt(x, y) {
                    const point = files.mapFromItem(card, x, y);
                    return files.indexAt(point.x + files.contentX, point.y + files.contentY);
                }
                function positionViewAtIndex(row, mode) {
                    files.positionViewAtIndex(row, mode);
                }
                function initializeColumn() {
                    if (!ownsSlot())
                        return;
                    restoreReady = true;
                    columns.ensureColumn(index);
                    scheduleRestore();
                }
                onFolderModelChanged: {
                    positionedModel = null;
                    refreshCursor = -1;
                    refreshIdentity = "";
                    scheduleRestore();
                }
                onUriChanged: {
                    positionedModel = null;
                    refreshCursor = -1;
                    refreshIdentity = "";
                    scheduleRestore();
                }
                ListView.onReused: {
                    card.inPool = false;
                    card.positionedModel = null;
                    card.opacity = 1;
                    card.revealOffset = 0;
                    positionRestore.stop();
                    card.initializeColumn();
                }
                // Position is committed on user movement/deactivation. By pooled(),
                // Qt may have reset the nested view already; do not sample it here.
                ListView.onPooled: {
                    positionRestore.stop();
                    card.inPool = true;
                    card.positionedModel = null;
                }
                Component.onDestruction: {
                    restoreReady = false;
                    positionRestore.stop();
                }
                transform: Translate {
                    x: card.revealOffset
                }
                width: widthPx
                height: viewport.height
                color: active ? Theme.surfaceContainerLow : Theme.surface
                border.width: active ? 2 : 1
                border.color: active ? Theme.primary : Theme.outline
                objectName: "columnsCard-" + index
                Timer {
                    id: positionRestore
                    onTriggered: {
                        if (card.restoreReady)
                            card.restorePosition();
                        else
                            card.initializeColumn();
                    }
                    interval: 0
                    // A scene-owned tick cannot outlive this delegate. Stop it
                    // on pooling and destruction, including before first paint.
                    running: true
                }
                Connections {
                    function onBusyChanged() {
                        if (card.folderModel && !card.folderModel.busy)
                            card.scheduleRestore();
                    }
                    function onCountChanged() {
                        if (card.folderModel && !card.folderModel.busy)
                            card.scheduleRestore();
                    }
                    function onRefreshingChanged() {
                        if (card.folderModel && !card.folderModel.refreshing)
                            card.scheduleRestore();
                    }
                    function onSortApplied() {
                        card.scheduleRestore();
                    }
                    function onRefreshAboutToApply() {
                        card.savePosition(true);
                        card.refreshCursor = card.active && columns.activeFocus
                                && card.positionedModel === card.folderModel ? files.currentIndex :
                                                                               -1;
                        card.refreshIdentity = card.refreshCursor >= 0
                                ? card.folderModel.rowSourceSnapshot(card.refreshCursor) : "";
                    }
                    function onRefreshApplied() {
                        card.scheduleRestore();
                    }
                    target: card.folderModel
                    enabled: !card.inPool
                }
                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: Theme.rowGap
                    spacing: 0
                    RowLayout {
                        id: columnHeader
                        Layout.fillWidth: true
                        Layout.preferredHeight: Math.max(Theme.touchTargetSize, Theme.scaled(36))
                        spacing: 0
                        Label {
                            Layout.fillWidth: true
                            leftPadding: Theme.spaceS
                            text: card.folderModel && card.folderModel.location.length
                                  ? card.folderModel.location : card.uri
                            textFormat: Text.PlainText
                            elide: Text.ElideMiddle
                            color: card.active ? Theme.primary : Theme.mOnSurfaceVariant
                            font.family: Theme.fontFamily
                            font.pixelSize: Theme.fontSmall
                            Accessible.name: text
                        }
                        ToolbarButton {
                            onClicked: columns.setColumnWidth(card.index, card.widthPx - 20)
                            objectName: "columnsNarrower-" + card.index
                            text: "−"
                            compact: true
                            enabled: card.widthPx > columns.minimumColumnWidth
                            Accessible.name: qsTr("Narrower column")
                        }
                        ToolbarButton {
                            onClicked: columns.setColumnWidth(card.index, card.widthPx + 20)
                            objectName: "columnsWider-" + card.index
                            text: "+"
                            compact: true
                            enabled: card.widthPx < columns.maximumColumnWidth
                            Accessible.name: qsTr("Wider column")
                        }
                    }
                    Item {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        ListView {
                            id: files
                            property real previousViewportHeight: 0
                            onHeightChanged: {
                                const previous = previousViewportHeight;
                                previousViewportHeight = height;
                                if (card.active)
                                    columns.viewportShrunk(files, previous);
                            }
                            onMovementEnded: card.savePosition()
                            objectName: "columnsList-" + card.index
                            anchors.fill: parent
                            anchors.margins: Theme.rowGap
                            clip: true
                            reuseItems: true
                            cacheBuffer: Math.max(0, height)
                            boundsBehavior: Flickable.StopAtBounds
                            keyNavigationEnabled: false
                            model: card.folderModel
                            currentIndex: -1
                            acceptedButtons: Qt.NoButton
                            ScrollBar.vertical: ScrollBar {
                                policy: ScrollBar.AsNeeded
                            }
                            delegate: Rectangle {
                                id: row
                                required property int index
                                required property string name
                                required property string entryUri
                                required property bool isDirectory
                                required property bool isSelected
                                required property string iconSymbol
                                readonly property alias renameAnchorUri: row.entryUri
                                readonly property Item renameNameSlot: columnName
                                readonly property bool cutPending: {
                                    const revision = cutLifecycle.revision;
                                    return cutLifecycle.isCut(entryUri);
                                }
                                objectName: "columnsRow-" + card.index + "-" + index
                                Accessible.role: Accessible.ListItem
                                Accessible.name: row.name
                                Accessible.selectable: true
                                Accessible.selected: row.isSelected
                                Accessible.focused: card.active && columns.activeFocus
                                                    && files.currentIndex === row.index
                                width: files.width
                                height: columns.rowHeight
                                radius: Theme.radiusSmall
                                color: isSelected ? Theme.primaryContainer : hover.hovered
                                                    ? Theme.surfaceContainer : "transparent"
                                border.width: card.active && columns.activeFocus
                                              && files.currentIndex === index
                                              ? Theme.focusStrokeWidth : 0
                                border.color: Theme.focusRingColor
                                SelectionMark {
                                    selected: row.isSelected
                                }
                                RowLayout {
                                    anchors.fill: parent
                                    anchors.leftMargin: Theme.spaceS
                                    anchors.rightMargin: Theme.spaceS
                                    spacing: Theme.spaceS
                                    LayoutMirroring.enabled: false
                                    LayoutMirroring.childrenInherit: false
                                    MaterialIcon {
                                        symbol: row.iconSymbol
                                        color: Theme.primary
                                        font.pixelSize: Theme.fontLarge
                                    }
                                    Label {
                                        id: columnName
                                        Layout.fillWidth: true
                                        objectName: "cutVisualName"
                                        text: Format.fileCaption(row.name, font, width, card.folderModel, row.index, card.folderModel.count, row.entryUri, false)
                                        opacity: columns.renameEditingUri === row.entryUri ? 0 :
                                                                                             row.cutPending
                                                                                             ? 0.55 : 1
                                        textFormat: Text.PlainText
                                        elide: Text.ElideMiddle
                                        color: row.isSelected ? Theme.mOnPrimaryContainer :
                                                                Theme.mOnSurface
                                        font.family: Theme.fontFamily
                                        font.pixelSize: Theme.fontNormal
                                    }
                                    Label {
                                        objectName: "cutVisualBadge"
                                        visible: row.cutPending
                                        text: qsTr("Cut", "state")
                                        textFormat: Text.PlainText
                                        color: Theme.mOnSurfaceVariant
                                        font.pixelSize: Theme.fontSmall
                                    }
                                    MaterialIcon {
                                        visible: row.isDirectory
                                        symbol: "chevron_right"
                                        color: Theme.mOnSurfaceVariant
                                        font.pixelSize: Theme.fontLarge
                                    }
                                }
                                HoverHandler {
                                    id: hover
                                }
                                TapHandler {
                                    onTapped: {
                                        if (!(point.modifiers & (Qt.AltModifier | Qt.MetaModifier)))
                                            columns.choose(card.index, row.index, point.modifiers,
                                                           !point.modifiers);
                                    }
                                    onDoubleTapped: {
                                        if (point.modifiers)
                                            return;
                                        columns.choose(card.index, row.index, 0, false);
                                        columns.openCurrent(false);
                                    }
                                    acceptedButtons: Qt.LeftButton
                                    enabled: columns.interactionEnabled
                                }
                                TapHandler {
                                    onTapped: {
                                        if (point.modifiers & (Qt.AltModifier | Qt.MetaModifier))
                                            return;
                                        columns.interacted();
                                        columns.activateColumn(card.index, false);
                                        if (!row.isSelected)
                                            columns.choose(card.index, row.index, 0, false);
                                        else {
                                            card.setCursor(row.index);
                                            columns.currentIndex = row.index;
                                            card.folderModel.moveSelectionCursor(row.index);
                                        }
                                        const position = row.mapToItem(null, row.width / 2,
                                                                       row.height / 2);
                                        columns.contextMenuRequested(row.index, position.x,
                                                                     position.y);
                                    }
                                    acceptedButtons: Qt.RightButton
                                    enabled: columns.interactionEnabled
                                }
                                TapHandler {
                                    onTapped: {
                                        if (point.modifiers & (Qt.AltModifier | Qt.MetaModifier))
                                            return;
                                        columns.newTabUriRequested(row.entryUri, row.isDirectory);
                                    }
                                    acceptedButtons: Qt.MiddleButton
                                    enabled: columns.interactionEnabled
                                }
                            }
                            DragHandler {
                                id: columnBand
                                property point start
                                property point end
                                property int anchorRow: -1
                                property string anchorUri
                                property int lastHit: -1
                                function updateRange() {
                                    if (!active || anchorRow < 0)
                                        return;
                                    if (!card.active || !card.folderModel || card.folderModel.rowUri(
                                                anchorRow) !== anchorUri) {
                                        anchorRow = -1;
                                        return;
                                    }
                                    const pos = files.mapFromItem(null, centroid.scenePosition.x,
                                                                  centroid.scenePosition.y);
                                    end = Qt.point(Math.max(0, Math.min(files.width, pos.x)),
                                                   Math.max(0, Math.min(files.height, pos.y)));
                                    const y = Math.min(files.originY + files.contentHeight - 1,
                                                       files.contentY + end.y);
                                    const hit = files.indexAt(files.width / 2, y);
                                    if (hit < 0 || hit === lastHit)
                                        return;
                                    lastHit = hit;
                                    columns.choose(card.index, hit, Qt.ShiftModifier, false);
                                }
                                onActiveChanged: {
                                    anchorRow = -1;
                                    if (!active)
                                        return;
                                    start = files.mapFromItem(null, centroid.scenePressPosition.x,
                                                              centroid.scenePressPosition.y);
                                    const hit = files.indexAt(start.x + files.contentX, start.y
                                                              + files.contentY);
                                    if (hit < 0)
                                        return;
                                    anchorUri = card.folderModel.rowUri(hit);
                                    anchorRow = hit;
                                    lastHit = hit;
                                    end = start;
                                    columns.choose(card.index, hit, 0, false);
                                    updateRange();
                                }
                                onCentroidChanged: if (centroid.pressedButtons & Qt.LeftButton)
                                                       updateRange()
                                target: null
                                enabled: columns.interactionEnabled && !card.inPool && !
                                         !card.folderModel && !card.folderModel.busy
                                acceptedDevices: PointerDevice.Mouse
                                acceptedButtons: Qt.LeftButton
                                acceptedModifiers: Qt.NoModifier
                            }
                            Rectangle {
                                parent: files
                                objectName: "columnSelectionBand"
                                visible: columnBand.active && columnBand.anchorRow >= 0
                                x: Math.min(columnBand.start.x, columnBand.end.x)
                                y: Math.min(columnBand.start.y, columnBand.end.y)
                                width: Math.abs(columnBand.start.x - columnBand.end.x)
                                height: Math.abs(columnBand.start.y - columnBand.end.y)
                                color: Theme.primaryContainer
                                opacity: 0.35
                                radius: Theme.radiusSmall
                                z: 5
                            }
                        }
                        FolderPlaceholder {
                            onRequested: action => {
                                const source = owner;
                                columns.activateColumn(card.index, true);
                                if (source && source === columns.activeDirectoryModel)
                                    columns.emptyAction(source, action);
                            }
                            anchors.fill: parent
                            owner: card.folderModel
                            allowPaste: columns.allowPaste
                            visible: !!owner && !owner.busy && owner.count === 0
                            enabled: columns.interactionEnabled && !!owner &&
                                     !owner.creatingDirectory && !owner.refreshing
                        }
                        LoadingSkeleton {
                            anchors.fill: parent
                            loading: !!card.folderModel && card.folderModel.busy &&
                                     !card.folderModel.count
                            label: qsTr("Loading…")
                        }
                        EmptyState {
                            onPrimaryRequested: columns.activateColumn(card.index, true)
                            anchors.fill: parent
                            visible: !card.folderModel
                            enabled: columns.interactionEnabled
                            reason: qsTr("This column was released from the cache.")
                            primaryText: qsTr("Retry")
                            primarySymbol: "refresh"
                        }
                    }
                }
                Rectangle {
                    // REQ-A11Y-035: 44 px touch hit area beside the rows; the visible divider
                    // stays narrow and the header buttons above remain clickable.
                    width: Math.max(Theme.touchTargetSize, Theme.scaled(5))
                    anchors.top: parent.top
                    anchors.topMargin: columnHeader.y + columnHeader.height + Theme.rowGap
                    anchors.bottom: parent.bottom
                    anchors.right: parent.right
                    color: "transparent"
                    border.width: resize.activeFocus ? Theme.focusStrokeWidth : 0
                    border.color: Theme.focusRingColor
                    Rectangle {
                        anchors.right: parent.right
                        anchors.top: parent.top
                        anchors.bottom: parent.bottom
                        width: Theme.scaled(5)
                        color: resize.containsMouse ? Theme.primary : "transparent"
                    }
                    MouseArea {
                        id: resize
                        property real startX: 0
                        property real startWidth: 0
                        Keys.onLeftPressed: event => {
                            event.accepted = true;
                            columns.setColumnWidth(card.index, card.widthPx - 8);
                        }
                        Keys.onRightPressed: event => {
                            event.accepted = true;
                            columns.setColumnWidth(card.index, card.widthPx + 8);
                        }
                        Keys.onReturnPressed: columns.setColumnWidth(card.index, Math.max(
                                                                         Theme.scaled(48),
                                                                         card.widthPx))
                        Keys.onEnterPressed: columns.setColumnWidth(card.index, Math.max(
                                                                        Theme.scaled(48),
                                                                        card.widthPx))
                        onPressed: mouse => {
                            startX = resize.mapToItem(columns, mouse.x, mouse.y).x;
                            startWidth = card.widthPx;
                        }
                        onPositionChanged: mouse => {
                            if (pressed)
                                columns.setColumnWidth(card.index, startWidth + resize.mapToItem(
                                                           columns, mouse.x, mouse.y).x - startX);
                        }
                        anchors.fill: parent
                        hoverEnabled: true
                        activeFocusOnTab: true
                        Accessible.role: Accessible.Button
                        Accessible.name: qsTranslate("ListHeader", "Size")
                        cursorShape: Qt.SplitHCursor
                    }
                }
            }
            Label {
                objectName: "columnsNextStep"
                parent: viewport
                visible: width >= Theme.scaled(200) && !columns.renderedPreviewSnapshot.length
                width: Math.max(0, viewport.width - viewport.contentWidth)
                x: viewport.reverseFlow ? 0 : viewport.contentWidth
                anchors.verticalCenter: parent.verticalCenter
                padding: Theme.spaceL
                wrapMode: Text.Wrap
                horizontalAlignment: Text.AlignHCenter
                color: Theme.mOnSurfaceVariant
                text: columns.previewEnabled ? qsTr("Select a folder to see the next column or a file to preview it.")
                                             : qsTr("Select a folder to see the next column.")
            }
        }
    }
}
