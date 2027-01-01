pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

// URI-keyed tree cursor/selection: a nested EntryId belongs to its own listing and
// must never be sent to the root FolderModel's destructive operations.
ListView {
    id: treeView
    required property var directoryModel
    property string renameEditingUri: ""
    property bool interactionEnabled: true
    property var rows: []
    property string currentUri: ""
    property int treeProjectionRevision: 0
    readonly property var selectedUris: {
        directoryModel.selectionRevision;
        treeProjectionRevision;
        return JSON.parse(directoryModel.treeSelectedUrisJson());
    }
    readonly property int selectedCount: {
        directoryModel.selectionRevision;
        treeProjectionRevision;
        return directoryModel.treeSelectedCount();
    }
    readonly property string currentName: {
        const row = rows[indexOfUri(currentUri)];
        return row ? row.name : "";
    }
    readonly property bool currentDirectory: {
        const row = rows[indexOfUri(currentUri)];
        return row ? row.directory : false;
    }
    property bool restoring: false
    property string notice: ""
    property var transientBranches: []
    property string waitingUri: ""
    property real waitProgress: 0
    signal listingNeeded(string uri)
    signal activationRequested(string uri, string name)
    signal newTabUriRequested(string uri, bool directory)
    signal previewRequested(string uri, string name, bool directory)
    signal interacted
    signal contextMenuRequested(int index, real sceneX, real sceneY)

    function indexOfUri(uri) {
        for (let i = 0; i < rows.length; ++i)
            if (rows[i].uri === uri)
                return i;
        return -1;
    }
    function selectedSourcesJson() {
        return directoryModel.treeSelectedSourcesJson();
    }
    function selectedNamesJson() {
        return JSON.stringify(selectedUris.slice(0, 50).map(uri => {
            const row = rows[indexOfUri(uri)];
            return row ? row.name : "";
        }));
    }
    function selectAll() {
        directoryModel.treeSelectAll();
        interacted();
    }
    function invertSelection() {
        directoryModel.treeInvertSelection();
        interacted();
    }
    function requestContext(index, sceneX, sceneY) {
        const row = rows[index];
        if (!row)
            return;
        if (selectedUris.indexOf(row.uri) < 0)
            choose(index, Qt.NoModifier, false);
        else
            directoryModel.treeMoveSelectionCursor(row.uri);
        currentUri = row.uri;
        currentIndex = index;
        forceActiveFocus();
        contextMenuRequested(index, sceneX, sceneY);
    }
    function keyboardContext() {
        const target = selectedUris.length && !selectedUris.includes(currentUri) ? selectedUris[0] :
                                                                                   currentUri;
        const index = target ? indexOfUri(target) : (rows.length ? 0 : -1);
        if (index < 0)
            return;
        const item = itemAtIndex(index);
        const position = item ? item.mapToItem(null, 0, item.height) : mapToItem(null, 0, 0);
        requestContext(index, position.x, position.y);
    }
    function springOpen(index) {
        const node = rows[index];
        if (!node || !node.directory || node.expanded || !interactionEnabled)
            return;
        transientBranches.push(node.uri);
        if (directoryModel.treeHover(node.uri, true))
            listingNeeded(node.uri);
        refresh();
    }
    function finishSpring() {
        waitingUri = "";
        if (!transientBranches.length)
            return;
        for (let i = transientBranches.length - 1; i >= 0; --i)
            directoryModel.treeHover(transientBranches[i], false);
        transientBranches = [];
        refresh();
    }
    function refresh() {
        restoring = true;
        const previousIndex = indexOfUri(currentUri);
        try {
            rows = JSON.parse(directoryModel.treeRowsJson());
        } catch (error) {
            rows = [];
        }
        // Rehydrate saved branches without exhausting treeList's eight permits.
        // A loaded non-empty node already has its first child in this projection.
        let slots = 4;
        for (const row of rows)
            if (row.loading)
                --slots;
        const requests = [];
        for (let i = 0; slots > 0 && i < rows.length; ++i) {
            const row = rows[i];
            if (row.directory && row.expanded && !row.loading && !row.empty && !row.failed && (!rows[i
                                                                                                     + 1] || rows[i
                                                                                                                  + 1].depth
                                                                                               <= row.depth)
                    && directoryModel.treeHover(row.uri, true)) {
                requests.push(row.uri);
                --slots;
            }
        }
        if (requests.length)
            rows = JSON.parse(directoryModel.treeRowsJson());
        // treeReset also reaches refresh directly, without a treeRowsChanged signal.
        ++treeProjectionRevision;
        const visible = new Set(rows.map(row => row.uri));
        const lead = directoryModel.treeSelectionLeadUri();
        if (visible.has(lead))
            currentUri = lead;
        else
            // Reset temporarily omits expanded children until their async listing arrives.
            // Keep the owner's frozen cursor through this partial projection.
            if (!visible.has(currentUri) && !rows.some(row => row.loading)) {
                // REQ-A11Y-017: a removed focused node moves the cursor to its neighbour.
                const neighbour = rows.length ? Math.max(0, Math.min(previousIndex >= 0
                                                                     ? previousIndex : 0,
                                                                     rows.length - 1)) : -1;
                currentUri = neighbour >= 0 ? rows[neighbour].uri : "";
            }
        currentIndex = indexOfUri(currentUri);
        restoring = false;
        if (requests.length) {
            publish.submitting = true;
            for (const uri of requests)
                listingNeeded(uri);
            publish.submitting = false;
        }
        if (walk.plan && !rows.some(row => row.loading))
            walk.restart();
    }
    function clearSelection() {
        directoryModel.treeClearSelection();
        interacted();
    }
    function choose(index, modifiers, keyboard) {
        if (!interactionEnabled)
            return;
        const row = rows[index];
        if (!row)
            return;
        notice = "";
        const previous = currentUri;
        const control = !!(modifiers & Qt.ControlModifier);
        const shift = !!(modifiers & Qt.ShiftModifier);
        currentUri = row.uri;
        currentIndex = index;
        if (shift && keyboard && rows.length)
            directoryModel.treeAnchorRange(previous || rows[0].uri);
        if (!(control && keyboard && !shift))
            directoryModel.treeSelectUri(row.uri, (control ? 1 : 0) | (shift ? 2 : 0));
        else
            directoryModel.treeMoveSelectionCursor(row.uri);
        positionViewAtIndex(index, ListView.Contain);
        interacted();
    }
    function toggle(index) {
        if (!interactionEnabled)
            return;
        const row = rows[index];
        if (!row || !row.directory)
            return;
        walk.stopPlan();
        notice = "";
        if (row.expanded) {
            const prefix = row.uri + "/";
            if (currentUri.startsWith(prefix))
                currentUri = row.uri;
            directoryModel.treeCollapse(row.uri);
        } else if (directoryModel.treeExpand(row.uri)) {
            listingNeeded(row.uri);
        }
        refresh();
        interacted();
    }
    function activateCurrent() {
        if (!interactionEnabled)
            return;
        const row = rows[indexOfUri(currentUri)];
        if (!row)
            return;
        activationRequested(row.uri, row.name);
    }
    function previewCurrent() {
        const row = rows[indexOfUri(currentUri)];
        if (row)
            previewRequested(row.uri, row.name, row.directory);
    }
    function handleKey(event) {
        if (interactionEnabled && !renameEditingUri) {
            const ctrl = event.modifiers === Qt.ControlModifier;
            const all = event.modifiers === (Qt.ControlModifier | Qt.AltModifier);
            const star = event.key === Qt.Key_Asterisk && treeView.Window.window?.vimMode && !(
                      event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier));
            if ((ctrl || all) && event.key === Qt.Key_Left) {
                if (!event.isAutoRepeat)
                    walk.collapseAllTree();
                return true;
            }
            if (((ctrl || all) && event.key === Qt.Key_Right) || star) {
                if (!event.isAutoRepeat && (!ctrl || currentDirectory))
                    walk.expandAllTree(ctrl ? currentUri : "");
                return true;
            }
            if (event.key === Qt.Key_Escape && walk.plan && event.modifiers === Qt.NoModifier) {
                if (!event.isAutoRepeat)
                    walk.cancelWalk();
                return true;
            }
        }
        if (event.modifiers & (Qt.AltModifier | Qt.MetaModifier))
            return false;
        if (arrowRepeat.consume(event))
            return true;
        if (event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && event.modifiers
                                          === Qt.ShiftModifier)) {
            if (!event.isAutoRepeat)
                keyboardContext();
            return true;
        }
        let index = indexOfUri(currentUri);
        if (index < 0 && rows.length)
            index = 0;
        switch (event.key) {
        case Qt.Key_Down:
            choose(Math.min(rows.length - 1, index + 1), event.modifiers, true);
            return true;
        case Qt.Key_Up:
            choose(Math.max(0, index - 1), event.modifiers, true);
            return true;
        case Qt.Key_Home:
            choose(0, event.modifiers, true);
            return true;
        case Qt.Key_End:
            choose(rows.length - 1, event.modifiers, true);
            return true;
        case Qt.Key_PageDown:
            choose(Math.min(rows.length - 1, index + Math.max(1, Math.floor(height / 32))),
                   event.modifiers, true);
            return true;
        case Qt.Key_PageUp:
            choose(Math.max(0, index - Math.max(1, Math.floor(height / 32))), event.modifiers,
                   true);
            return true;
        case Qt.Key_Right:
        {
            const row = rows[index];
            if (row && row.directory) {
                if (!row.expanded)
                    toggle(index);
                else if (rows[index + 1] && rows[index + 1].depth > row.depth)
                    choose(index + 1, event.modifiers, true);
            }
            return true;
        }
        case Qt.Key_Left:
        {
            const row = rows[index];
            if (row && row.directory && row.expanded)
                toggle(index);
            else if (row) {
                for (let parent = index - 1; parent >= 0; --parent) {
                    if (rows[parent].depth < row.depth) {
                        choose(parent, event.modifiers, true);
                        break;
                    }
                }
            }
            return true;
        }
        case Qt.Key_Return:
        case Qt.Key_Enter:
            if (event.modifiers === Qt.NoModifier && !event.isAutoRepeat)
                activateCurrent();
            return true;
        case Qt.Key_Space:
            if (event.isAutoRepeat)
                return true;
            if (event.modifiers === Qt.NoModifier)
                previewCurrent();
            else if ((event.modifiers & Qt.ControlModifier) && (event.modifiers & Qt.ShiftModifier))
                clearSelection();
            else if (index >= 0)
                choose(index, event.modifiers, false);
            return true;
        case Qt.Key_A:
            if (!(event.modifiers & Qt.ControlModifier))
                return false;
            if (!event.isAutoRepeat) {
                if (event.modifiers & Qt.ShiftModifier)
                    invertSelection();
                else
                    selectAll();
            }
            return true;
        case Qt.Key_Escape:
            // The owning FileView handles Escape layers, including cut before selection.
            return false;
        case Qt.Key_Delete:
            // The owning FileView freezes checked sources for trash or confirmation.
            return false;
        case Qt.Key_F2:
            // FileView owns the shared editor and freezes the visible selection.
            return false;
        default:
            return false;
        }
    }
    onCurrentIndexChanged: {
        if (!restoring && rows[currentIndex])
            currentUri = rows[currentIndex].uri;
    }
    Keys.onPressed: event => {
        if (handleKey(event))
            event.accepted = true;
    }
    Component.onCompleted: {
        directoryModel.treeReset();
        refresh();
        const lead = directoryModel.treeSelectionLeadUri();
        if (indexOfUri(lead) >= 0)
            currentUri = lead;
        currentIndex = indexOfUri(currentUri);
        if (currentIndex >= 0)
            positionViewAtIndex(currentIndex, ListView.Contain);
    }
    objectName: "treeViewport"
    clip: true
    reuseItems: true
    cacheBuffer: Math.max(0, height)
    boundsBehavior: Flickable.StopAtBounds
    keyNavigationEnabled: false
    model: rows
    ScrollBar.vertical: ScrollBar {}
    // Use the published tree projection only. Indexing the directory model here
    // would also hit hidden descendants or root rows with unrelated identities.
    acceptedButtons: Qt.NoButton
    headerPositioning: ListView.OverlayHeader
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
        readonly property string renameAnchorUri: modelData.uri
        readonly property Item renameNameSlot: treeName
        readonly property bool cutPending: {
            const revision = cutLifecycle.revision;
            return cutLifecycle.isCut(modelData.uri);
        }
        readonly property bool selected: treeView.selectedUris.indexOf(modelData.uri) >= 0
        readonly property bool current: treeView.currentUri === modelData.uri
        readonly property real indent: Math.min(Math.max(0, treeView.width * 0.35), (
                                                    modelData.depth || 0) * Theme.spaceL)
        width: ListView.view ? ListView.view.width : 0
        height: Math.max(Theme.touchTargetSize, Theme.scaled(modelData.failed ? 56 : 32))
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
        SelectionMark {
            selected: treeRow.selected
        }
        Rectangle {
            anchors.fill: parent
            anchors.margins: Theme.hairlineInset
            visible: treeRow.current && treeView.activeFocus
            radius: Theme.radiusSmall
            color: "transparent"
            border.width: Theme.focusStrokeWidth
            border.color: Theme.focusRingColor
        }
        Repeater {
            model: Math.min(8, treeRow.modelData.depth || 0)
            Rectangle {
                required property int index
                x: Math.round(Theme.spaceM + Math.min(treeRow.indent, index * Theme.spaceL) + 15)
                width: 1
                height: treeRow.height
                color: Theme.outline
            }
        }
        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: Theme.spaceM + treeRow.indent
            anchors.rightMargin: Theme.spaceM
            spacing: Theme.spaceS
            Item {
                Accessible.onPressAction: treeView.toggle(treeRow.index)
                objectName: "treeTwisty-" + treeRow.index
                // REQ-A11Y-035: one twisty is a 44 px touch target as well as a mouse target.
                Layout.preferredWidth: Math.max(Theme.touchTargetSize, Theme.scaled(32))
                Layout.minimumWidth: Math.max(Theme.touchTargetSize, Theme.scaled(32))
                Layout.maximumWidth: Math.max(Theme.touchTargetSize, Theme.scaled(32))
                Layout.fillHeight: true
                Accessible.role: Accessible.Button
                Accessible.name: treeRow.modelData.expanded ? qsTr("Collapse folder") : qsTr(
                                                                  "Expand folder")
                Accessible.ignored: !treeRow.modelData.directory
                MaterialIcon {
                    anchors.centerIn: parent
                    visible: treeRow.modelData.directory
                    symbol: treeRow.modelData.loading ? "progress_activity" :
                                                        treeRow.modelData.expanded ? "expand_more" :
                                                                                     "chevron_right"
                    color: treeRow.modelData.failed ? Theme.error : Theme.mOnSurfaceVariant
                    font.pixelSize: Theme.fontLarge
                    RotationAnimator on rotation {
                        running: treeRow.modelData.loading && !Motion.reduced
                        from: 0
                        to: 360
                        duration: Motion.spinnerDuration
                        loops: Animation.Infinite
                    }
                }
                TapHandler {
                    onTapped: {
                        if (point.modifiers & (Qt.AltModifier | Qt.MetaModifier))
                            return;
                        treeView.forceActiveFocus();
                        treeView.toggle(treeRow.index);
                    }
                    acceptedButtons: Qt.LeftButton
                    enabled: treeView.interactionEnabled && treeRow.modelData.directory
                }
            }
            Item {
                Layout.fillWidth: true
                Layout.fillHeight: true
                RowLayout {
                    anchors.fill: parent
                    spacing: Theme.spaceS
                    MaterialIcon {
                        symbol: treeRow.modelData.directory ? "folder" : "draft"
                        color: Theme.primary
                        font.pixelSize: Theme.fontLarge
                        Canvas {
                            property real fraction: visible ? treeView.waitProgress : 0
                            onFractionChanged: if (visible)
                                                   requestPaint()
                            onVisibleChanged: if (visible)
                                                  requestPaint()
                            onPaint: {
                                const ctx = getContext("2d");
                                ctx.clearRect(0, 0, width, height);
                                ctx.lineWidth = Theme.focusStrokeWidth;
                                ctx.strokeStyle = Theme.primary;
                                ctx.beginPath();
                                ctx.arc(width / 2, height / 2, width / 2 - ctx.lineWidth, -Math.PI
                                        / 2, (2 * fraction - 0.5) * Math.PI);
                                ctx.stroke();
                            }
                            objectName: "folderHoldProgress"
                            anchors.centerIn: parent
                            width: Theme.scaled(30)
                            height: width
                            visible: treeView.waitingUri === treeRow.modelData.uri
                        }
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 0
                        Label {
                            id: treeName
                            Layout.fillWidth: true
                            objectName: "cutVisualName"
                            text: Format.fileCaption(treeRow.modelData.name, font, width, treeView.rows, treeRow.index, treeView.rows.length, treeRow.modelData.uri, false)
                            opacity: treeView.renameEditingUri === treeRow.modelData.uri ? 0 :
                                                                                           treeRow.cutPending
                                                                                           ? 0.55 : 1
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
                    Label {
                        objectName: "cutVisualBadge"
                        visible: treeRow.cutPending
                        text: qsTr("Cut", "state")
                        textFormat: Text.PlainText
                        color: Theme.mOnSurfaceVariant
                        font.pixelSize: Theme.fontSmall
                    }
                    Label {
                        visible: treeRow.modelData.empty
                        text: qsTr("Empty")
                        color: Theme.mOnSurfaceVariant
                        font.pixelSize: Theme.fontSmall
                    }
                }
                TapHandler {
                    onTapped: {
                        if (point.modifiers & (Qt.AltModifier | Qt.MetaModifier))
                            return;
                        treeView.forceActiveFocus();
                        treeView.choose(treeRow.index, point.modifiers, false);
                    }
                    onDoubleTapped: {
                        if (!(point.modifiers & (Qt.ControlModifier | Qt.ShiftModifier | Qt.AltModifier
                                                 | Qt.MetaModifier))) {
                            treeView.forceActiveFocus();
                            treeView.activateCurrent();
                        }
                    }
                    enabled: treeView.interactionEnabled
                    acceptedButtons: Qt.LeftButton
                }
            }
        }
        TapHandler {
            onTapped: {
                if (point.modifiers & (Qt.AltModifier | Qt.MetaModifier))
                    return;
                const position = treeRow.mapToItem(null, point.position.x, point.position.y);
                treeView.requestContext(treeRow.index, position.x, position.y);
            }
            enabled: treeView.interactionEnabled
            acceptedButtons: Qt.RightButton
        }
        TapHandler {
            onTapped: {
                if (point.modifiers & (Qt.AltModifier | Qt.MetaModifier))
                    return;
                treeView.newTabUriRequested(treeRow.modelData.uri, treeRow.modelData.directory);
            }
            enabled: treeView.interactionEnabled
            acceptedButtons: Qt.MiddleButton
        }
        HoverHandler {
            id: rowHover
        }
    }
    // Keep traversal state private to this loaded view. Each turn opens at
    // most one directory. A pending listing resumes via treeRowsChanged.
    Timer {
        id: walk
        property var plan: null

        function stopPlan() {
            stop();
            plan = null;
        }
        function cancelWalk() {
            const pending = plan?.pending;
            stopPlan();
            if (pending && treeView.rows.some(row => row.uri === pending && row.loading)) {
                // Invalidate the worker epoch before another request can reopen
                // this URI. The reset restores only previously completed branches.
                treeView.directoryModel.treeCollapse(pending);
                treeView.directoryModel.treeReset();
                treeView.refresh();
            }
        }
        function expandAllTree(branch) {
            if (plan || treeView.directoryModel.busy || treeView.directoryModel.refreshing
                    || treeView.directoryModel.sorting || treeView.transientBranches.length)
                return;
            treeView.notice = "";
            plan = {
                root: treeView.directoryModel.location,
                branch: branch,
                pending: "",
                visited: new Set(),
                bytes: 0
            };
            restart();
            treeView.interacted();
        }
        function collapseAllTree() {
            stopPlan();
            const model = treeView.directoryModel;
            const root = model.canonicalLocation(model.location);
            if (!root || model.busy)
                return;
            let index = treeView.indexOfUri(treeView.currentUri);
            while (index > 0 && treeView.rows[index].depth > 0)
                --index;
            const parent = treeView.rows[index]?.uri;
            treeView.notice = "";
            treeView.transientBranches = [];
            treeView.waitingUri = "";
            model.treeCollapse(root);
            if (treeView.rows.some(row => row.loading))
                model.treeReset();
            if (parent) {
                treeView.currentUri = parent;
                model.treeMoveSelectionCursor(parent);
            }
            treeView.refresh();
            if (treeView.currentIndex >= 0)
                treeView.positionViewAtIndex(treeView.currentIndex, ListView.Contain);
            treeView.interacted();
        }
        function limited() {
            stopPlan();
            treeView.notice = qsTranslate("OwnershipDialog",
                                          "The traversal limit was reached. Some items were skipped.");
        }
        function advance() {
            const job = plan;
            const model = treeView.directoryModel;
            if (!job || model.location !== job.root || model.busy || model.refreshing
                    || model.sorting || !treeView.visible || !treeView.interactionEnabled) {
                stopPlan();
                return;
            }
            const rows = treeView.rows;
            if (rows.some(row => row.loading))
                return;
            job.pending = "";
            for (const row of rows) {
                if (!row.directory || row.failed || (job.branch && row.uri !== job.branch &&
                                                     !row.uri.startsWith(job.branch + "/")))
                    continue;
                if (job.visited.has(row.uri))
                    continue;
                // The view store retains 256 URIs and 128 KiB per root. Encoded
                // file URIs are ASCII. Never recurse into an unbounded mount.
                if (rows.length >= 100000 || row.depth >= 64 || job.visited.size >= 256
                        || job.bytes + row.uri.length > 128 * 1024) {
                    limited();
                    return;
                }
                job.visited.add(row.uri);
                job.bytes += row.uri.length;
                if (row.expanded)
                    continue;
                if (model.treeExpand(row.uri)) {
                    job.pending = row.uri;
                    treeView.listingNeeded(row.uri);
                }
                treeView.refresh();
                return;
            }
            stopPlan();
        }
        onTriggered: advance()
        objectName: "treeExpansion"
        interval: 0
    }
    ArrowRepeat {
        id: arrowRepeat
    }
    DragHandler {
        id: treeBand
        property int generation: -1
        property int lastHit: -1
        property point start
        property point end
        function updateRange() {
            if (!active || generation !== treeView.treeProjectionRevision || !treeView.count)
                return;
            const pt = treeView.mapFromItem(null, centroid.scenePosition.x,
                                            centroid.scenePosition.y);
            end = Qt.point(Math.max(0, Math.min(treeView.width, pt.x)), Math.max(0, Math.min(
                                                                                     treeView.height,
                                                                                     pt.y)));
            const y = Math.min(treeView.originY + treeView.contentHeight - 1, treeView.contentY
                               + end.y);
            const hit = treeView.indexAt(treeView.width / 2, y);
            if (hit < 0 || hit === lastHit)
                return;
            lastHit = hit;
            const row = treeView.rows[hit];
            treeView.directoryModel.treeSelectUri(row.uri, 2);
            treeView.currentUri = row.uri;
            treeView.currentIndex = hit;
        }
        onActiveChanged: {
            generation = -1;
            if (!active)
                return;
            start = treeView.mapFromItem(null, centroid.scenePressPosition.x,
                                         centroid.scenePressPosition.y);
            const hit = treeView.indexAt(start.x + treeView.contentX, start.y + treeView.contentY);
            if (hit < 0)
                return;
            generation = treeView.treeProjectionRevision;
            lastHit = hit;
            end = start;
            treeView.forceActiveFocus();
            treeView.directoryModel.treeSelectUri(treeView.rows[hit].uri, 0);
            treeView.currentUri = treeView.rows[hit].uri;
            treeView.currentIndex = hit;
            treeView.interacted();
            updateRange();
        }
        onCentroidChanged: if (centroid.pressedButtons & Qt.LeftButton)
                               updateRange()
        target: null
        enabled: treeView.interactionEnabled && !treeView.directoryModel.busy
        acceptedDevices: PointerDevice.Mouse
        acceptedButtons: Qt.LeftButton
        acceptedModifiers: Qt.NoModifier
    }
    Rectangle {
        objectName: "treeSelectionBand"
        parent: treeView
        visible: treeBand.active && treeBand.generation === treeView.treeProjectionRevision
        x: Math.min(treeBand.start.x, treeBand.end.x)
        y: Math.min(treeBand.start.y, treeBand.end.y)
        width: Math.abs(treeBand.end.x - treeBand.start.x)
        height: Math.abs(treeBand.end.y - treeBand.start.y)
        color: Theme.primaryContainer
        opacity: 0.35
        radius: Theme.radiusSmall
        border.color: Theme.primary
        border.width: 1
        z: 5
    }
    // treeList can reject a request synchronously (for example if another
    // generation still owns the permits). Never restore recursively on failure.
    Timer {
        id: publish
        property bool submitting: false
        onTriggered: treeView.refresh()
        interval: 0
    }
    Connections {
        function onLocationChanged() {
            publish.stop();
            walk.stopPlan();
            treeView.notice = "";
        }
        function onCountChanged() {
            walk.stopPlan();
        }
        function onBusyChanged() {
            if (treeView.directoryModel.busy)
                walk.stopPlan();
        }
        function onRefreshingChanged() {
            if (treeView.directoryModel.refreshing)
                walk.stopPlan();
        }
        function onTreeRowsChanged() {
            if (publish.submitting)
                publish.restart();
            else
                treeView.refresh();
        }
        function onSelectionLeadUriChanged() {
            const lead = treeView.directoryModel.treeSelectionLeadUri();
            if (treeView.indexOfUri(lead) >= 0) {
                treeView.currentUri = lead;
                treeView.currentIndex = treeView.indexOfUri(lead);
            }
        }
        target: treeView.directoryModel
    }
}
