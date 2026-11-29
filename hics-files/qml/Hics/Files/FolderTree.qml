pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

// URI-keyed tree cursor/selection: a nested EntryId belongs to its own listing and
// must never be sent to the root FolderModel's destructive operations.
ListView {
    id: treeView
    objectName: "treeViewport"
    required property var directoryModel
    property var rows: []
    property string currentUri: ""
    property string anchorUri: ""
    property var selectedUris: []
    property var sourceIdentities: ({})
    readonly property int selectedCount: selectedUris.length
    readonly property string currentName: { const row = rows[indexOfUri(currentUri)]; return row ? row.name : "" }
    readonly property bool currentDirectory: { const row = rows[indexOfUri(currentUri)]; return row ? row.directory : false }
    property bool restoring: false
    property string notice: ""
    signal listingNeeded(string uri)
    signal activationRequested(string uri, string name)
    signal previewRequested(string uri, string name, bool directory)
    signal interacted()
    signal contextMenuRequested(int index, real sceneX, real sceneY)
    clip: true
    reuseItems: true
    cacheBuffer: Math.max(0, height)
    boundsBehavior: Flickable.StopAtBounds
    keyNavigationEnabled: false
    model: rows
    ScrollBar.vertical: ScrollBar {}

    function indexOfUri(uri) {
        for (let i = 0; i < rows.length; ++i) if (rows[i].uri === uri) return i
        return -1
    }
    // Freeze the observation when a source becomes selected. A background refresh
    // must never silently replace an admitted source with a new inode at the same URI.
    onSelectedUrisChanged: captureSelectionSources()
    function captureSelectionSources() {
        const captured = ({})
        for (const uri of selectedUris) {
            if (sourceIdentities[uri]) { captured[uri] = sourceIdentities[uri]; continue }
            const row = rows[indexOfUri(uri)]
            if (!row || !row.sourceSnapshot) continue
            try {
                const source = JSON.parse(row.sourceSnapshot)
                if (source.length === 1 && source[0].uri === uri && source[0].identity)
                    captured[uri] = source[0].identity
            } catch (error) {}
        }
        sourceIdentities = captured
    }
    function selectedSourcesJson() {
        if (!selectedUris.length) return "[]"
        if (selectedUris.length > 10000) return ""
        const sources = []
        for (const uri of selectedUris) {
            if (!sourceIdentities[uri]) return ""
            sources.push({uri: uri, identity: sourceIdentities[uri]})
        }
        const result = JSON.stringify(sources)
        return result.length <= 4 * 1024 * 1024 ? result : ""
    }
    function selectedNamesJson() {
        return JSON.stringify(selectedUris.slice(0, 50).map(uri => {
            const row = rows[indexOfUri(uri)]
            return row ? row.name : ""
        }))
    }
    function selectAll() {
        selectedUris = rows.map(row => row.uri)
        directoryModel.clearSelection()
        interacted()
    }
    function invertSelection() {
        selectedUris = rows.map(row => row.uri).filter(uri => selectedUris.indexOf(uri) < 0)
        directoryModel.clearSelection()
        interacted()
    }
    function requestContext(index, sceneX, sceneY) {
        const row = rows[index]
        if (!row) return
        if (selectedUris.indexOf(row.uri) < 0) choose(index, Qt.NoModifier, false)
        currentUri = row.uri
        currentIndex = index
        forceActiveFocus()
        contextMenuRequested(index, sceneX, sceneY)
    }
    function keyboardContext() {
        const index = indexOfUri(currentUri)
        if (index < 0) return
        const item = itemAtIndex(index)
        const position = item ? item.mapToItem(null, 0, item.height) : mapToItem(null, 0, 0)
        requestContext(index, position.x, position.y)
    }
    function refresh() {
        const retained = currentUri
        restoring = true
        try { rows = JSON.parse(directoryModel.treeRowsJson()) } catch (error) { rows = [] }
        let requested = false
        for (const row of rows) {
            if (row.directory && row.expanded && !row.loading && !row.empty && !row.failed && directoryModel.treeExpand(row.uri)) {
                requested = true
                listingNeeded(row.uri)
            }
        }
        if (requested) rows = JSON.parse(directoryModel.treeRowsJson())
        const visible = new Set(rows.map(row => row.uri))
        selectedUris = selectedUris.filter(uri => visible.has(uri))
        if (!visible.has(currentUri)) currentUri = rows.length ? rows[0].uri : ""
        currentIndex = indexOfUri(currentUri)
        restoring = false
    }
    Connections {
        target: treeView.directoryModel
        function onTreeRowsChanged() { treeView.refresh() }
    }
    onCurrentIndexChanged: {
        if (!restoring && rows[currentIndex]) currentUri = rows[currentIndex].uri
    }
    function clearSelection() {
        selectedUris = []
        anchorUri = ""
        directoryModel.clearSelection()
        interacted()
    }
    function choose(index, modifiers, keyboard) {
        const row = rows[index]
        if (!row) return
        notice = ""
        const previous = currentUri
        const control = !!(modifiers & Qt.ControlModifier)
        const shift = !!(modifiers & Qt.ShiftModifier)
        currentUri = row.uri
        currentIndex = index
        if (shift) {
            if (!anchorUri.length) anchorUri = keyboard && previous.length ? previous : row.uri
            const anchor = indexOfUri(anchorUri)
            if (anchor < 0) {
                selectedUris = [row.uri]
                anchorUri = row.uri
            } else {
                const range = rows.slice(Math.min(anchor, index), Math.max(anchor, index) + 1).map(item => item.uri)
                selectedUris = control ? Array.from(new Set(selectedUris.concat(range))) : range
            }
        } else if (control) {
            if (!keyboard) {
                selectedUris = selectedUris.indexOf(row.uri) >= 0 ? selectedUris.filter(uri => uri !== row.uri) : selectedUris.concat([row.uri])
                if (!anchorUri.length) anchorUri = row.uri
            }
        } else {
            selectedUris = [row.uri]
            anchorUri = row.uri
        }
        // Root IDs and nested IDs must not be confused by toolbar commands.
        directoryModel.clearSelection()
        positionViewAtIndex(index, ListView.Contain)
        interacted()
    }
    function toggle(index) {
        const row = rows[index]
        if (!row || !row.directory) return
        notice = ""
        if (row.expanded) {
            const prefix = row.uri + "/"
            const removedSelection = selectedUris.some(uri => uri.startsWith(prefix))
            if (currentUri.startsWith(prefix)) currentUri = row.uri
            selectedUris = selectedUris.filter(uri => !uri.startsWith(prefix))
            if (removedSelection && selectedUris.indexOf(row.uri) < 0) selectedUris = selectedUris.concat([row.uri])
            if (anchorUri.startsWith(prefix)) anchorUri = row.uri
            directoryModel.treeCollapse(row.uri)
        } else if (directoryModel.treeExpand(row.uri)) {
            listingNeeded(row.uri)
        }
        directoryModel.clearSelection()
        refresh()
        interacted()
    }
    function activateCurrent() {
        const row = rows[indexOfUri(currentUri)]
        if (!row) return
        activationRequested(row.uri, row.name)
    }
    function previewCurrent() {
        const row = rows[indexOfUri(currentUri)]
        if (row) previewRequested(row.uri, row.name, row.directory)
    }
    function handleKey(event) {
        if (event.modifiers & (Qt.AltModifier | Qt.MetaModifier)) return false
        if (event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && event.modifiers === Qt.ShiftModifier)) {
            if (!event.isAutoRepeat) keyboardContext()
            return true
        }
        let index = indexOfUri(currentUri)
        if (index < 0 && rows.length) index = 0
        switch (event.key) {
        case Qt.Key_Down: choose(Math.min(rows.length - 1, index + 1), event.modifiers, true); return true
        case Qt.Key_Up: choose(Math.max(0, index - 1), event.modifiers, true); return true
        case Qt.Key_Home: choose(0, event.modifiers, true); return true
        case Qt.Key_End: choose(rows.length - 1, event.modifiers, true); return true
        case Qt.Key_PageDown: choose(Math.min(rows.length - 1, index + Math.max(1, Math.floor(height / 32))), event.modifiers, true); return true
        case Qt.Key_PageUp: choose(Math.max(0, index - Math.max(1, Math.floor(height / 32))), event.modifiers, true); return true
        case Qt.Key_Right: {
            const row = rows[index]
            if (row && row.directory) {
                if (!row.expanded) toggle(index)
                else if (rows[index + 1] && rows[index + 1].depth > row.depth) choose(index + 1, event.modifiers, true)
            }
            return true
        }
        case Qt.Key_Left: {
            const row = rows[index]
            if (row && row.directory && row.expanded) toggle(index)
            else if (row) {
                for (let parent = index - 1; parent >= 0; --parent) {
                    if (rows[parent].depth < row.depth) { choose(parent, event.modifiers, true); break }
                }
            }
            return true
        }
        case Qt.Key_Return:
        case Qt.Key_Enter:
            if (event.modifiers === Qt.NoModifier && !event.isAutoRepeat) activateCurrent()
            return true
        case Qt.Key_Space:
            if (event.isAutoRepeat) return true
            if (event.modifiers === Qt.NoModifier) previewCurrent()
            else if ((event.modifiers & Qt.ControlModifier) && (event.modifiers & Qt.ShiftModifier)) clearSelection()
            else if (index >= 0) choose(index, event.modifiers, false)
            return true
        case Qt.Key_A:
            if (!(event.modifiers & Qt.ControlModifier)) return false
            if (!event.isAutoRepeat) {
                if (event.modifiers & Qt.ShiftModifier) invertSelection()
                else selectAll()
            }
            return true
        case Qt.Key_Escape:
            // The owning FileView handles Escape layers, including cut before selection.
            return false
        case Qt.Key_Delete:
        case Qt.Key_F2:
            notice = qsTr("Operations on a nested selection are not available yet.")
            return true
        default: return false
        }
    }
    Keys.onPressed: event => { if (handleKey(event)) event.accepted = true }
    header: Label {
        width: treeView.width
        visible: treeView.notice.length > 0
        height: visible ? implicitHeight : 0
        text: treeView.notice
        color: Theme.error
        font.family: Theme.fontFamily
        wrapMode: Text.Wrap
        padding: Theme.spaceS
    }
    delegate: Item {
        id: treeRow
        required property var modelData
        required property int index
        readonly property bool cutPending: { const revision = cutLifecycle.revision; return cutLifecycle.isCut(modelData.uri) }
        readonly property bool selected: treeView.selectedUris.indexOf(modelData.uri) >= 0
        readonly property bool current: treeView.currentUri === modelData.uri
        readonly property real indent: Math.min(Math.max(0, treeView.width * 0.35), (modelData.depth || 0) * Theme.spaceL)
        width: ListView.view ? ListView.view.width : 0
        height: modelData.failed ? 56 : 32
        Accessible.role: Accessible.ListItem
        Accessible.name: modelData.name
        Accessible.selected: selected
        Accessible.focused: current && treeView.activeFocus
        Rectangle {
            anchors.fill: parent
            color: treeRow.selected ? Theme.primaryContainer : Theme.mOnSurface
            opacity: treeRow.selected ? 1 : rowHover.hovered ? 0.06 : 0
            radius: Theme.radiusSmall
        }
        Rectangle {
            anchors.fill: parent
            anchors.margins: 1
            visible: treeRow.current && treeView.activeFocus
            radius: Theme.radiusSmall
            color: "transparent"
            border.width: 2
            border.color: Theme.primary
        }
        Repeater {
            model: Math.min(8, treeRow.modelData.depth || 0)
            Rectangle {
                required property int index
                x: Theme.spaceM + Math.min(treeRow.indent, index * Theme.spaceL) + 15
                width: 1
                height: treeRow.height
                color: Theme.outlineVariant
            }
        }
        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: Theme.spaceM + treeRow.indent
            spacing: Theme.spaceS
            Item {
                objectName: "treeTwisty-" + treeRow.index
                Layout.preferredWidth: 32
                Layout.minimumWidth: 32
                Layout.maximumWidth: 32
                Layout.fillHeight: true
                Accessible.role: Accessible.Button
                Accessible.name: treeRow.modelData.expanded ? qsTr("Collapse folder") : qsTr("Expand folder")
                Accessible.ignored: !treeRow.modelData.directory
                Accessible.onPressAction: treeView.toggle(treeRow.index)
                MaterialIcon {
                    anchors.centerIn: parent
                    visible: treeRow.modelData.directory
                    symbol: treeRow.modelData.loading ? "progress_activity" : treeRow.modelData.expanded ? "expand_more" : "chevron_right"
                    color: treeRow.modelData.failed ? Theme.error : Theme.mOnSurfaceVariant
                    font.pixelSize: 18
                    RotationAnimator on rotation {
                        running: treeRow.modelData.loading && !Motion.reduced
                        from: 0
                        to: 360
                        duration: Theme.extraLargeDuration
                        loops: Animation.Infinite
                    }
                }
                TapHandler {
                    acceptedButtons: Qt.LeftButton
                    enabled: treeRow.modelData.directory
                    onTapped: { treeView.forceActiveFocus(); treeView.toggle(treeRow.index) }
                }
            }
            Item {
                Layout.fillWidth: true
                Layout.fillHeight: true
                RowLayout {
                    anchors.fill: parent
                    spacing: Theme.spaceS
                    MaterialIcon { symbol: treeRow.modelData.directory ? "folder" : "draft"; color: Theme.primary; font.pixelSize: 18 }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 0
                        Label {
                            Layout.fillWidth: true
                            objectName: "cutVisualName"
                            text: treeRow.modelData.name
                            opacity: treeRow.cutPending ? 0.55 : 1
                            textFormat: Text.PlainText
                            elide: Text.ElideMiddle
                            color: treeRow.selected ? Theme.mOnPrimaryContainer : Theme.mOnSurface
                            font.family: Theme.fontFamily
                            font.italic: treeRow.modelData.empty
                        }
                        Label {
                            Layout.fillWidth: true
                            visible: treeRow.modelData.failed
                            text: qsTr("Unable to read this folder. Use the arrow to retry.")
                            textFormat: Text.PlainText
                            color: Theme.error
                            font.family: Theme.fontFamily
                            font.pixelSize: Theme.fontSmall
                            elide: Text.ElideRight
                        }
                    }
                    Label { objectName: "cutVisualBadge"; visible: treeRow.cutPending; text: qsTr("Cut"); textFormat: Text.PlainText; color: Theme.mOnSurfaceVariant; font.pixelSize: Theme.fontSmall }
                    Label { visible: treeRow.modelData.empty; text: qsTr("Empty"); color: Theme.mOnSurfaceVariant; font.pixelSize: Theme.fontSmall }
                }
                TapHandler {
                    acceptedButtons: Qt.LeftButton
                    onTapped: { treeView.forceActiveFocus(); treeView.choose(treeRow.index, point.modifiers, false) }
                    onDoubleTapped: { if (!(point.modifiers & (Qt.ControlModifier | Qt.ShiftModifier | Qt.AltModifier | Qt.MetaModifier))) { treeView.forceActiveFocus(); treeView.activateCurrent() } }
                }
            }
        }
        TapHandler {
            acceptedButtons: Qt.RightButton
            onTapped: {
                const position = treeRow.mapToItem(null, point.position.x, point.position.y)
                treeView.requestContext(treeRow.index, position.x, position.y)
            }
        }
        HoverHandler { id: rowHover }
    }
    // Import only an identity-validated snapshot from the owning FileView. Keep the
    // captured identities; URI-only reconstruction could admit a replaced file.
    function restoreSelectionSources(snapshot) {
        let captured = []
        try { captured = JSON.parse(snapshot) } catch (error) {}
        const identities = ({})
        const uris = []
        for (const source of captured) {
            if (!source.identity || indexOfUri(source.uri) < 0) continue
            identities[source.uri] = source.identity
            uris.push(source.uri)
        }
        sourceIdentities = identities
        selectedUris = uris
        currentUri = uris.length ? uris[0] : rows.length ? rows[0].uri : ""
        anchorUri = uris.length ? uris[0] : ""
        currentIndex = indexOfUri(currentUri)
        if (currentIndex >= 0) positionViewAtIndex(currentIndex, ListView.Contain)
    }
    Component.onCompleted: {
        const captured = directoryModel.busy ? "[]" : directoryModel.selectedSourcesJson()
        directoryModel.treeReset()
        refresh()
        restoreSelectionSources(captured)
        directoryModel.clearSelection()
    }
}
