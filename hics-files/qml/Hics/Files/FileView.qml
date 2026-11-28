pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import Hics.Files 1.0
FocusScope {
    id: root
    required property var directoryModel
    /// Whether a context menu is logically open. `visible` stays true while the close
    // transition plays, so a caller deciding whether to take focus must ask `opened`.
    readonly property bool contextMenuVisible: contextMenu.opened
    property bool newFolderEditing: false
    property bool renamingEntry: false
    property bool externalModalOpen: false
    signal copyToRequested()
    /// Move the selection to a destination chosen by the user (REQ-OPS-040/041).
    signal moveToRequested()
    function beginRename() {
        if (directoryModel.busy || directoryModel.creatingDirectory || newFolderEditing || directoryModel.selectedCount !== 1) return
        directoryModel.clearCreationError()
        if (!directoryModel.prepareRename()) return
        clearTypeAhead()
        // The menu that offered "Rename" is a focus-taking popup. It must close before the
        // editor asks for focus, or a refresh arriving while both are open re-grabs the
        // focus for the view and the next keystroke leaves the field (REQ-KBD-021).
        contextMenu.close()
        renamingEntry = true
        newFolderEditing = true
        creationEditor.text = directoryModel.renameName
        Qt.callLater(() => { if (newFolderEditing) creationEditor.focusName() })
    }
    function beginNewFolder() {
        if (directoryModel.busy || directoryModel.creatingDirectory || newFolderEditing) return
        clearTypeAhead()
        directoryModel.clearCreationError()
        renamingEntry = false
        newFolderEditing = true
        creationEditor.text = qsTr("New folder")
        Qt.callLater(() => { if (newFolderEditing) creationEditor.focusName() })
    }
    function cancelNewFolder() {
        if (directoryModel.creatingDirectory) return
        newFolderEditing = false
        renamingEntry = false
        directoryModel.clearCreationError()
        typeInput.forceActiveFocus()
    }
    NewFolderEditor {
        id: creationEditor
        objectName: "newFolderEditor"
        anchors.left: parent.left; anchors.right: parent.right; anchors.top: parent.top
        visible: root.newFolderEditing
        directoryModel: root.directoryModel
        renameMode: root.renamingEntry
        onCancelRequested: root.cancelNewFolder()
    }
    /// The active view mode (REQ-VIEW-040, spec §14: Ctrl+1 icons, Ctrl+2 details,
    /// Ctrl+4 tree). A single mode value rather than a flag per view: with a flag per view
    /// two of them can be true at once and the loader has to pick arbitrarily.
    property string mode: "list"
    /// Whether the icon grid is the active component; the loader follows this.
    readonly property bool iconsActive: mode === "icons"
    /// Whether the tree is the active component.
    readonly property bool treeActive: mode === "tree"
    function setMode(value) {
        if (mode === value) return
        mode = value
    }
    /// Kept for the existing call sites and probes.
    function setIcons(value) {
        setMode(value ? "icons" : "list")
    }
    /// Whether the icon grid is showing; kept for the existing call sites.
    readonly property bool icons: mode === "icons"
    property int zoomLevel: Theme.defaultZoom
    readonly property int iconSize: Theme.iconSizes[zoomLevel]
    readonly property int rowHeight: Theme.rowHeights[zoomLevel]
    property real wheelRemainder: 0
    property int zoomGeneration: 0
    function changeZoom(steps) { setZoom(zoomLevel + steps) }
    function resetZoom() { setZoom(Theme.defaultZoom) }
    function setZoom(level) {
        const next = Math.max(0, Math.min(Theme.iconSizes.length - 1, level))
        if (zoomLevel === next) return
        const generation = ++zoomGeneration
        const identity = directoryModel.rowIdentity(currentIndex)
        zoomLevel = next
        if (loader.item) loader.item.forceLayout()
        zoomNotice.restart()
        Qt.callLater(() => {
            if (generation !== zoomGeneration) return
            const row = directoryModel.rowForIdentity(identity)
            if (loader.item && row >= 0) {
                loader.item.forceLayout()
                loader.item.positionViewAtIndex(row, ListView.Contain)
            }
        })
    }
    Timer { id: zoomNotice; interval: 1200 }
    Label {
        objectName: "zoomIndicator"
        z: 2
        visible: zoomNotice.running
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        padding: Theme.small
        text: qsTr("Icon size: %1 px").arg(root.iconSize)
        color: Theme.mOnSurface
        background: Rectangle { color: Theme.surfaceContainerHigh; radius: Theme.radiusMedium; border.width: 1; border.color: Theme.outlineVariant }
        Accessible.role: Accessible.StaticText
    }
    function handleZoomWheel(event) {
        if (event.angleDelta.y !== 0) wheelRemainder += event.angleDelta.y / 120
        else wheelRemainder += event.pixelDelta.y / 40
        const steps = Math.trunc(wheelRemainder)
        if (steps !== 0) { wheelRemainder -= steps; changeZoom(steps) }
        event.accepted = true
    }
    readonly property string typeAheadText: typeInput.text
    readonly property bool typeAheadComposing: typeInput.inputMethodComposing
    readonly property bool typeAheadActivationReady: !typeInput.text.length || (!directoryModel.typeAheadSearching && directoryModel.typeAheadMatch.length > 0 && !directoryModel.typeAheadError.length)
    readonly property string typeAheadStatus: typeInput.inputMethodComposing
        ? qsTr("Input: \"%1%2\"").arg(typeInput.text).arg(typeInput.preeditText)
        : typeInput.text.length ? qsTr("Prefix: \"%1\" → %2").arg(typeInput.text).arg(directoryModel.typeAheadError || directoryModel.typeAheadMatch || (directoryModel.typeAheadSearching ? qsTr("Search…") : qsTr("No matches"))) : ""
    property int previousPrefixLength: 0
    property bool typeAheadReverse: false
    property bool typeAheadIncludeCurrent: false
    function clearTypeAhead() {
        prefixTimer.stop()
        typeInput.text = ""
        previousPrefixLength = 0
        directoryModel.clearTypeAhead()
    }
    function searchPrefix(includeCurrent, restartExpiry = true, reverse = false) {
        if (!activeFocus || newFolderEditing || typeInput.inputMethodComposing || directoryModel.busy || directoryModel.sorting) return
        if (!typeInput.text.length) { clearTypeAhead(); return }
        if (restartExpiry) prefixTimer.restart()
        typeAheadReverse = reverse
        typeAheadIncludeCurrent = includeCurrent
        directoryModel.findTypeAhead(typeInput.text, currentIndex, reverse, includeCurrent)
    }
    Timer { id: prefixTimer; interval: 1000; onTriggered: root.clearTypeAhead() }
    TextInput {
        id: typeInput
        objectName: "typeAheadInput"
        width: 1; height: 1
        opacity: 0
        focus: true
        activeFocusOnTab: true // Disabled while editing; Qt already excludes disabled items from Tab.
        enabled: !root.newFolderEditing
        maximumLength: 1024
        containmentMask: Item { }
        inputMethodHints: Qt.ImhNoPredictiveText | Qt.ImhNoAutoUppercase
        Accessible.ignored: true
        Keys.forwardTo: [root]
        TapHandler { onTapped: root.activated() }
    Keys.onPressed: event => {
            // Commands are forwarded first; never let this internal input own clipboard/undo shortcuts.
            if (!inputMethodComposing && (event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier))) event.accepted = true
        }
        onTextEdited: {
            if (root.directoryModel.busy || root.directoryModel.sorting) { root.clearTypeAhead(); return }
            const editing = text.length < root.previousPrefixLength
            root.previousPrefixLength = text.length
            root.searchPrefix(editing)
        }
        onInputMethodComposingChanged: {
            if (inputMethodComposing) { prefixTimer.stop(); root.directoryModel.clearTypeAhead() }
            else root.searchPrefix(false)
        }
    }
    onActiveFocusChanged: if (!activeFocus) clearTypeAhead()
    property int currentIndex: -1
    /// The row the keyboard cursor is on. REQ-SEL-022: a cursor exists whenever there are
    /// rows, even with nothing selected, so a key pressed before any navigation still has
    /// a target.
    readonly property int cursorRow: currentIndex >= 0 ? currentIndex
        : (directoryModel.count > 0 ? 0 : -1)
    readonly property Item currentItem: loader.item ? loader.item.currentItem : null
    readonly property int columns: icons ? Math.max(1, Math.floor(width / (iconSize + 80))) : 1
    readonly property real cellWidth: Math.floor(width / columns)
    readonly property real cellHeight: iconSize + 72
    readonly property int pageStep: Math.max(1, Math.floor((loader.item ? loader.item.height : height) / (icons ? cellHeight : rowHeight + 2))) * columns
    property bool switching: false
    property int viewGeneration: 0
    signal modeReady()
    signal activationRequested(int row)
    /// Shift+Delete: permanent removal, always confirmed by the window.
    signal permanentDeleteRequested()
    /// Space: preview the entry without launching anything (REQ-SEL-015).
    signal quickViewRequested(int row)
    /// Ctrl+K: open the filter bar (REQ-KBD §7).
    signal filterRequested()
    /// A pointer press landed inside; the window uses it to pick the active panel.
    signal activated()
    signal contextOpenRequested(int row, bool ask)
    signal propertiesRequested(int row)
    function activate(row) { activationRequested(row) }
    function showContext(row, selected, x, y) {
        if (directoryModel.busy || switching || row < 0 || row >= directoryModel.count) return
        clearTypeAhead()
        forceActiveFocus()
        currentIndex = row
        if (!selected) directoryModel.selectRow(row, 0)
        contextMenu.targetIdentity = directoryModel.rowIdentity(row)
        contextMenu.popup(x, y)
    }
    HicsMenu {
        id: contextMenu
        objectName: "fileContextMenu"
        property string targetIdentity: ""
        property int refreshRevision: 0
        readonly property int targetRow: {
            const revision = refreshRevision
            return root.directoryModel.rowForIdentity(targetIdentity)
        }
        readonly property bool singleTarget: targetRow >= 0 && root.directoryModel.selectedCount <= 1 && !root.directoryModel.busy
        palette.window: Theme.surfaceContainerHigh
        palette.windowText: Theme.mOnSurface
        palette.text: Theme.mOnSurface
        palette.highlight: Theme.primaryContainer
        palette.highlightedText: Theme.mOnSurface
        font.family: Theme.fontFamily
        // Chrome (membrane plate, fillet, M03 transitions) comes from HicsMenu.
        // When the exit transition finishes, Qt itself returns the focus to whatever held it
        // before the popup opened — the row list. If an editor has taken the keyboard since,
        // give it back to the editor rather than keeping the hand-back (REQ-KBD-021).
        onClosed: {
            if (root.newFolderEditing) { Qt.callLater(() => { if (root.newFolderEditing) creationEditor.focusName() }) }
            else if (!root.externalModalOpen) root.forceActiveFocus()
        }
        MenuItem { text: qsTr("Rename"); enabled: contextMenu.singleTarget && !root.directoryModel.creatingDirectory; onTriggered: root.beginRename() }
        MenuItem { text: qsTr("Create folder"); enabled: !root.directoryModel.busy && !root.directoryModel.creatingDirectory; onTriggered: root.beginNewFolder() }
        MenuItem { text: qsTr("Open"); enabled: contextMenu.singleTarget; onTriggered: root.contextOpenRequested(contextMenu.targetRow, false) }
        MenuItem { text: qsTr("Open with…"); enabled: contextMenu.singleTarget; onTriggered: root.contextOpenRequested(contextMenu.targetRow, true) }
        MenuSeparator {}
        MenuItem { objectName: "copyFilesAction"; text: qsTr("Copy"); enabled: root.directoryModel.selectedCount > 0 && !root.directoryModel.busy; onTriggered: root.directoryModel.copySelectionFiles() }
        MenuItem { objectName: "copyToAction"; text: qsTr("Copy to…"); enabled: root.directoryModel.selectedCount > 0 && !root.directoryModel.busy; onTriggered: root.copyToRequested() }
        MenuItem { objectName: "moveToAction"; text: qsTr("Move to…"); enabled: root.directoryModel.selectedCount > 0 && !root.directoryModel.busy && !root.directoryModel.trashing; onTriggered: root.moveToRequested() }
        MenuItem { text: qsTr("Copy path"); enabled: root.directoryModel.selectedCount > 0 && !root.directoryModel.busy; onTriggered: root.directoryModel.copySelectionText(false) }
        MenuItem { text: qsTr("Copy name"); enabled: root.directoryModel.selectedCount > 0 && !root.directoryModel.busy; onTriggered: root.directoryModel.copySelectionText(true) }
        MenuSeparator {}
        MenuItem {
            objectName: "trashAction"
            text: qsTr("Move to trash")
            enabled: root.directoryModel.selectedCount > 0 && !root.directoryModel.busy && !root.directoryModel.trashing
            onTriggered: root.directoryModel.trashSelection()
        }
        MenuItem {
            objectName: "deletePermanentlyAction"
            // Permanent removal is never the default action (REQ-OPS-062): it asks
            // for explicit confirmation and lists the objects.
            text: qsTr("Delete permanently…")
            enabled: root.directoryModel.selectedCount > 0 && !root.directoryModel.busy && !root.directoryModel.trashing
            onTriggered: root.permanentDeleteRequested()
        }
        MenuSeparator {}
        MenuItem { text: qsTr("Select all"); onTriggered: root.directoryModel.selectAll() }
        MenuItem { text: qsTr("Invert selection"); enabled: root.directoryModel.count > 0 && !root.directoryModel.busy; onTriggered: root.directoryModel.invertSelection() }
        MenuItem { text: qsTr("Deselect"); enabled: root.directoryModel.selectedCount > 0; onTriggered: root.directoryModel.clearSelection() }
        MenuSeparator {}
        MenuItem { text: qsTr("Properties"); enabled: contextMenu.singleTarget; onTriggered: root.propertiesRequested(contextMenu.targetRow) }
    }
    Connections {
        target: root.directoryModel
        function onLocationChanged() { contextMenu.close(); ++root.zoomGeneration; root.clearTypeAhead(); if (!root.directoryModel.creatingDirectory) root.newFolderEditing = false }
        function onCreatingDirectoryChanged() {
            if (!root.directoryModel.creatingDirectory) Qt.callLater(() => root.directoryModel.flushRefresh())
            if (!root.directoryModel.creatingDirectory && !root.directoryModel.creationError.length) {
                root.newFolderEditing = false
                typeInput.forceActiveFocus()
            } else if (!root.directoryModel.creatingDirectory && root.newFolderEditing) {
                Qt.callLater(() => { if (root.newFolderEditing) creationEditor.focusName() })
            }
        }
        function onEntryEditFinished() { root.cancelNewFolder() }
        function onDirectoryCreated(row) {
            ++root.zoomGeneration
            root.currentIndex = row
            if (loader.item) loader.item.positionViewAtIndex(row, ListView.Contain)
        }
        function onCountChanged() {
            // A background refresh changes the row count. Closing the menu here starts an
            // exit transition, and when that transition finishes Qt hands the focus back to
            // the row list — even though an editor has taken the keyboard meanwhile
            // (REQ-KBD-021). While a name is being typed the menu is inert, so leave it
            // alone and let the editor keep the focus.
            if (contextMenu.opened && !root.newFolderEditing) contextMenu.close()
            if (!root.directoryModel.refreshing) { ++root.zoomGeneration; root.clearTypeAhead() }
        }
        function onBusyChanged() { if (!root.directoryModel.busy) root.directoryModel.flushRefresh() }
        function onRefreshingChanged() { if (!root.directoryModel.refreshing) root.directoryModel.flushRefresh() }
        function onRefreshAboutToApply() { root.captureRefreshAnchor() }
        function onRefreshApplied() {
            contextMenu.refreshRevision = (contextMenu.refreshRevision + 1) % 1048576
            if (contextMenu.opened && contextMenu.targetRow < 0) contextMenu.close()
            root.restoreRefreshAnchor()
            // A read epoch can cancel an in-flight query. Retry the current live input,
            // without extending its expiry on every background filesystem event.
            if (typeInput.text.length && (root.directoryModel.typeAheadSearching || !root.directoryModel.typeAheadMatch.length || root.directoryModel.typeAheadError.length))
                root.searchPrefix(root.typeAheadIncludeCurrent, false, root.typeAheadReverse)
        }
        function onSortingChanged() { if (root.directoryModel.sorting) root.clearTypeAhead(); else root.directoryModel.flushRefresh() }
        function onTypeAheadFound(row) {
            if (!root.activeFocus || typeInput.inputMethodComposing || !typeInput.text.length) return
            ++root.zoomGeneration
            root.currentIndex = row
            if (loader.item) loader.item.positionViewAtIndex(row, ListView.Contain)
        }
    }
    property var refreshAnchor: null
    function captureRefreshAnchor() {
        const viewport = loader.item
        if (!viewport) return
        let first = -1
        for (let delta = 1; delta <= 10 && first < 0; ++delta)
            first = viewport.indexAt(1, viewport.contentY + delta)
        const item = first >= 0 ? viewport.itemAtIndex(first) : null
        refreshAnchor = {cursor: directoryModel.rowIdentity(currentIndex), oldCursor: currentIndex,
                         first: directoryModel.rowIdentity(first), offset: item ? item.y - viewport.contentY : 0,
                         y: viewport.contentY, mode: viewGeneration}
    }
    function restoreRefreshAnchor() {
        const anchor = refreshAnchor
        refreshAnchor = null
        if (!anchor) return
        const generation = ++zoomGeneration
        const row = directoryModel.rowForIdentity(anchor.cursor)
        currentIndex = row >= 0 ? row : Math.min(anchor.oldCursor, directoryModel.count - 1)
        Qt.callLater(() => {
            if (generation !== zoomGeneration || anchor.mode !== viewGeneration || !loader.item) return
            const viewport = loader.item
            viewport.currentIndex = currentIndex
            viewport.forceLayout()
            const first = directoryModel.rowForIdentity(anchor.first)
            if (first >= 0) { viewport.positionViewAtIndex(first, ListView.Beginning); viewport.forceLayout() }
            const item = first >= 0 ? viewport.itemAtIndex(first) : null
            const y = item ? item.y - anchor.offset : anchor.y
            viewport.contentY = Math.max(viewport.originY, Math.min(viewport.originY + Math.max(0, viewport.contentHeight - viewport.height), y))
        })
    }
    /// One place that performs the switch, whatever the target mode.
    onModeChanged: {
        clearTypeAhead()
        const generation = ++viewGeneration
        switching = true
        Qt.callLater(() => {
            if (generation !== viewGeneration) return
            const index = currentIndex
            if (loader.item) {
                loader.item.forceLayout()
                loader.item.currentIndex = index
                if (index >= 0) loader.item.positionViewAtIndex(index, ListView.Contain)
            }
            switching = false
            forceActiveFocus()
            modeReady()
        })
    }
    function selectionModifiers(modifiers) {
        return ((modifiers & Qt.ControlModifier) ? 1 : 0) | ((modifiers & Qt.ShiftModifier) ? 2 : 0)
    }
    function moveCursor(target, modifiers) {
        if (!directoryModel.count || directoryModel.busy || switching) return
        clearTypeAhead()
        if ((modifiers & Qt.ShiftModifier) && currentIndex >= 0) directoryModel.anchorRange(currentIndex)
        currentIndex = currentIndex < 0 ? 0 : Math.max(0, Math.min(directoryModel.count - 1, target))
        if (loader.item) loader.item.positionViewAtIndex(currentIndex, ListView.Contain)
        if (!(modifiers & Qt.ControlModifier) || (modifiers & Qt.ShiftModifier))
            directoryModel.selectRow(currentIndex, selectionModifiers(modifiers))
    }
    onCurrentIndexChanged: if (loader.item && loader.item.currentIndex !== currentIndex) loader.item.currentIndex = currentIndex
    // The list view carries a column header (REQ-VIEW-032); the icon grid has none.
    ListHeader {
        id: listHeader
        objectName: "listHeaderHost"
        anchors.top: parent.top
        anchors.left: parent.left
        anchors.right: parent.right
        visible: !root.iconsActive
        directoryModel: root.directoryModel
        // A width change is the folder's own choice; the model stores it with the rest of
        // the view state (REQ-VIEW-031).
        // Start from the folder's remembered widths and refresh them on navigation.
        widths: {
            const raw = root.directoryModel.columnWidthsJson()
            try { return JSON.parse(raw) } catch (error) { return [0, 0, 0, 0] }
        }
        onColumnWidthsChanged: widths => root.directoryModel.setColumnWidths(JSON.stringify(widths))
        onAutoFitRequested: index => root.directoryModel.autoFitColumn(index)
    }
    Loader {
        id: loader
        anchors.fill: parent
        anchors.topMargin: (root.newFolderEditing ? creationEditor.height + Theme.small : 0)
            + (listHeader.visible ? listHeader.height : 0)
        enabled: !root.newFolderEditing
        sourceComponent: root.treeActive ? tree : (root.iconsActive ? grid : list)
        onLoaded: item.currentIndex = root.currentIndex
    }
    Component {
        id: tree
        FolderTree {
            id: treeComponent
            directoryModel: root.directoryModel
            // REQ-VIEW-042: the tree renders only rows whose ancestors are open, so opening
            // a folder asks for its children instead of the tree walking the filesystem.
            Connections {
                target: treeComponent
                function onListingNeeded(uri) { root.listTreeChildren(uri) }
            }
            Component.onCompleted: { directoryModel.treeReset(); refresh() }
            Connections {
                target: root.directoryModel
                // Every rebuild of the projection rebuilds the tree root too: the tree shows
                // the same entries, so it must not keep a snapshot from an earlier folder.
                function onRefreshApplied() { root.resetTree() }
                function onCountChanged() { root.resetTree() }
            }
        }
    }
    /// Rebuild the tree root from the current listing.
    function resetTree() {
        directoryModel.treeReset()
        if (loader.item && loader.item.refresh) loader.item.refresh()
    }
    /// List one folder for the tree. The model lists it and delivers the children itself;
    /// the tree re-reads its rows on the model's change signals.
    function listTreeChildren(uri) {
        directoryModel.treeList(uri)
    }
    Component {
        id: list
        ListView {
            objectName: "listViewport"
            WheelHandler { target: null; acceptedModifiers: Qt.ControlModifier; onWheel: event => root.handleZoomWheel(event) }
            clip: true
            reuseItems: true
            // One screen of cache (REQ-VIEW-020); guarded because a negative value is an error.
            cacheBuffer: Math.max(0, height)
            keyNavigationEnabled: false
            focus: false
            spacing: 2
            model: root.directoryModel
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: ScrollBar {}
            delegate: FileDelegate { controller: root }
            onCurrentIndexChanged: if (!root.switching) root.currentIndex = currentIndex
        }
    }
    Component {
        id: grid
        GridView {
            objectName: "gridViewport"
            WheelHandler { target: null; acceptedModifiers: Qt.ControlModifier; onWheel: event => root.handleZoomWheel(event) }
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
            ScrollBar.vertical: ScrollBar {}
            delegate: FileDelegate { controller: root }
            onCurrentIndexChanged: if (!root.switching) root.currentIndex = currentIndex
        }
    }
    TapHandler {
        enabled: !root.newFolderEditing
        onTapped: {
            const item = loader.item
            if (!item || item.indexAt(point.position.x + item.contentX, point.position.y + item.contentY) >= 0) return
            if (point.modifiers & (Qt.AltModifier | Qt.MetaModifier)) return
            root.clearTypeAhead()
            if (point.modifiers & Qt.ShiftModifier)
                root.directoryModel.selectRow(root.directoryModel.count - 1, root.selectionModifiers(point.modifiers))
            else if (!(point.modifiers & Qt.ControlModifier))
                root.directoryModel.clearSelection()
        }
    }
    Keys.onPressed: event => {
        if (newFolderEditing) { event.accepted = false; return }
        if (typeInput.inputMethodComposing && event.key !== Qt.Key_Escape) { event.accepted = false; return }
        if ((event.modifiers & Qt.ControlModifier) && !(event.modifiers & (Qt.AltModifier | Qt.MetaModifier))) {
            if (event.key === Qt.Key_Equal || event.key === Qt.Key_Plus || event.key === Qt.Key_Minus || event.key === Qt.Key_0) {
                if (event.key === Qt.Key_0) resetZoom()
                else changeZoom(event.key === Qt.Key_Minus ? -1 : 1)
                event.accepted = true
                return
            }
        }
        if (event.matches(StandardKey.Copy)) {
            if (!event.isAutoRepeat && !directoryModel.busy && directoryModel.selectedCount > 0) directoryModel.copySelectionFiles()
            event.accepted = true
            return
        }
        if (event.key === Qt.Key_C && (event.modifiers === (Qt.ControlModifier | Qt.ShiftModifier) || event.modifiers === (Qt.ControlModifier | Qt.AltModifier))) {
            if (!event.isAutoRepeat) directoryModel.copySelectionText(event.modifiers === (Qt.ControlModifier | Qt.AltModifier))
            event.accepted = true
            return
        }
        if (event.modifiers & (Qt.AltModifier | Qt.MetaModifier)) return
        if (event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && event.modifiers === Qt.ShiftModifier)) {
            if (!event.isAutoRepeat) {
                const item = currentItem
                const position = item ? item.mapToItem(root, 0, item.height) : Qt.point(0, 0)
                showContext(currentIndex, directoryModel.selectedCount > 0, position.x, position.y)
            }
            event.accepted = true
            return
        }
        switch (event.key) {
        case Qt.Key_Down:
            if (icons && currentIndex >= 0 && Math.floor(currentIndex / columns) === Math.floor((directoryModel.count - 1) / columns)) break
            moveCursor(currentIndex + columns, event.modifiers); break
        case Qt.Key_Up:
            if (icons && currentIndex >= 0 && currentIndex < columns) break
            moveCursor(currentIndex - columns, event.modifiers); break
        case Qt.Key_Right:
            if (!icons) return
            moveCursor(currentIndex + 1, event.modifiers); break
        case Qt.Key_Left:
            if (!icons) return
            moveCursor(currentIndex - 1, event.modifiers); break
        case Qt.Key_PageDown:
            if (event.modifiers & Qt.ControlModifier) return // Reserved for next tab.
            moveCursor(currentIndex + pageStep, event.modifiers); break
        case Qt.Key_PageUp:
            if (event.modifiers & Qt.ControlModifier) return // Reserved for previous tab.
            moveCursor(currentIndex - pageStep, event.modifiers); break
        case Qt.Key_Backspace:
            if (typeInput.text.length || event.modifiers !== Qt.NoModifier) return
            if (!event.isAutoRepeat && !directoryModel.busy && !switching) directoryModel.goUp()
            break
        case Qt.Key_Home: moveCursor(0, event.modifiers); break
        case Qt.Key_End: moveCursor(directoryModel.count - 1, event.modifiers); break
        case Qt.Key_A:
            if (!(event.modifiers & Qt.ControlModifier)) return
            if (event.isAutoRepeat) { event.accepted = true; return }
            clearTypeAhead()
            if (event.modifiers & Qt.ShiftModifier) directoryModel.invertSelection()
            else directoryModel.selectAll()
            break
        case Qt.Key_K:
            // Ctrl+K opens the filter even from a text field (REQ-KBD-011).
            if (event.modifiers !== Qt.ControlModifier) return
            if (event.isAutoRepeat) { event.accepted = true; return }
            clearTypeAhead()
            root.filterRequested()
            break
        case Qt.Key_H:
            // Ctrl+H toggles hidden entries (§7); the model keeps the remembered state.
            if (event.modifiers !== Qt.ControlModifier) return
            if (event.isAutoRepeat) { event.accepted = true; return }
            clearTypeAhead()
            // The model returns the cursor to keep; dropping it loses the selection.
            root.currentIndex = root.directoryModel.toggleHidden(root.currentIndex)
            break
        case Qt.Key_Space:
            if (!(event.modifiers & (Qt.ControlModifier | Qt.ShiftModifier))) {
                // Plain Space previews the entry and must never launch it (REQ-SEL-015).
                // IME must win while a composition is active (REQ-SEL-018).
                if (event.isAutoRepeat || typeInput.inputMethodComposing) return
                if (cursorRow < 0) return
                root.quickViewRequested(cursorRow)
                break
            }
            if (event.isAutoRepeat) { event.accepted = true; return }
            clearTypeAhead()
            if ((event.modifiers & Qt.ControlModifier) && (event.modifiers & Qt.ShiftModifier)) directoryModel.clearSelection()
            else {
                if (event.modifiers & Qt.ControlModifier) directoryModel.anchorRange(currentIndex)
                directoryModel.selectRow(currentIndex, (event.modifiers & Qt.ControlModifier) ? 1 : 2)
            }
            break
        case Qt.Key_X:
            if (!(event.modifiers & Qt.ControlModifier) || (event.modifiers & (Qt.ShiftModifier | Qt.AltModifier | Qt.MetaModifier))) return
            if (event.isAutoRepeat) { event.accepted = true; return }
            if (directoryModel.selectedCount === 0) return
            root.moveToRequested()
            break
        case Qt.Key_Delete:
            // Delete means "move to the trash" (REQ-OPS-060). Shift+Delete is
            // permanent and therefore goes through an explicit confirmation dialog
            // opened by the window; the view only reports the intent.
            if (event.isAutoRepeat) { event.accepted = true; return }
            if (typeInput.text.length || directoryModel.selectedCount === 0) return
            clearTypeAhead()
            if (event.modifiers & Qt.ShiftModifier) root.permanentDeleteRequested()
            else directoryModel.trashSelection()
            break
        case Qt.Key_Escape: {
            // REQ-KBD-013: exactly one layer per press, in the documented order. The order
            // lives in the model so it can be tested; this switch only performs it.
            // Bit values match `escape_flags` in the model: filter, quick view, dialog,
            // menu, rename, new folder, type-ahead.
            let flags = 0
            if (root.externalModalOpen) flags |= 4
            if (root.contextMenuVisible) flags |= 8
            if (root.renamingEntry) flags |= 16
            if (root.newFolderEditing) flags |= 32
            if (typeInput.text.length > 0) flags |= 64
            const layer = directoryModel.escapeLayer(flags)
            if (layer === 7) { clearTypeAhead(); Qt.inputMethod.reset() }
            // Both the rename and the new-folder field are the same editor; dismissing it
            // is one action either way.
            else if (layer === 5 || layer === 6) { cancelNewFolder() }
            else if (layer === 8) { directoryModel.clearSelection() }
            else return
            break
        }
        case Qt.Key_F3:
            if (!typeInput.text.length || typeInput.inputMethodComposing) return
            root.searchPrefix(false, true, !!(event.modifiers & Qt.ShiftModifier))
            break
        default: return
        }
        event.accepted = true
    }
    Keys.onReturnPressed: event => {
        if (newFolderEditing) { event.accepted = false; return }
        if (typeInput.inputMethodComposing) { event.accepted = false; return }
        if (event.isAutoRepeat) { event.accepted = true; return }
        if (event.modifiers & (Qt.ControlModifier | Qt.ShiftModifier | Qt.AltModifier | Qt.MetaModifier)) { event.accepted = false; return }
        if (!typeAheadActivationReady) { event.accepted = true; return }
        activate(currentIndex)
    }
    Keys.onEnterPressed: event => {
        if (newFolderEditing) { event.accepted = false; return }
        if (typeInput.inputMethodComposing) { event.accepted = false; return }
        if (event.isAutoRepeat) { event.accepted = true; return }
        if (event.modifiers & (Qt.ControlModifier | Qt.ShiftModifier | Qt.AltModifier | Qt.MetaModifier)) { event.accepted = false; return }
        if (!typeAheadActivationReady) { event.accepted = true; return }
        activate(currentIndex)
    }
}
