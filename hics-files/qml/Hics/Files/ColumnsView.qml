pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

// Miller columns. Directory data, identities, selection and mutations belong to the
// existing FolderModel. This component owns only the bounded chain and its viewport.
FocusScope {
    id: columns
    objectName: "columnsView"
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
    readonly property int minimumColumnWidth: 140
    readonly property int maximumColumnWidth: 480
    readonly property int rowHeight: Theme.rowHeights[Theme.defaultZoom]
    property int activeColumn: 0
    property int currentIndex: -1
    property string error: ""
    property bool diagnosticBranchChanges: false
    property int diagnosticWrites: 0
    function traceColumnWrite(label, index, details) {
        if (!diagnosticBranchChanges || index !== 3 || diagnosticWrites >= 48) return
        ++diagnosticWrites
        console.info("columns writer", label, "index", index, JSON.stringify(details).slice(0, 1800))
    }
    property var cache: []
    property int cacheRevision: 0
    property int useCounter: 0
    readonly property int columnCount: chain.count
    readonly property int cachedModelCount: cache.length
    readonly property var activeDirectoryModel: {
        cacheRevision
        return activeColumn >= 0 && activeColumn < chain.count ? chain.get(activeColumn).folderModel : null
    }
    readonly property string activeLocation: activeColumn >= 0 && activeColumn < chain.count ? chain.get(activeColumn).uri : ""
    /// Starting point of the cached chain. A representation change uses activeLocation
    /// instead, so the active directory and its selected entries remain representable.
    readonly property string rootLocation: chain.count > 0 ? chain.get(0).uri : ""
    readonly property string currentUri: {
        previewRevision
        cacheRevision
        return activeDirectoryModel && currentIndex >= 0 ? activeDirectoryModel.rowUri(currentIndex) : ""
    }
    property bool previewEnabled: true
    property int previewRevision: 0
    property bool previewImageFailed: false
    property string previewImageSource: ""
    property string renderedPreviewSnapshot: ""
    readonly property string previewSnapshot: {
        previewRevision
        const model = activeDirectoryModel
        if (!previewEnabled || !visible || !model || model.busy || model.refreshing
                || currentIndex < 0 || model.selectedCount !== 1 || model.isDirectoryRow(currentIndex)
                || !selectedOnly(model, currentIndex)) return ""
        return model.rowSourceSnapshot(currentIndex)
    }
    readonly property string previewUri: previewSnapshot.length ? currentUri : ""
    property string previewName: ""
    readonly property real contentX: 0
    readonly property real contentY: 0
    signal interacted()
    signal activeDirectoryChanged(var directoryModel)
    signal activationRequested(int row)
    signal contextOpenRequested(int row, bool ask)
    signal quickViewRequested(int row)
    signal propertiesRequested(int row)
    signal contextMenuRequested(int row, real sceneX, real sceneY)
    signal copyToRequested()
    signal moveToRequested()

    ListModel { id: chain; dynamicRoles: true }
    Component { id: directoryFactory; FolderModel {} }
    PreviewModel { id: filePreview; objectName: "columnsPreviewModel" }
    Connections {
        target: filePreview
        function onImageSourceChanged() {
            columns.previewImageFailed = false
            columns.previewImageSource = filePreview.imageSource
        }
    }

    function invalidatePreview() { ++previewRevision }
    function updatePreview(retry) {
        const snapshot = previewSnapshot
        if (!retry && snapshot === renderedPreviewSnapshot) return
        // Clear the old payload before publishing the next identifying fields.
        filePreview.cancel()
        previewImageSource = ""
        previewImageFailed = false
        renderedPreviewSnapshot = ""
        previewName = ""
        if (!snapshot.length || !activeDirectoryModel
                || activeDirectoryModel.rowForSourceSnapshot(snapshot) !== currentIndex) return
        renderedPreviewSnapshot = snapshot
        previewName = activeDirectoryModel.rowName(currentIndex)
        filePreview.inspect(activeDirectoryModel.rowUri(currentIndex))
        Qt.callLater(() => {
            if (!renderedPreviewSnapshot.length) return
            viewport.forceLayout()
            let right = viewport.footerItem ? viewport.footerItem.width : 0
            for (let i = 0; i < chain.count; ++i) right += chain.get(i).widthPx
            // Reveal the optional final column without moving the active directory.
            if (right > viewport.contentX + viewport.width)
                viewport.contentX = Math.min(Math.max(0, viewport.contentWidth - viewport.width),
                    Math.max(0, right - viewport.width))
            syncActivity()
        })
    }
    function previewErrorText(code) {
        switch (code) {
        case "unsupported": return qsTr("No preview is available for this type. Open the file to view it.")
        case "encoding_unsupported": return qsTr("This text encoding is not supported by quick preview.")
        case "image_too_large": return qsTr("The image is too large for quick preview.")
        case "source_changed": return qsTr("The file changed while the preview was being prepared. Try again.")
        case "not_regular": return qsTr("Quick preview supports regular files. Symbolic links and special files are not followed.")
        case "timeout": return qsTr("Preparing the preview took too long. Try again.")
        case "helper_unavailable": return qsTr("The preview helper is not installed or could not be started.")
        case "read_failed": return qsTr("The file could not be read for preview.")
        case "decode_failed": return qsTr("The image could not be decoded.")
        default: return qsTr("The preview could not be prepared.")
        }
    }

    // Raw names never pass through decodeURIComponent: a Linux name need not be UTF-8.
    // FolderModel accepts exact file URIs, or an absolute Unicode path from the address bar.
    function locationKey(value) {
        if (typeof value !== "string" || value.length === 0 || !pathResolver) return ""
        return pathResolver.canonicalLocation(value)
    }

    function cached(uri) {
        return cache.find(entry => entry.uri === uri) || null
    }
    function chainIndex(uri) {
        for (let index = 0; index < chain.count; ++index) if (chain.get(index).uri === uri) return index
        return -1
    }
    function stateFor(uri) {
        const index = chainIndex(uri)
        if (index >= 0) return chain.get(index)
        const entry = cached(uri)
        return entry || ({cursorIdentity: "", anchorIdentity: "", offset: 0, widthPx: defaultColumnWidth, selectionSources: "[]"})
    }
    function visibleColumn(index) {
        let left = 0
        for (let i = 0; i < index; ++i) left += chain.get(i).widthPx
        return index >= 0 && index < chain.count && left < viewport.contentX + viewport.width
            && left + chain.get(index).widthPx > viewport.contentX
    }
    function syncActivity() {
        for (const entry of cache) {
            const index = chainIndex(entry.uri)
            entry.folderModel.setWatchActivity(index === activeColumn ? watchActivity
                : index >= 0 && visibleColumn(index) ? Math.max(1, watchActivity) : 3)
        }
    }
    function savePosition(index) {
        if (index < 0 || index >= chain.count) return
        const card = viewport.itemAtIndex(index)
        if (card) card.savePosition()
    }
    function copyState(index, cursor, anchor, offset) {
        if (index < 0 || index >= chain.count) return
        const item = chain.get(index)
        chain.setProperty(index, "cursorIdentity", cursor)
        chain.setProperty(index, "anchorIdentity", anchor)
        chain.setProperty(index, "offset", offset)
        const entry = cached(item.uri)
        if (entry) {
            entry.cursorIdentity = cursor
            entry.anchorIdentity = anchor
            entry.offset = offset
        }
    }
    function captureSelection(index, reason) {
        if (index < 0 || index >= chain.count) return true
        const slot = chain.get(index)
        const model = slot.folderModel
        const entry = cached(slot.uri)
        if (!model || model.busy || model.refreshing || model.sorting || !entry || entry.folderModel !== model
                || entry.selectionRestorePending || entry.restoringSelection) return true
        const snapshot = model.selectedSourcesJson()
        if (snapshot.length === 0 && model.selectedCount > 0) {
            error = qsTr("The folder's selection cannot be cached. Clear or reduce it before opening another folder.")
            return false
        }
        const sources = snapshot.length ? snapshot : "[]"
        traceColumnWrite("capture", index, {reason: reason, sources: sources, count: model.selectedCount,
            chainBefore: slot.selectionSources, cacheBefore: entry.selectionSources})
        if (diagnosticBranchChanges && sources === "[]" && entry.selectionSources !== "[]")
            console.info("columns selection clear capture", index, "reason", reason || "unspecified",
                "selectedCount", model.selectedCount, "previous", entry.selectionSources.slice(0, 700))
        chain.setProperty(index, "selectionSources", sources)
        if (entry) entry.selectionSources = sources
        return true
    }
    function restorePendingSelection(index) {
        if (index < 0 || index >= chain.count) return false
        const slot = chain.get(index)
        const entry = cached(slot.uri)
        if (!entry || !slot.folderModel) return false
        if (!entry.selectionRestorePending) return true
        if (entry.restoringSelection) return false
        traceColumnWrite("restore-before", index, {requested: entry.selectionSources,
            chainSaved: slot.selectionSources, selectedCount: slot.folderModel.selectedCount,
            modelCount: slot.folderModel.count, busy: slot.folderModel.busy,
            refreshing: slot.folderModel.refreshing, sorting: slot.folderModel.sorting,
            location: slot.folderModel.location, canonicalLocation: locationKey(slot.folderModel.location),
            error: slot.folderModel.error, cacheModelMatches: entry.folderModel === slot.folderModel,
            row0Uri: slot.folderModel.rowUri(0), row0Source: slot.folderModel.rowSourceSnapshot(0),
            lookup: slot.folderModel.rowForSourceSnapshot(entry.selectionSources)})
        entry.restoringSelection = true
        const restored = slot.folderModel.restoreSelectionSources(entry.selectionSources)
        entry.restoringSelection = false
        // -1 means the model is not settled; keep the snapshot until a completion signal.
        if (restored < 0) return false
        entry.selectionRestorePending = false
        const actual = slot.folderModel.selectedSourcesJson()
        traceColumnWrite("restore-after", index, {restored: restored, actual: actual,
            requested: entry.selectionSources, count: slot.folderModel.selectedCount})
        entry.selectionSources = actual.length ? actual : "[]"
        chain.setProperty(index, "selectionSources", entry.selectionSources)
        return true
    }
    // Projection handoff targets the actual active listing, never the base model.
    // Keep the cursor in the same cached identity state used by pooled cards.
    function importSelectionSources(location, snapshot) {
        const model = activeDirectoryModel
        if (!model || locationKey(activeLocation) !== location || locationKey(model.location) !== location)
            return -1
        const entry = cached(activeLocation)
        if (!entry || entry.folderModel !== model) return -1
        entry.restoringSelection = true
        let restored
        try { restored = model.restoreSelectionSources(snapshot) }
        finally { entry.restoringSelection = false }
        if (restored < 0) return restored
        entry.selectionRestorePending = false
        captureSelection(activeColumn, "projectionHandoff")
        const sources = JSON.parse(model.selectedSourcesJson() || "[]")
        let row = -1
        if (sources.length)
            for (let i = 0; i < model.count; ++i)
                if (model.rowUri(i) === sources[0].uri) { row = i; break }
        copyState(activeColumn, row >= 0 ? model.rowSourceSnapshot(row) : "", "", 0)
        const card = viewport.itemAtIndex(activeColumn)
        if (card) card.setCursor(row)
        currentIndex = row
        return restored
    }
    function makeRoom() {
        if (cache.length < cacheLimit) return true
        let victim = null
        for (const entry of cache) {
            const index = chainIndex(entry.uri)
            if (index === activeColumn || (index >= 0 && visibleColumn(index))) continue
            // Never cancel a user's admitted mutation merely to make a column cache slot.
            if (entry.folderModel.trashing || entry.folderModel.creatingDirectory) continue
            if (!victim || entry.used < victim.used) victim = entry
        }
        if (!victim) {
            error = qsTr("All cached folders are in use. Finish an operation or narrow the window before opening another folder.")
            return false
        }
        const index = chainIndex(victim.uri)
        if (index >= 0) {
            savePosition(index)
            traceColumnWrite("evict-before", index, {chainSaved: chain.get(index).selectionSources,
                cacheSaved: victim.selectionSources, count: victim.folderModel.selectedCount})
            if (!captureSelection(index, "eviction")) return false
            traceColumnWrite("evict-after", index, {chainSaved: chain.get(index).selectionSources,
                cacheSaved: victim.selectionSources, count: victim.folderModel.selectedCount})
            // Cursor and scroll anchors are exact URI + local identity snapshots;
            // unlike listing-local EntryIds they remain safe across model eviction.
            chain.setProperty(index, "folderModel", null)
        }
        cache = cache.filter(entry => entry !== victim)
        victim.folderModel.stopWatching()
        victim.folderModel.destroy()
        ++cacheRevision
        return true
    }
    function acquire(uri) {
        let entry = cached(uri)
        if (entry) {
            entry.used = ++useCounter
            return entry.folderModel
        }
        if (!makeRoom()) return null
        const directory = directoryFactory.createObject(columns)
        if (!directory) {
            error = qsTr("Could not create a directory column.")
            return null
        }
        directory.setWatchActivity(watchActivity)
        if (!directory.openDirectory(uri)) {
            error = directory.error || qsTr("Choose an absolute local folder.")
            directory.destroy()
            return null
        }
        const previous = stateFor(uri)
        traceColumnWrite("acquire-previous", chainIndex(uri), {uri: uri, sources: previous.selectionSources,
            cursor: previous.cursorIdentity})
        entry = {uri: uri, folderModel: directory, used: ++useCounter,
            cursorIdentity: previous.cursorIdentity, anchorIdentity: previous.anchorIdentity,
            offset: previous.offset, widthPx: previous.widthPx,
            selectionSources: previous.selectionSources || "[]",
            selectionRestorePending: !!previous.selectionSources && previous.selectionSources !== "[]", restoringSelection: false}
        cache = cache.concat([entry])
        traceColumnWrite("acquire-created", chainIndex(uri), {sources: entry.selectionSources,
            pending: entry.selectionRestorePending, chainSaved: stateFor(uri).selectionSources})
        ++cacheRevision
        return directory
    }
    function ensureColumn(index) {
        if (index < 0 || index >= chain.count) return null
        const item = chain.get(index)
        if (item.folderModel) return item.folderModel
        const model = acquire(item.uri)
        if (model) chain.setProperty(index, "folderModel", model)
        return model
    }
    function navigate(location) {
        if (chain.count > 0) interacted()
        const uri = locationKey(location)
        if (!uri) { error = qsTr("Choose an absolute local folder."); return false }
        error = ""
        for (let i = 0; i < chain.count; ++i) savePosition(i)
        const model = acquire(uri)
        if (!model) return false
        const previous = stateFor(uri)
        chain.clear()
        chain.append({uri: uri, folderModel: model, widthPx: previous.widthPx,
            cursorIdentity: previous.cursorIdentity, anchorIdentity: previous.anchorIdentity, offset: previous.offset,
            selectionSources: previous.selectionSources || "[]"})
        activeColumn = 0
        currentIndex = -1
        viewport.contentX = 0
        ++cacheRevision
        syncActivity()
        Qt.callLater(() => activateColumn(0, false))
        return true
    }
    function truncateAfter(index) {
        if (index + 1 >= chain.count) return
        for (let i = index + 1; i < chain.count; ++i) savePosition(i)
        chain.remove(index + 1, chain.count - index - 1)
        if (activeColumn > index) activeColumn = index
        ++cacheRevision
        syncActivity()
    }
    function activateColumn(index, takeFocus) {
        if (takeFocus) interacted()
        if (index < 0 || index >= chain.count) return
        const changing = index !== activeColumn
        const previouslyLoaded = chain.get(index).folderModel !== null
        if (changing) savePosition(activeColumn)
        if (!ensureColumn(index)) return
        activeColumn = index
        const entry = cached(chain.get(index).uri)
        if (entry) entry.used = ++useCounter
        const card = viewport.itemAtIndex(index)
        if (card && (changing || !previouslyLoaded)) card.restorePosition()
        else if (card) currentIndex = card.cursorIndex
        else currentIndex = -1
        ensureVisible(index)
        syncActivity()
        if (takeFocus) forceActiveFocus(Qt.OtherFocusReason)
    }
    function ensureVisible(index) {
        if (index < 0 || index >= chain.count) return
        // Appending a column queues ListView layout. Flush it before clamping
        // against contentWidth, otherwise the new child can remain clipped.
        viewport.forceLayout()
        let left = 0
        for (let i = 0; i < index; ++i) left += chain.get(i).widthPx
        const right = left + chain.get(index).widthPx
        const maximum = Math.max(0, viewport.contentWidth - viewport.width)
        if (left < viewport.contentX) viewport.contentX = Math.max(0, left)
        else if (right > viewport.contentX + viewport.width)
            viewport.contentX = Math.min(maximum, Math.max(0, right - viewport.width))
        syncActivity()
    }
    function selectedOnly(model, row) {
        if (!model || row < 0 || model.selectedCount !== 1) return false
        try {
            const selected = JSON.parse(model.selectedSourcesJson())
            return selected.length === 1 && selected[0].uri === model.rowUri(row)
        } catch (failure) { return false }
    }
    function followSelection(index, row, takeFocus) {
        if (index < 0 || index >= chain.count) return false
        const model = chain.get(index).folderModel
        if (!selectedOnly(model, row) || !model.isDirectoryRow(row)) {
            truncateAfter(index)
            return false
        }
        const uri = model.rowUri(row)
        if (index + 1 < chain.count && chain.get(index + 1).uri === uri) {
            if (takeFocus) activateColumn(index + 1, true)
            return true
        }
        if (index + 1 >= depthLimit) {
            error = qsTr("The maximum depth is 64 columns. Open this folder as a new starting point to continue.")
            return false
        }
        const next = acquire(uri)
        if (!next) return false
        truncateAfter(index)
        const previous = stateFor(uri)
        chain.append({uri: uri, folderModel: next, widthPx: previous.widthPx,
            cursorIdentity: previous.cursorIdentity, anchorIdentity: previous.anchorIdentity, offset: previous.offset,
            selectionSources: previous.selectionSources || "[]"})
        syncActivity()
        Qt.callLater(() => {
            ensureVisible(index + 1)
            if (takeFocus) activateColumn(index + 1, true)
        })
        return true
    }
    function choose(index, row, modifiers, follow) {
        interacted()
        if (!interactionEnabled || index < 0 || index >= chain.count) return
        const model = ensureColumn(index)
        if (!model || model.busy || row < 0 || row >= model.count || !restorePendingSelection(index)) return
        activateColumn(index, false)
        const card = viewport.itemAtIndex(index)
        if (card) card.setCursor(row)
        currentIndex = row
        model.selectRow(row, ((modifiers & Qt.ControlModifier) ? 1 : 0) | ((modifiers & Qt.ShiftModifier) ? 2 : 0))
        if (card) card.savePosition()
        captureSelection(index, "choose")
        if (follow) followSelection(index, row, false)
        forceActiveFocus(Qt.MouseFocusReason)
    }
    function moveCursor(delta, edge, modifiers) {
        interacted()
        const model = activeDirectoryModel
        if (!model || model.busy || model.count === 0) return
        const row = edge < 0 ? 0 : edge > 0 ? model.count - 1
            : Math.max(0, Math.min(model.count - 1, (currentIndex < 0 ? 0 : currentIndex) + delta))
        if (!restorePendingSelection(activeColumn)) return
        const card = viewport.itemAtIndex(activeColumn)
        if ((modifiers & Qt.ControlModifier) && !(modifiers & Qt.ShiftModifier)) {
            // Ctrl+navigation moves only the cursor, never toggles the visited row.
            if (card) card.setCursor(row)
            currentIndex = row
            if (card) card.savePosition()
        } else {
            // Keyboard range extension starts at the pre-move cursor. Mouse Shift-click
            // deliberately does not invent an anchor when the selection has none.
            if (modifiers & Qt.ShiftModifier) model.anchorRange(currentIndex >= 0 ? currentIndex : 0)
            choose(activeColumn, row, modifiers, true)
        }
        if (card) card.revealCursor()
    }
    function openCurrent(ask) {
        interacted()
        const model = activeDirectoryModel
        if (!model || model.busy || currentIndex < 0) return
        if (model.isDirectoryRow(currentIndex)) {
            if (!selectedOnly(model, currentIndex)) model.selectRow(currentIndex, 0)
            // Keyboard Right admits the child independently of whether a card is
            // visible/positioned. Persist that explicit selection before leaving.
            captureSelection(activeColumn, "openCurrent")
            followSelection(activeColumn, currentIndex, true)
        } else {
            if (ask) contextOpenRequested(currentIndex, true)
            else activationRequested(currentIndex)
        }
    }
    function goUp() {
        interacted()
        if (activeColumn > 0) { activateColumn(activeColumn - 1, true); return true }
        if (!activeLocation || activeLocation === "file:///") return false
        const split = activeLocation.lastIndexOf("/")
        if (split < "file://".length) return false
        return navigate(split === "file://".length ? "file:///" : activeLocation.substring(0, split))
    }
    function setColumnWidth(index, width) {
        if (index < 0 || index >= chain.count || !Number.isFinite(width)) return
        const bounded = Math.max(minimumColumnWidth, Math.min(maximumColumnWidth, Math.round(width)))
        chain.setProperty(index, "widthPx", bounded)
        const entry = cached(chain.get(index).uri)
        if (entry) entry.widthPx = bounded
        Qt.callLater(() => ensureVisible(activeColumn))
    }
    function indexAt(x, y) {
        const card = viewport.itemAtIndex(activeColumn)
        if (!card) return -1
        const point = card.mapFromItem(columns, x, y)
        return card.indexAt(point.x, point.y)
    }
    function positionViewAtIndex(index, mode) {
        const card = viewport.itemAtIndex(activeColumn)
        if (card) card.positionViewAtIndex(index, mode)
    }
    function forceLayout() { viewport.forceLayout() }
    function refresh() { if (activeDirectoryModel) activeDirectoryModel.refresh() }
    function setWatchActivity(state) { watchActivity = state; syncActivity() }

    onPreviewSnapshotChanged: updatePreview(false)
    Connections {
        target: columns.activeDirectoryModel
        // A single-selection change need not change selectedCount. Re-evaluate
        // after the whole model publication, including identity/projection updates.
        function onDataChanged() { Qt.callLater(columns.invalidatePreview) }
        function onRefreshApplied() { Qt.callLater(columns.invalidatePreview) }
        function onSortApplied() { Qt.callLater(columns.invalidatePreview) }
    }
    onCurrentIndexChanged: {
        const card = viewport.itemAtIndex(activeColumn)
        if (card && activeDirectoryModel && currentIndex >= -1 && currentIndex < activeDirectoryModel.count)
            card.setCursor(currentIndex)
    }
    onActiveDirectoryModelChanged: activeDirectoryChanged(activeDirectoryModel)
    onWatchActivityChanged: syncActivity()
    onVisibleChanged: {
        if (!visible) for (const entry of cache) entry.folderModel.setWatchActivity(3)
        else syncActivity()
    }
    Component.onCompleted: if (initialLocation.length) navigate(initialLocation)
    Component.onDestruction: {
        filePreview.cancel()
        for (const entry of cache) entry.folderModel.stopWatching()
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0
        RowLayout {
            Layout.fillWidth: true
            Item { Layout.fillWidth: true }
            ToolbarButton {
                objectName: "columnsPreviewToggle"
                text: columns.previewEnabled ? qsTr("Hide preview") : qsTr("Show preview")
                Accessible.name: text
                onClicked: columns.previewEnabled = !columns.previewEnabled
            }
        }
        Label {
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
            ScrollBar.horizontal: ScrollBar { policy: ScrollBar.AsNeeded }
            add: Transition {
                ParallelAnimation {
                    NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Motion.viewDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.viewCurve }
                    NumberAnimation { property: "revealOffset"; from: Theme.spaceS; to: 0; duration: Motion.viewDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.viewCurve }
                }
            }
            onMovementEnded: columns.syncActivity()
            onWidthChanged: { columns.ensureVisible(columns.activeColumn); columns.syncActivity() }
            footer: Rectangle {
                id: previewPanel
                objectName: "columnsPreviewPanel"
                width: columns.renderedPreviewSnapshot.length ? 320 : 0
                height: viewport.height
                visible: width > 0
                opacity: columns.renderedPreviewSnapshot.length ? 1 : 0
                Behavior on opacity {
                    NumberAnimation { duration: Motion.viewDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.viewCurve }
                }
                clip: true
                color: Theme.surfaceContainerLow
                border.width: 1
                border.color: Theme.outlineVariant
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
                            objectName: "columnsPreviewImage"
                            anchors.fill: parent
                            visible: !filePreview.busy && filePreview.kind === "image" && !columns.previewImageFailed
                            asynchronous: true
                            cache: false
                            source: columns.previewImageSource
                            fillMode: Image.PreserveAspectFit
                            sourceSize.width: 1600
                            sourceSize.height: 1200
                            Accessible.role: Accessible.Graphic
                            Accessible.name: columns.previewName
                            onStatusChanged: if (status === Image.Error) {
                                columns.previewImageFailed = true
                                columns.previewImageSource = ""
                            }
                        }
                        ScrollView {
                            anchors.fill: parent
                            visible: !filePreview.busy && filePreview.kind === "text"
                            clip: true
                            TextArea {
                                objectName: "columnsPreviewText"
                                text: filePreview.text
                                readOnly: true
                                selectByMouse: true
                                persistentSelection: true
                                wrapMode: TextEdit.Wrap
                                textFormat: TextEdit.PlainText
                                font.family: Theme.fontFamily
                                color: Theme.mOnSurface
                                selectionColor: Theme.primaryContainer
                                selectedTextColor: Theme.mOnPrimaryContainer
                                Accessible.name: qsTr("File text preview")
                                background: Rectangle { color: Theme.surfaceContainer; radius: Theme.radiusSmall }
                            }
                        }
                        Label {
                            objectName: "columnsPreviewStatus"
                            anchors.fill: parent
                            visible: filePreview.busy || columns.previewImageFailed
                                || (filePreview.kind !== "image" && filePreview.kind !== "text")
                            text: filePreview.busy ? qsTr("Preparing preview…")
                                : columns.previewImageFailed ? qsTr("The image could not be decoded.")
                                : columns.previewErrorText(filePreview.errorCode)
                            wrapMode: Text.Wrap
                            textFormat: Text.PlainText
                            font.family: Theme.fontFamily
                            color: Theme.mOnSurfaceVariant
                        }
                    }
                    Label {
                        Layout.fillWidth: true
                        visible: filePreview.kind === "text" && filePreview.truncated
                        text: qsTr("Only the first 256 KiB or 5,000 lines are shown.")
                        wrapMode: Text.Wrap
                        color: Theme.mOnSurfaceVariant
                    }
                    RowLayout {
                        Layout.fillWidth: true
                        ToolbarButton {
                            objectName: "columnsPreviewRetry"
                            text: qsTr("Retry")
                            visible: !filePreview.busy && (filePreview.kind === "error" || columns.previewImageFailed)
                            onClicked: columns.updatePreview(true)
                        }
                        Item { Layout.fillWidth: true }
                        ToolbarButton {
                            objectName: "columnsPreviewOpen"
                            text: qsTr("Open")
                            enabled: columns.interactionEnabled && columns.previewSnapshot.length > 0
                            onClicked: {
                                if (columns.activeDirectoryModel
                                        && columns.activeDirectoryModel.rowForSourceSnapshot(columns.renderedPreviewSnapshot) === columns.currentIndex)
                                    columns.activationRequested(columns.currentIndex)
                            }
                        }
                    }
                }
            }
            delegate: Rectangle {
                id: card
                required property int index
                required property string uri
                required property var folderModel
                required property real widthPx
                required property string cursorIdentity
                required property string anchorIdentity
                required property real offset
                property int previousCursor: -1
                property bool inPool: false
                property var positionedModel: null
                property string positionedUri: ""
                property bool restoringPosition: false
                onFolderModelChanged: { positionedModel = null; Qt.callLater(restorePosition) }
                onUriChanged: { positionedModel = null; Qt.callLater(restorePosition) }
                property real revealOffset: 0
                transform: Translate { x: card.revealOffset }
                readonly property int cursorIndex: files.currentIndex
                readonly property bool active: index === columns.activeColumn
                width: widthPx
                height: viewport.height
                color: active ? Theme.surfaceContainerLow : Theme.surface
                border.width: active ? 2 : 1
                border.color: active ? Theme.primary : Theme.outlineVariant
                objectName: "columnsCard-" + index
                function ownsSlot() {
                    return !inPool && index >= 0 && index < chain.count && chain.get(index).uri === uri
                        && chain.get(index).folderModel === folderModel
                }
                function savePosition(allowRefreshing) {
                    // A pooled/offscreen or newly rebound ListView can already have
                    // reset contentY while its model roles still name this slot. Its
                    // transient geometry must never replace the last admitted anchor.
                    if (!ownsSlot() || restoringPosition || positionedModel !== folderModel || positionedUri !== uri
                            || !columns.visibleColumn(index) || !folderModel || folderModel.busy
                            || (!allowRefreshing && folderModel.refreshing) || folderModel.count < 1) return
                    const first = files.indexAt(1, files.contentY + 1)
                    if (first < 0) return
                    const item = files.itemAtIndex(first)
                    if (!item) return
                    const cursor = folderModel.rowSourceSnapshot(files.currentIndex)
                    const anchor = folderModel.rowSourceSnapshot(first)
                    // A temporary refresh/sort cannot replace a valid saved anchor
                    // with an unavailable snapshot. Retry after the model settles.
                    if (!anchor.length) return
                    columns.copyState(index, cursor.length ? cursor : cursorIdentity, anchor,
                        files.contentY - (item ? item.y : first * columns.rowHeight))
                }
                function captureSettledSelection() {
                    if (!ownsSlot()) return
                    columns.captureSelection(index, "modelDataChanged")
                    reconcileBranch()
                }
                function restorePosition() {
                    if (!ownsSlot()) return
                    if (!folderModel || folderModel.busy || folderModel.refreshing || folderModel.count < 1) {
                        if (active) columns.currentIndex = -1
                        return
                    }
                    if (!columns.restorePendingSelection(index)) return
                    files.forceLayout()
                    const cursor = cursorIdentity.length ? folderModel.rowForSourceSnapshot(cursorIdentity) : -2
                    const anchor = anchorIdentity.length ? folderModel.rowForSourceSnapshot(anchorIdentity) : -2
                    if (cursor === -1 || anchor === -1) return
                    restoringPosition = true
                    files.currentIndex = cursor >= 0 ? cursor : cursorIdentity.length ? -1 : 0
                    if (anchor >= 0) {
                        files.positionViewAtIndex(anchor, ListView.Beginning)
                        files.contentY = Math.max(files.originY,
                            Math.min(files.originY + Math.max(0, files.contentHeight - files.height), files.contentY + offset))
                    }
                    if (active) columns.currentIndex = files.currentIndex
                    positionedUri = uri
                    positionedModel = folderModel
                    restoringPosition = false
                    Qt.callLater(reconcileBranch)
                }
                function reconcileBranch() {
                    if (!ownsSlot() || !folderModel || folderModel.busy || folderModel.refreshing
                            || folderModel.sorting || index + 1 >= chain.count) return
                    const entry = columns.cached(uri)
                    // A rebound card's initial zero selection is not user intent.
                    // Admit reconciliation only after restoring this exact model and
                    // completing the selection transaction, never inside its signals.
                    if (!entry || entry.folderModel !== folderModel || entry.restoringSelection
                            || positionedModel !== folderModel || positionedUri !== uri) return
                    if (!columns.restorePendingSelection(index) || entry.selectionRestorePending || entry.restoringSelection) return
                    let selected = []
                    try { selected = JSON.parse(folderModel.selectedSourcesJson()) } catch (failure) { return }
                    if (selected.length !== 1 || selected[0].uri !== chain.get(index + 1).uri) {
                        if (columns.diagnosticBranchChanges)
                            console.info("columns branch truncate", index, "count", chain.count,
                                "next", chain.get(index + 1).uri, "selected", JSON.stringify(selected).slice(0, 700),
                                "saved", entry.selectionSources.slice(0, 700), "pending", entry.selectionRestorePending)
                        columns.truncateAfter(index)
                    }
                }
                function setCursor(row) {
                    if (files.currentIndex === row) return
                    previousCursor = files.currentIndex
                    files.currentIndex = row
                }
                function revealCursor() { files.positionViewAtIndex(files.currentIndex, ListView.Contain) }
                function indexAt(x, y) {
                    const point = files.mapFromItem(card, x, y)
                    return files.indexAt(point.x + files.contentX, point.y + files.contentY)
                }
                function positionViewAtIndex(row, mode) { files.positionViewAtIndex(row, mode) }
                Component.onCompleted: {
                    columns.ensureColumn(index)
                    Qt.callLater(restorePosition)
                }
                ListView.onReused: {
                    card.inPool = false
                    card.positionedModel = null
                    card.opacity = 1
                    card.revealOffset = 0
                    columns.ensureColumn(index)
                    Qt.callLater(restorePosition)
                }
                // Position is committed on user movement/deactivation. By pooled(),
                // Qt may have reset the nested view already; do not sample it here.
                ListView.onPooled: { card.inPool = true; card.positionedModel = null }
                Connections {
                    target: card.folderModel
                    enabled: !card.inPool
                    function onBusyChanged() {
                        if (card.folderModel && !card.folderModel.busy)
                            Qt.callLater(() => { card.restorePosition(); card.reconcileBranch() })
                    }
                    function onCountChanged() { if (card.folderModel && !card.folderModel.busy) Qt.callLater(card.restorePosition) }
                    function onSelectedCountChanged() {
                        if (card.ownsSlot()) columns.captureSelection(card.index, "selectedCountChanged")
                        Qt.callLater(card.reconcileBranch)
                    }
                    function onDataChanged() { Qt.callLater(card.captureSettledSelection) }
                    function onRefreshingChanged() {
                        if (card.folderModel && !card.folderModel.refreshing)
                            Qt.callLater(() => { card.restorePosition(); card.reconcileBranch() })
                    }
                    function onSortApplied() { Qt.callLater(() => { card.restorePosition(); card.reconcileBranch() }) }
                    function onRefreshAboutToApply() { card.savePosition(true) }
                    function onRefreshApplied() { Qt.callLater(card.restorePosition) }
                }
                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 2
                    spacing: 0
                    RowLayout {
                        Layout.fillWidth: true
                        Layout.preferredHeight: 36
                        spacing: 0
                        Label {
                            Layout.fillWidth: true
                            leftPadding: Theme.spaceS
                            text: card.folderModel && card.folderModel.location.length ? card.folderModel.location : card.uri
                            textFormat: Text.PlainText
                            elide: Text.ElideMiddle
                            color: card.active ? Theme.primary : Theme.mOnSurfaceVariant
                            font.family: Theme.fontFamily
                            font.pixelSize: Theme.fontSmall
                            Accessible.name: text
                        }
                        ToolbarButton {
                            objectName: "columnsNarrower-" + card.index
                            text: "−"
                            compact: true
                            enabled: card.widthPx > columns.minimumColumnWidth
                            Accessible.name: qsTr("Narrower column")
                            onClicked: columns.setColumnWidth(card.index, card.widthPx - 20)
                        }
                        ToolbarButton {
                            objectName: "columnsWider-" + card.index
                            text: "+"
                            compact: true
                            enabled: card.widthPx < columns.maximumColumnWidth
                            Accessible.name: qsTr("Wider column")
                            onClicked: columns.setColumnWidth(card.index, card.widthPx + 20)
                        }
                    }
                    Item {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        ListView {
                            id: files
                            objectName: "columnsList-" + card.index
                            anchors.fill: parent
                            anchors.margins: 2
                            clip: true
                            reuseItems: true
                            cacheBuffer: Math.max(0, height)
                            boundsBehavior: Flickable.StopAtBounds
                            keyNavigationEnabled: false
                            model: card.folderModel
                            currentIndex: -1
                            ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                            onMovementEnded: card.savePosition()
                            delegate: Rectangle {
                                id: row
                                required property int index
                                required property string name
                                required property string entryUri
                                readonly property bool cutPending: { const revision = cutLifecycle.revision; return cutLifecycle.isCut(entryUri) }
                                required property bool isDirectory
                                required property bool isSelected
                                required property string iconSymbol
                                objectName: "columnsRow-" + card.index + "-" + index
                                width: files.width
                                height: columns.rowHeight
                                radius: Theme.radiusSmall
                                color: isSelected ? Theme.primaryContainer : hover.hovered ? Theme.surfaceContainer : "transparent"
                                border.width: card.active && columns.activeFocus && files.currentIndex === index ? 2 : 0
                                border.color: Theme.primary
                                RowLayout {
                                    anchors.fill: parent
                                    anchors.leftMargin: Theme.spaceS
                                    anchors.rightMargin: Theme.spaceS
                                    spacing: Theme.spaceS
                                    LayoutMirroring.enabled: false
                                    LayoutMirroring.childrenInherit: false
                                    MaterialIcon { symbol: row.iconSymbol; color: Theme.primary; font.pixelSize: 18 }
                                    Label {
                                        Layout.fillWidth: true
                                        objectName: "cutVisualName"
                                        text: row.name
                                        opacity: row.cutPending ? 0.55 : 1
                                        textFormat: Text.PlainText
                                        elide: Text.ElideMiddle
                                        color: row.isSelected ? Theme.mOnPrimaryContainer : Theme.mOnSurface
                                        font.family: Theme.fontFamily
                                        font.pixelSize: Theme.fontNormal
                                    }
                                    Label { objectName: "cutVisualBadge"; visible: row.cutPending; text: qsTr("Cut"); textFormat: Text.PlainText; color: Theme.mOnSurfaceVariant; font.pixelSize: Theme.fontSmall }
                                    MaterialIcon { visible: row.isDirectory; symbol: "chevron_right"; color: Theme.mOnSurfaceVariant; font.pixelSize: 18 }
                                }
                                HoverHandler { id: hover }
                                TapHandler {
                                    acceptedButtons: Qt.LeftButton
                                    enabled: columns.interactionEnabled
                                    onTapped: eventPoint => columns.choose(card.index, row.index, point.modifiers, true)
                                    onDoubleTapped: {
                                        columns.choose(card.index, row.index, 0, false)
                                        columns.openCurrent(false)
                                    }
                                }
                                TapHandler {
                                    acceptedButtons: Qt.RightButton
                                    enabled: columns.interactionEnabled
                                    onTapped: {
                                        columns.interacted()
                                        columns.activateColumn(card.index, false)
                                        if (!row.isSelected) columns.choose(card.index, row.index, 0, false)
                                        else { card.setCursor(row.index); columns.currentIndex = row.index }
                                        const point = row.mapToItem(null, row.width / 2, row.height / 2)
                                        columns.contextMenuRequested(row.index, point.x, point.y)
                                    }
                                }
                            }
                        }
                        ColumnLayout {
                            anchors.centerIn: parent
                            width: Math.max(0, parent.width - Theme.spaceM * 2)
                            visible: !card.folderModel || card.folderModel.busy || card.folderModel.error.length || card.folderModel.count === 0
                            spacing: Theme.spaceS
                            Label {
                                Layout.fillWidth: true
                                text: !card.folderModel ? qsTr("This column was released from the cache.")
                                    : card.folderModel.busy ? qsTr("Loading…")
                                    : card.folderModel.error.length ? card.folderModel.error : qsTr("Empty folder")
                                textFormat: Text.PlainText
                                color: card.folderModel && card.folderModel.error.length ? Theme.error : Theme.mOnSurfaceVariant
                                wrapMode: Text.Wrap
                                horizontalAlignment: Text.AlignHCenter
                            }
                            ToolbarButton {
                                objectName: "columnsRetry-" + card.index
                                Layout.alignment: Qt.AlignHCenter
                                visible: !card.folderModel || (!card.folderModel.busy && card.folderModel.error.length > 0)
                                text: qsTr("Retry")
                                onClicked: {
                                    const model = columns.ensureColumn(card.index)
                                    if (model && !model.busy) model.refresh()
                                }
                            }
                        }
                    }
                }
                Rectangle {
                    width: 5
                    anchors.top: parent.top
                    anchors.bottom: parent.bottom
                    anchors.right: parent.right
                    color: resize.containsMouse ? Theme.primary : "transparent"
                    MouseArea {
                        id: resize
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.SplitHCursor
                        property real startX: 0
                        property real startWidth: 0
                        onPressed: mouse => { startX = resize.mapToItem(columns, mouse.x, mouse.y).x; startWidth = card.widthPx }
                        onPositionChanged: mouse => {
                            if (pressed) columns.setColumnWidth(card.index, startWidth + resize.mapToItem(columns, mouse.x, mouse.y).x - startX)
                        }
                    }
                }
            }
        }
    }
    function handleKey(event) {
        if (!interactionEnabled || (event.modifiers & (Qt.AltModifier | Qt.MetaModifier))) return false
        switch (event.key) {
        case Qt.Key_Up: moveCursor(-1, 0, event.modifiers); break
        case Qt.Key_Down: moveCursor(1, 0, event.modifiers); break
        case Qt.Key_Home: moveCursor(0, -1, event.modifiers); break
        case Qt.Key_End: moveCursor(0, 1, event.modifiers); break
        case Qt.Key_PageUp: moveCursor(-Math.max(1, Math.floor(viewport.height / rowHeight)), 0, event.modifiers); break
        case Qt.Key_PageDown: moveCursor(Math.max(1, Math.floor(viewport.height / rowHeight)), 0, event.modifiers); break
        case Qt.Key_Left:
            if (event.modifiers & (Qt.ControlModifier | Qt.ShiftModifier)) return false
            goUp(); break
        case Qt.Key_Right:
            if (event.modifiers & (Qt.ControlModifier | Qt.ShiftModifier)) return false
            if (activeDirectoryModel && currentIndex >= 0 && activeDirectoryModel.isDirectoryRow(currentIndex)) openCurrent(false)
            break
        case Qt.Key_Return:
        case Qt.Key_Enter:
            if (event.isAutoRepeat || event.modifiers) return false
            openCurrent(false); break
        case Qt.Key_Space:
            if (event.isAutoRepeat || event.modifiers || currentIndex < 0) return false
            quickViewRequested(currentIndex); break
        default: return false
        }
        event.accepted = true
        return true
    }
    Keys.onPressed: event => { if (handleKey(event)) event.accepted = true }
}
