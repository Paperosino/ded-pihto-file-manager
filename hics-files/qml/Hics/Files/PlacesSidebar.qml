pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Window
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

// M3 standard/modal navigation drawer, composed from HICS destination buttons.
// A single shared PlacesModel owns IO. This view reconciles ids rather than reset,
// preserving scrolling, selection and an open editor across external file updates.
Rectangle {
    id: sidebar
    required property var places
    property int presentation: -1
    property var sectionChoices: ({})
    onPresentationChanged: {
        sectionChoices = {};
        Qt.callLater(reconcile);
    }
    property string currentUri: ""
    property string currentLocation: ""
    property Item returnFocusItem
    property string filterText: ""
    property var filterAnchor: null
    property string rankedQuery: ""
    property var searchDetails: new Map()
    property string pendingPin: ""
    property string revealId: ""
    property point serverPoint: Qt.point(-1, -1)
    property string serverOffer: ""
    readonly property string draggedFolder: serverOffer || (sidebar.Window.window?.draggedFolderUri ?? "")
    // A snapshot belongs to the attempt that existed when its IO began.
    property var pendingBound: null
    property var unavailableAttempt: null
    property var refreshingAttempt: null
    property var retryAttempt: null
    property var sourceRows: []
    property var bookmarkGroups: new Map()
    readonly property bool singleRecent: !filterText.trim().length && !collapsed("recent")
                                         && !bookmarkGroups.has("recent")
    property var contextRow: null
    // Drawer must not steal the initiating press before DragHandler activates.
    property Item pressedBookmark: null
    readonly property bool bookmarkPointerDown: pressedBookmark !== null
    readonly property bool reorderActive: draggedId.length > 0
    property int reorderGeneration: 0
    property string draggedId: ""
    property Item pinHover: null
    property string draggedGroup: ""
    property int draggedIndex: -1
    property string draggedLabel: ""
    property string dropLabel: ""
    property string dropId: ""
    property Item dragPosition: null
    property string expandedTag: ""
    property var tagData: ({})
    readonly property ListView navigationItem: destinations
    readonly property bool editorOpen: editor.visible
    readonly property bool menuOpen: placeMenu.visible
    readonly property bool searchComposing: search.inputMethodComposing
    signal revealRequested
    signal storageRequested
    signal recentRequested
    signal trashRequested
    signal tagHit(var hit)
    signal navigateRequested(string uri)
    signal newTabRequested(string uri)
    function cancelPaste() {
        if (placeSearchPaste)
            placeSearchPaste.invalidateScope();
    }
    function reorderReason(row, delta) {
        if (!row?.bookmarkId || places.busy)
            return qsTr("Bookmark unavailable")
        if (filterText.trim().length)
            return qsTr("Clear the filter to reorder bookmarks")
        const members = bookmarkGroups.get(row.group) || [];
        if (members[row.bookmarkIndex]?.bookmarkId !== row.bookmarkId)
            return qsTr("Bookmark unavailable")
        if (members.length < 2)
            return qsTr("Only bookmark in this group")
        if (row.bookmarkIndex + delta < 0)
            return qsTr("First bookmark in this group")
        if (row.bookmarkIndex + delta >= members.length)
            return qsTr("Last bookmark in this group")
        return ""
    }
    function moveWithinGroup(row, delta) {
        if (delta && !reorderReason(row, delta))
            places.moveBookmark(row.bookmarkId, delta);
    }
    function cancelReorder() {
        ++reorderGeneration;
        draggedId = "";
        const point = dragPosition;
        dragPosition = null;
        if (point)
            point.Drag.cancel();
        dropLabel = "";
        dropId = "";
    }
    function readTags() {
        tagData = places.tagSnapshot.length ? JSON.parse(places.tagSnapshot) : ({});
        reconcile();
    }
    function appendTags(desired, query) {
        function add(id, kind, label, icon, key, tone) {
            desired.push({
                             id: id,
                             label: label,
                             group: "tags",
                             kind: kind,
                             uri: "",
                             icon: icon,
                             available: true,
                             badge: tone || "",
                             bookmarkId: "",
                             bookmarkIndex: -1,
                             tagKey: key
                         });
        }
        if (!query.length)
            add("section/tags", "section", qsTr("Folder tags"), "", "");
        if (collapsed("tags"))
            return;
        const local = !tagData.unsupported;
        const data = tagData;
        const current = data.root === currentUri;
        if (!local || data.failed || !current || !data.tags?.length || data.partial) {
            const status = !local ? qsTr("Local folders only") : data.failed ? qsTr(
                                                                                   "Cannot read tags. Retry") :
                                                                               !current ? qsTr(
                                                                                              "Reading tags…") :
                                                                                          data.partial
                                                                                          ? qsTr("Some entries were skipped. Refresh") :
                                                                                            qsTr("No tags in this folder");
            if (!query.length)
                add("tags/status", "tagStatus", status, "info", "");
        }
        if (!current)
            return;
        for (const tag of data.tags) {
            if (query && !tag.name.toLocaleLowerCase().includes(query))
                continue;
            //: %1 is the tag name, %2 is the number of matching entries.
            add("tag/" + tag.key, "tag", qsTr("%1 (%2)").arg(tag.name).arg(tag.members.length),
                expandedTag === tag.key ? "expand_more" : (sidebar.LayoutMirroring.enabled
                                                           ? "chevron_left" : "chevron_right"),
                tag.key, tag.color);
            if (expandedTag !== tag.key)
                continue;
            for (const id of tag.members) {
                const file = data.files[id];
                add("tagHit/" + id, "tagHit", file.label, file.directory ? "folder" : "description", String(
                        id));
            }
        }
    }
    function focusSidebar() {
        if (destinations.currentIndex < 0 && rows.count)
            destinations.currentIndex = 0;
        destinations.forceActiveFocus(Qt.ShortcutFocusReason);
    }
    function labelFor(row) {
        if (row.bookmarkId.length)
            return row.label;
        if (row.id === "home")
            return qsTr("Home");
        if (row.id === "root")
            return qsTr("File system");
        return row.label;
    }
    function iconFor(row) {
        // Stored freedesktop icon names are data, never passed as font ligatures.
        if (row.bookmarkId.length && row.uri.startsWith("search:///.hics-saved/"))
            return "search";
        if (row.bookmarkId.length && places.remoteFavorite(row.uri).length)
            return "storage";
        if (row.bookmarkId.length)
            return "folder";
        return row.icon;
    }
    function sectionBit(group) {
        if (group === "devices")
            return 16;
        return group === "tags" ? 8 : group === "places" ? 1 : group.startsWith("bookmarks") ? 2 : 4;
    }
    function collapsed(group) {
        if (presentation >= 0 && !filterText.trim().length) {
            if (sectionChoices[group] !== undefined)
                return sectionChoices[group];
            return presentation === 0 && (group === "devices" || group === "tags");
        }
        if (group.startsWith("bookmarks/"))
            return !filterText.trim().length && places.collapsedBookmarkGroups.includes(group);
        if (group === "tags")
            return !(places.collapsed & 8);
        return !filterText.trim().length && (places.collapsed & sectionBit(group)) !== 0;
    }
    function toggle(group) {
        if (filterText.trim().length || reorderActive || places.busy)
            return;
        if (presentation >= 0) {
            sectionChoices = Object.assign({}, sectionChoices, {[group]: !collapsed(group)});
            reconcile();
            return;
        }
        if (group.startsWith("bookmarks/")) {
            const hidden = places.collapsedBookmarkGroups;
            places.collapsedBookmarkGroups = hidden.includes(group) ? hidden.filter(key => key !== group) : hidden.concat(group);
            return;
        }
        places.toggleSection(sectionBit(group));
    }
    function positionOf(id) {
        for (let i = 0; i < rows.count; ++i)
            if (rows.get(i).id === id)
                return i;
        return -1;
    }
    function rememberFilterPosition() {
        destinations.cancelFlick();
        let top = null;
        for (const child of destinations.contentItem.children) {
            if (child.index === undefined || child.index < 0 || child.index >= rows.count
                    || !child.visible || child.y + child.height <= destinations.contentY
                    || child.y >= destinations.contentY + destinations.height)
                continue;
            if (!top || child.y < top.y)
                top = child;
        }
        filterAnchor = {
            id: top ? rows.get(top.index).id : "",
            offset: top ? top.y - destinations.contentY : 0,
            current: currentRow()?.id || "",
            scroll: destinations.contentY - destinations.originY
        };
    }
    function restoreFilterPosition(saved) {
        const current = positionOf(saved.current);
        destinations.currentIndex = current;
        destinations.forceLayout();
        const index = positionOf(saved.id);
        if (index >= 0) {
            destinations.positionViewAtIndex(index, ListView.Beginning);
            destinations.forceLayout();
        }
        const item = index >= 0 ? destinations.itemAtIndex(index) : null;
        const y = item ? item.y - saved.offset : destinations.originY + saved.scroll;
        const bottom = destinations.originY + Math.max(0, destinations.contentHeight - destinations.height);
        destinations.contentY = Math.max(destinations.originY, Math.min(bottom, y));
    }
    function searchPath(uri) {
        const path = uri.startsWith("file:///") ? uri.slice(7) : uri;
        try {
            return decodeURI(path);
        } catch (error) {
            return path;
        }
    }
    function rankMatches(items, query) {
        const details = new Map();
        const buckets = [[], [], [], [], []];
        const names = new Map();
        for (const row of items) {
            const name = labelFor(row).toLocaleLowerCase();
            const rank = !row.uri ? 4 : name === query ? 0 : name.startsWith(query)
                      ? 1 : name.includes(query) ? 2 : 3;
            buckets[rank].push(row);
            if (row.uri)
                names.set(name, (names.get(name) || 0) + 1);
        }
        let index = 0;
        for (const bucket of buckets) {
            for (const row of bucket) {
                let detail = "";
                if (!row.uri)
                    detail = qsTr("Action");
                else if (bucket === buckets[3] || names.get(labelFor(row).toLocaleLowerCase()) > 1) {
                    const path = searchPath(row.uri);
                    const end = path.lastIndexOf("/");
                    detail = Format.displayPath(bucket === buckets[3] || (path.includes("://") && end <= path.indexOf("://") + 2)
                                                ? path : path.slice(0, end) || "/");
                }
                details.set(row.id, detail);
                items[index++] = row;
            }
        }
        searchDetails = details;
    }
    function stepMatch(event, delta) {
        event.accepted = !search.inputMethodComposing && !!rankedQuery && rows.count > 0;
        if (event.accepted) {
            destinations.currentIndex = Math.max(0, Math.min(rows.count - 1, destinations.currentIndex + delta));
            destinations.positionViewAtIndex(destinations.currentIndex, ListView.Contain);
        }
    }
    function reconcile() {
        const focusedId = destinations.currentIndex >= 0 && destinations.currentIndex < rows.count
              ? rows.get(destinations.currentIndex).id : "";
        const y = destinations.contentY;
        const anchor = focusedId.startsWith("section/") ? destinations.currentItem : null;
        const offset = anchor ? anchor.y - y : 0;
        const pinned = anchor && offset >= 0 && offset + anchor.height <= destinations.height;
        const query = filterText.trim().toLocaleLowerCase();
        const desired = [];
        const emptyTargets = [];
        const groups = new Map([["bookmarks", []]]);
        for (const mark of sourceRows.filter(row => row.bookmarkId.length).sort(
                 (a, b) => a.bookmarkIndex - b.bookmarkIndex)) {
            const key = groupFor(mark);
            if (!groups.has(key))
                groups.set(key, []);
            const members = groups.get(key);
            members.push(Object.assign({}, mark, { group: key, bookmarkIndex: members.length }));
        }
        bookmarkGroups = groups;
        function appendGroup(group, title, items) {
            items = items.concat(groups.get(group) || []);
            const hits = items.filter(row => !query.length || labelFor(row).toLocaleLowerCase().includes(
                                                 query) || row.uri.toLocaleLowerCase().includes(query)
                                                 || searchPath(row.uri).toLocaleLowerCase().includes(query));
            if (!hits.length && !(draggedFolder.length && !query.length))
                return;
            if (!query.length)
                (hits.length ? desired : emptyTargets).push({
                                 id: "section/" + group,
                                 group: group,
                                 kind: "section",
                                 label: title,
                                 uri: "",
                                 icon: "",
                                 available: true,
                                 badge: "",
                                 bookmarkId: "",
                                 bookmarkIndex: -1
                             });
            // With no pinned folders the section itself hosts the Recent action.
            if (!collapsed(group) && (query.length || group !== "recent" || hits.length > 1))
                desired.push(...hits);
        }
        const volumes = JSON.parse(places.volumes || "[]");
        const labels = new Map();
        for (const volume of volumes)
            labels.set(volume.label, (labels.get(volume.label) || 0) + 1);
        appendGroup("devices", qsTr("Devices"), volumes.map(volume => ({
            id: "volume/" + volume.id,
            group: "devices",
            kind: "volume",
            label: labels.get(volume.label) > 1 ? volume.label + " · " + Format.displayPath(volume.path)
                                                 : volume.label,
            icon: "storage",
            uri: volume.uri,
            available: true,
            badge: "",
            bookmarkId: "",
            bookmarkIndex: -1
        })));
        appendGroup("recent", qsTr("Recent"), [
                        {
                            id: "recent/action",
                            group: "recent",
                            kind: "recent",
                            label: qsTr("Recent files"),
                            icon: "history",
                            uri: "",
                            available: true,
                            badge: "",
                            bookmarkId: "",
                            bookmarkIndex: -1
                        }
                    ]);
        const locations = sourceRows.filter(row => !row.bookmarkId.length);
        locations.push({
                           id: "trash/action",
                           group: "places",
                           kind: "trash",
                           label: qsTranslate("TrashPanel", "Trash"),
                           icon: "delete",
                           uri: "",
                           available: true,
                           badge: "",
                           bookmarkId: "",
                           bookmarkIndex: -1
                       });
        appendGroup("places", qsTr("Locations"), locations);
        for (const key of groups.keys()) {
            if (key.startsWith("bookmarks/") || key === "bookmarks")
                appendGroup(key, key.slice(10) || qsTr("Bookmarks"), []);
        }
        if (query)
            rankMatches(desired, query);
        else if (searchDetails.size)
            searchDetails = new Map();
        appendTags(desired, query);
        // Temporary empty targets trail the stable rows. Never move a target
        // under the cursor just because a folder entered the window.
        desired.push(...emptyTargets);
        // Remove a collapsed run in place. Moving the surviving suffix first
        // would displace every delegate below the section.
        const wanted = new Set(desired.map(row => row.id));
        const retained = new Set();
        for (let end = rows.count; end > 0;) {
            let start = end;
            while (start > 0 && !wanted.has(rows.get(start - 1).id))
                --start;
            if (start < end)
                rows.remove(start, end - start);
            if (start > 0)
                retained.add(rows.get(start - 1).id);
            end = start - 1;
        }
        for (let i = 0; i < desired.length;) {
            const next = desired[i];
            if (!retained.has(next.id)) {
                let end = i + 1;
                while (end < desired.length && !retained.has(desired[end].id))
                    ++end;
                rows.insert(i, desired.slice(i, end));
                i = end;
                continue;
            }
            if (rows.get(i).id !== next.id)
                rows.move(positionOf(next.id), i, 1);
            const current = rows.get(i);
            for (const role of Object.keys(next)) {
                if (current[role] !== next[role])
                    rows.setProperty(i, role, next[role]);
            }
            ++i;
        }
        let focused = -1;
        for (let i = 0; i < rows.count; ++i)
            if (rows.get(i).id === focusedId)
                focused = i;
        const changed = query !== rankedQuery;
        rankedQuery = query;
        if (query && (changed || focused < 0)) {
            destinations.currentIndex = rows.count ? 0 : -1;
            destinations.positionViewAtBeginning();
            return;
        }
        destinations.currentIndex = focused >= 0 ? focused : Math.min(destinations.currentIndex, rows.count
                                                                      - 1);
        if (pinned && focused >= 0)
            destinations.forceLayout();
        const target = pinned && focused >= 0 && destinations.currentItem
                     ? destinations.currentItem.y - offset : y;
        const bottom = destinations.originY + Math.max(0, destinations.contentHeight - destinations.height);
        destinations.contentY = Math.max(destinations.originY, Math.min(target, bottom));
    }
    function updateRows() {
        const focusedId = destinations.currentIndex >= 0 && destinations.currentIndex < rows.count
              ? rows.get(destinations.currentIndex).id : "";
        sourceRows = places.entries.length ? JSON.parse(places.entries) : [];
        reconcile();
        if (focusedId.length && positionOf(focusedId) < 0) {
            // The model update can precede the end of the menu exit transition.
            if (placeMenu.visible)
                placeMenu.restoreAfterRemoval = true;
            else
                Qt.callLater(sidebar.restoreListFocus);
        }
    }
    function restoreListFocus() {
        // REQ-A11Y-017: activeFocusItem is an Item, never the Window itself.
        // Leave focus alone if the user has already moved to another control.
        if (!sidebar.visible || !sidebar.enabled || placeMenu.visible || !sidebar.Window.window)
            return;
        const active = sidebar.Window.window.activeFocusItem;
        if (!active || active === sidebar || active === sidebar.Window.contentItem || active
                === sidebar.ApplicationWindow.contentItem)
            destinations.forceActiveFocus();
    }
    function serverGroupAt(point) {
        if (!serverOffer || !visible || !enabled || places.busy)
            return "";
        const local = destinations.mapFromItem(null, point.x, point.y);
        if (!destinations.contains(local))
            return "";
        if (blankPin.enabled && local.y >= blankPin.y)
            return blankPin.pinGroup;
        const index = destinations.indexAt(local.x + destinations.contentX,
                                           local.y + destinations.contentY);
        const row = destinations.itemAtIndex(index);
        return row?.pinTarget?.enabled && row.pinTarget.contains(
                   row.pinTarget.mapFromItem(null, point.x, point.y)) ? row.model.group : "";
    }
    function groupFor(row) {
        const section = row?.section || "";
        if (section.startsWith(String.fromCharCode(31)))
            return section.slice(1);
        return section.length ? "bookmarks/" + section : "bookmarks";
    }
    function addCurrent(uri, group = "") {
        if (places.busy || !uri.length)
            return;
        editor.returnFocusItem = destinations;
        const row = sourceRows.find(item => item.uri === uri && item.bookmarkId
                                    && (!group || groupFor(item) === group));
        if (row) {
            editor.showFor(row.uri, row.label, row.bookmarkId);
            return;
        }
        if (group.length) {
            const title = places.bookmarkTitle(uri);
            if (title.length) {
                const section = group.startsWith("bookmarks") ? group.slice(10) : String.fromCharCode(31) + group;
                editor.showFor(uri, title, "", false, section);
            }
            return;
        }
        pendingPin = uri;
        places.pinFavorite(uri);
        if (!places.busy)
            pendingPin = "";
    }
    function finishPin() {
        const uri = pendingPin;
        pendingPin = "";
        const row = sourceRows.find(item => item.uri === uri && item.bookmarkId);
        if (row)
            editor.showFor(uri, row.label, row.bookmarkId, !places.error.length);
        else if (places.error.length)
            editor.showFor(uri, places.bookmarkTitle(uri), "");
    }
    function revealBookmark() {
        const index = positionOf(revealId);
        if (index < 0)
            return;
        revealId = "";
        destinations.currentIndex = index;
        destinations.positionViewAtIndex(index, ListView.Contain);
        destinations.forceActiveFocus();
    }
    function rename(row) {
        if (row && row.bookmarkId.length) {
            editor.returnFocusItem = destinations;
            editor.showFor(row.uri, row.label, row.bookmarkId);
        }
    }
    function canOpenInNewTab(row) {
        return !!row && row.uri.length > 0 && row.available && !sidebar.places.busy &&
                !sidebar.reorderActive;
    }
    function finishPlaceRefresh(attempt) {
        if (!attempt || attempt !== unavailableAttempt)
            return;
        const row = sourceRows.find(item => item.id === attempt.id && item.uri === attempt.uri
                                    && item.bookmarkId === attempt.bookmarkId);
        if (!row || row.available) {
            unavailableAttempt = null;
            if (row && attempt === retryAttempt && visible)
                navigateRequested(row.uri);
        }
    }
    function checkBound(row, tab) {
        const mark = repair.entry(row);
        if (!mark?.volumeBound)
            return false;
        if (!places.busy) {
            pendingBound = {id: mark.bookmarkId, stored: mark.storedUri, tab: tab};
            places.refresh();
        }
        return true;
    }
    function openTab(row) {
        if (canOpenInNewTab(row) && !checkBound(row, true))
            newTabRequested(row.uri);
    }
    function choose(row, confirmed = false) {
        pendingBound = null;
        if (!row)
            return;
        if (row.kind === "tagStatus") {
            places.refreshTags();
            return;
        }
        if (row.kind === "tag") {
            expandedTag = expandedTag === row.tagKey ? "" : row.tagKey;
            reconcile();
            return;
        }
        if (row.kind === "tagHit") {
            const file = tagData.files?.[Number(row.tagKey)];
            if (file && tagData.root === currentUri)
                tagHit({
                           parentUri: currentUri,
                           uri: file.uri,
                           identity: file.identity
                       });
            return;
        }
        if (row.kind === "section") {
            toggle(row.group);
            return;
        }
        if (row.kind === "trash") {
            trashRequested();
            return;
        }
        if (row.kind === "recent") {
            recentRequested();
            return;
        }
        if (row.available && !confirmed && checkBound(row, false))
            return;
        if (row.available) {
            const uri = row.uri;
            unavailableAttempt = null;
            if (rankedQuery && uri) {
                const group = row.group;
                const id = row.id;
                filterAnchor = null;
                search.clear();
                const targetId = collapsed(group) ? "section/" + group : id;
                const index = positionOf(targetId);
                if (index >= 0) {
                    destinations.currentIndex = index;
                    destinations.forceLayout();
                    destinations.positionViewAtIndex(index, ListView.Contain);
                }
            }
            navigateRequested(uri);
        } else {
            unavailableAttempt = {id: row.id, uri: row.uri, bookmarkId: row.bookmarkId,
                                  label: labelFor(row), backend: row.badge === "backend"};
        }
    }
    function currentRow() {
        return destinations.currentIndex >= 0 && destinations.currentIndex < rows.count ? rows.get(
                                                                                              destinations.currentIndex) :
                                                                                          null;
    }
    onDraggedFolderChanged: Qt.callLater(reconcile)
    onVisibleChanged: if (!visible) {
                          cancelReorder();
                          cancelPaste();
                      }
    onEnabledChanged: if (!enabled) {
                          cancelReorder();
                          cancelPaste();
                      }
    Component.onDestruction: cancelReorder()
    onCurrentUriChanged: {
        expandedTag = "";
        pendingBound = null;
        unavailableAttempt = null;
    }
    onFilterTextChanged: {
        cancelReorder();
        if (filterText.trim().length && !rankedQuery)
            rememberFilterPosition();
        reconcile();
        if (!rankedQuery && filterAnchor) {
            const saved = filterAnchor;
            filterAnchor = null;
            restoreFilterPosition(saved);
        }
    }
    Component.onCompleted: {
        updateRows();
        readTags();
    }
    objectName: "placesSidebar"
    color: Theme.surfaceContainerLow
    implicitWidth: Theme.space2XL * 8
    Accessible.role: Accessible.Pane
    Accessible.name: qsTr("Places")
    // REQ-UX-023: the place search field uses the product-owned bounded async
    // clipboard policy.
    // Only the internal single-directory offer may pin. Never grant Move.
    component PinZone: DropArea {
        id: pinDrop
        required property string pinGroup
        required property real rowY
        readonly property bool hovering: {
            const scroll = destinations.contentY;
            const top = rowY;
            return containsDrag || (enabled && !!sidebar.serverOffer && contains(
                mapFromItem(null, sidebar.serverPoint.x, sidebar.serverPoint.y)));
        }
        onContainsDragChanged: {
            if (containsDrag)
                sidebar.pinHover = pinDrop;
            else if (sidebar.pinHover === pinDrop)
                sidebar.pinHover = null;
        }
        onEntered: drag => {
            drag.accepted = !!(drag.supportedActions & Qt.CopyAction)
                            && !!sidebar.places.bookmarkTitle(sidebar.draggedFolder).length;
        }
        onDropped: drop => {
            const uri = sidebar.draggedFolder;
            if (!uri.length || !(drop.supportedActions & Qt.CopyAction))
                return;
            drop.accept(Qt.CopyAction);
            sidebar.addCurrent(uri, pinGroup);
        }
        Rectangle {
            anchors.bottom: parent.bottom
            anchors.horizontalCenter: parent.horizontalCenter
            width: parent.width - Theme.spaceS
            height: Theme.scaled(3)
            visible: pinDrop.enabled && pinDrop.hovering
            color: Theme.primary
            radius: height / 2
        }
        Rectangle {
            readonly property point pos: {
                const scroll = destinations.contentY;
                return visible && parent ? pinDrop.mapToItem(parent, 0, pinDrop.height)
                                         : Qt.point(0, 0);
            }
            objectName: "pinDropHint"
            parent: pinDrop.Overlay.overlay
            visible: pinDrop.hovering && pinDrop.enabled
            z: 100
            x: pos.x + pinDrop.width + Theme.spaceS + width <= (parent?.width || 0)
               ? pos.x + pinDrop.width + Theme.spaceS : Math.max(0, pos.x - width - Theme.spaceS)
            y: Math.max(0, Math.min(pos.y - height / 2, (parent?.height || 0) - height))
            width: Math.min(parent?.width || 0, pinText.implicitWidth + Theme.spaceXL)
            height: pinText.height + Theme.spaceM
            radius: Theme.radiusSmall
            color: Theme.primaryContainer
            Label {
                id: pinText
                anchors.centerIn: parent
                width: parent.width - Theme.spaceXL
                text: qsTranslate("BookmarkEditor", "Add bookmark")
                color: Theme.onPrimaryContainer
                wrapMode: Text.Wrap
            }
        }
    }
    FilenamePastePolicy {
        id: placeSearchPaste
        target: search
        plainText: true
    }
    Connections {
        function onActiveChanged() {
            if (!sidebar.Window.window.active)
                sidebar.cancelReorder();
        }
        target: sidebar.Window.window
    }
    Connections {
        function onTagSnapshotChanged() {
            sidebar.readTags();
        }
        function onCollapsedBookmarkGroupsChanged() {
            sidebar.cancelReorder();
            sidebar.reconcile();
        }
        function onCollapsedChanged() {
            sidebar.cancelReorder();
            sidebar.reconcile();
        }
        function onVolumesChanged() {
            sidebar.cancelReorder();
            sidebar.reconcile();
        }
        function onEntriesChanged() {
            sidebar.cancelReorder();
            sidebar.updateRows();
        }
        function onBookmarkEditCancelled() {
            sidebar.pendingPin = "";
        }
        function onBusyChanged() {
            if (sidebar.places.busy) {
                sidebar.refreshingAttempt = sidebar.unavailableAttempt;
                sidebar.cancelReorder();
                return;
            }
            const request = sidebar.pendingBound;
            sidebar.pendingBound = null;
            sidebar.finishPlaceRefresh(sidebar.refreshingAttempt);
            if (request && sidebar.visible && !sidebar.places.error.length) {
                const mark = sidebar.sourceRows.find(row => row.bookmarkId === request.id
                                                    && row.volumeBound && row.storedUri === request.stored);
                if (mark?.available && request.tab)
                    sidebar.newTabRequested(mark.uri);
                else if (mark)
                    sidebar.choose(mark, true);
            }
            sidebar.refreshingAttempt = null;
            sidebar.retryAttempt = null;
            if (sidebar.pendingPin.length)
                sidebar.finishPin();
            else if (sidebar.revealId.length)
                Qt.callLater(sidebar.revealBookmark);
        }
        target: sidebar.places
    }
    ListModel {
        id: rows
        dynamicRoles: true
    }
    Dialog {
        id: repair
        property var original: null
        property string proposed: ""
        property bool waiting: false
        property bool failed: false
        function entry(row) {
            if (!row?.bookmarkId)
                return null;
            return sidebar.sourceRows.find(item => item.bookmarkId === row.bookmarkId
                                           && (item.storedUri || item.uri).startsWith("file:///"));
        }
        function showFor(row) {
            original = entry(row);
            if (!original)
                return;
            proposed = sidebar.currentUri;
            failed = false;
            open();
        }
        function applyTarget(bind) {
            waiting = true;
            failed = false;
            sidebar.places.retargetBookmark(original.bookmarkId, original.storedUri || original.uri,
                                            proposed, bind);
            finish();
        }
        function finish() {
            if (!waiting || sidebar.places.busy)
                return;
            waiting = false;
            failed = sidebar.places.error.length > 0;
            if (!failed)
                close();
        }
        onOpened: dismissRepair.forceActiveFocus()
        closePolicy: waiting ? Popup.NoAutoClose : Popup.CloseOnEscape | Popup.CloseOnPressOutside
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(Theme.space2XL * 19, (parent?.width || 0) - Theme.spaceL)
        padding: Theme.spaceL
        modal: true
        focus: true
        background: Rectangle {
            color: Theme.surfaceContainerHigh
            radius: Theme.radiusLarge
            border.color: Theme.outline
            border.width: 1
        }
        contentItem: ColumnLayout {
            Label {
                Layout.fillWidth: true
                color: Theme.onSurface
                textFormat: Text.PlainText
                //: %1 is the user-defined bookmark name.
                text: qsTr("Change folder for %1").arg(repair.original?.label || "")
                font.bold: true
                elide: Text.ElideMiddle
            }
            Label {
                Layout.fillWidth: true
                color: Theme.onSurface
                wrapMode: Text.Wrap
                text: qsTr("To choose another folder, open it first and then change the bookmark. Binding requires a unique volume UUID.")
            }
            Label {
                Layout.fillWidth: true
                color: Theme.onSurface
                textFormat: Text.PlainText
                text: repair.proposed
                wrapMode: Text.WrapAnywhere
                maximumLineCount: 3
                elide: Text.ElideRight
            }
            Label {
                Layout.fillWidth: true
                objectName: "repairError"
                visible: repair.failed
                color: Theme.error
                text: qsTr("Cannot update the bookmark. Check the folder, volume UUID and duplicate bookmarks.")
                wrapMode: Text.Wrap
                Accessible.role: Accessible.AlertMessage
            }
            Flow {
                Layout.fillWidth: true
                enabled: !sidebar.places.busy
                ToolbarButton {
                    onClicked: repair.applyTarget(false)
                    objectName: "repairPath"
                    visible: !repair.original?.volumeBound
                    enabled: repair.proposed.startsWith("file:///")
                    text: qsTr("Use current folder")
                }
                ToolbarButton {
                    onClicked: repair.applyTarget(true)
                    objectName: "repairVolume"
                    enabled: repair.proposed.startsWith("file:///")
                    text: qsTr("Bind to volume")
                }
                ToolbarButton {
                    id: dismissRepair
                    onClicked: repair.close()
                    text: qsTr("Cancel")
                }
            }
        }
        Connections {
            function onBusyChanged() { repair.finish(); }
            target: sidebar.places
        }
    }
    Dialog {
        id: transfer
        property bool waiting: false
        property string transferStatus: ""
        function start(exporting) {
            transferStatus = "";
            waiting = true;
            sidebar.places.transferGroups(exporting);
            if (!sidebar.places.busy)
                finish();
        }
        function finish() {
            if (!waiting || sidebar.places.busy)
                return;
            waiting = false;
            transferStatus = sidebar.places.error.length ? qsTr("Check the file, duplicate addresses and available space.") : qsTr("Transfer complete");
        }
        onOpened: {
            transferStatus = "";
            fileDetails.checked = false;
            dismissTransfer.forceActiveFocus();
        }
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(Theme.space2XL * 19, (parent?.width || 0) - Theme.spaceL)
        padding: Theme.spaceL
        modal: true
        focus: true
        background: Rectangle {
            color: Theme.surfaceContainerHigh
            radius: Theme.radiusLarge
            border.color: Theme.outline
            border.width: 1
        }
        contentItem: ColumnLayout {
            Label {
                Layout.fillWidth: true
                color: Theme.onSurface
                text: qsTr("Transfer bookmark groups")
                font.bold: true
                wrapMode: Text.Wrap
            }
            Label {
                Layout.fillWidth: true
                color: Theme.onSurface
                wrapMode: Text.Wrap
                text: qsTr("Export creates bookmark-groups.toml in the hics-fm configuration folder. Import adds groups in order. A duplicate address in the same group cancels the entire import.")
            }
            ToolbarButton {
                id: fileDetails
                objectName: "transferDetails"
                checkable: true
                symbol: checked ? "expand_less" : "expand_more"
                text: qsTr("File details")
            }
            Label {
                Layout.fillWidth: true
                visible: fileDetails.checked
                color: Theme.mOnSurfaceVariant
                wrapMode: Text.Wrap
                text: qsTr("Use bookmark-groups.toml beside bookmarks.toml in the hics-fm configuration folder. Export creates a new file. Import appends bookmarks in order. Duplicate addresses in the same group cancel the import. Searches refer to IDs in searches.toml.")
            }
            Label {
                Layout.fillWidth: true
                objectName: "transferResult"
                text: transfer.transferStatus
                visible: text.length > 0
                color: Theme.onSurface
                wrapMode: Text.Wrap
            }
            Flow {
                Layout.fillWidth: true
                enabled: !sidebar.places.busy
                ToolbarButton {
                    onClicked: transfer.start(true)
                    objectName: "exportGroups"
                    tonal: true
                    text: qsTr("Export groups")
                }
                ToolbarButton {
                    onClicked: transfer.start(false)
                    objectName: "importGroups"
                    tonal: true
                    text: qsTr("Import groups")
                }
                ToolbarButton {
                    id: dismissTransfer
                    onClicked: transfer.close()
                    text: qsTr("Close")
                }
            }
        }
        Connections {
            function onBusyChanged() { transfer.finish(); }
            target: sidebar.places
        }
    }
    Dialog {
        id: importReview
        property bool requested: false
        property var plan: ({})
        readonly property bool changes: !!plan.counts && !plan.counts.startsWith("0,")
        onOpened: cancelImport.forceActiveFocus()
        onClosed: plan = ({})
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(Theme.space2XL * 23, (parent?.width || 0) - Theme.spaceL)
        height: Math.min(Theme.space2XL * 18, (parent?.height || 0) - Theme.spaceL)
        padding: Theme.spaceL
        modal: true
        background: Rectangle {
            color: Theme.surfaceContainerHigh
            radius: Theme.radiusLarge
            border.color: Theme.outline
            border.width: 1
        }
        contentItem: ColumnLayout {
            Label {
                Layout.fillWidth: true
                text: qsTr("Bookmark preview")
                color: Theme.mOnSurface
                font.bold: true
                wrapMode: Text.Wrap
            }
            Label {
                objectName: "importSummary"
                Layout.fillWidth: true
                text: {
                    const counts = (importReview.plan.counts || "0,0,0").split(",");
                    const sources = importReview.plan.sources?.join(" + ") || qsTr("No sources found");
                    //: %1 new, %2 duplicate, %3 rejected bookmark count in preview.
                    const summary = qsTr("New: %1 · Duplicates: %2 · Skipped: %3").arg(counts[0]).arg(counts[1]).arg(counts[2]);
                    return [sources, summary].join(" · ");
                }
                color: Theme.mOnSurfaceVariant
                wrapMode: Text.Wrap
            }
            ListView {
                id: reviewList
                objectName: "importRows"
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                model: importReview.plan.items || []
                ScrollBar.vertical: ScrollBar {}
                delegate: Label {
                    required property var modelData
                    required property int index
                    width: reviewList.width - Theme.spaceM
                    padding: Theme.spaceS
                    color: Theme.mOnSurface
                    textFormat: Text.PlainText
                    wrapMode: Text.Wrap
                    //: %1 ordinal of a rejected source entry.
                    text: modelData.source + " · " + (modelData.kind === "skip"
                          ? qsTr("Skipped entry %1").arg(index + 1)
                          : (modelData.kind === "new" ? qsTr("New bookmark") : qsTr("Duplicate"))
                          + " · " + modelData.label + "\n" + modelData.uri)
                }
            }
            RowLayout {
                Layout.fillWidth: true
                ToolbarButton {
                    id: cancelImport
                    onClicked: importReview.close()
                    objectName: "cancelBookmarkImport"
                    text: importReview.changes ? qsTr("Cancel") : qsTr("Close")
                    symbol: "close"
                    compact: importReview.width < 400
                }
                Item { Layout.fillWidth: true }
                ToolbarButton {
                    onClicked: {
                        importReview.close();
                        sidebar.places.confirmImport();
                    }
                    objectName: "confirmBookmarkImport"
                    visible: importReview.changes
                    enabled: visible && !sidebar.places.busy
                    text: qsTr("Import")
                    symbol: "download"
                    compact: importReview.width < 400
                }
            }
        }
        Connections {
            function onBusyChanged() {
                if (!importReview.requested || sidebar.places.busy)
                    return;
                importReview.requested = false;
                if (sidebar.visible && sidebar.places.importPreview) {
                    importReview.plan = JSON.parse(sidebar.places.importPreview);
                    reviewList.positionViewAtBeginning();
                    importReview.open();
                }
            }
            target: sidebar.places
        }
    }
    BookmarkEditor {
        id: editor
        onReveal: id => {
            sidebar.revealRequested();
            search.clear();
            sidebar.revealId = id;
            const group = sidebar.groupFor(sidebar.sourceRows.find(row => row.id === id));
            if (sidebar.collapsed(group))
                sidebar.toggle(group);
            else
                Qt.callLater(sidebar.revealBookmark);
        }
        places: sidebar.places
    }
    HicsMenu {
        id: placeMenu
        readonly property bool bookmark: !!sidebar.contextRow?.bookmarkId
        property bool restoreAfterRemoval: false
        onClosed: {
            if (restoreAfterRemoval) {
                restoreAfterRemoval = false;
                Qt.callLater(sidebar.restoreListFocus);
            }
        }
        objectName: "placeMenu"
        exitFocusTarget: destinations
        HicsMenuItem {
            onTriggered: sidebar.choose(sidebar.contextRow)
            text: qsTr("Open", "verb")
            symbol: "folder_open"
            enabled: sidebar.contextRow !== null && sidebar.contextRow.available
        }
        HicsMenuItem {
            onTriggered: destinations.copyPlace(sidebar.contextRow)
            text: qsTranslate("HicsFileManager", "Copy")
            symbol: "content_copy"
            enabled: destinations.exportable(sidebar.contextRow) && !sidebar.places.busy
        }
        HicsMenuItem {
            onTriggered: destinations.pastePlace(sidebar.contextRow)
            text: qsTranslate("FileView", "Paste into folder")
            symbol: "content_paste"
            enabled: destinations.canPastePlace(sidebar.contextRow)
        }
        HicsMenuItem {
            onTriggered: {
                const row = sidebar.contextRow;
                editor.returnFocusItem = destinations;
                editor.showFor(row.uri, row.label, "");
            }
            objectName: "bookmarkSavedSearch"
            text: qsTranslate("BookmarkEditor", "Add bookmark")
            symbol: "bookmark_add"
            visible: sidebar.contextRow?.kind === "saved"
            height: visible ? implicitHeight : 0
            enabled: visible && !sidebar.places.busy
        }
        HicsMenuItem {
            onTriggered: repair.showFor(sidebar.contextRow)
            text: qsTr("Change folder")
            symbol: "folder_open"
            visible: !!repair.entry(sidebar.contextRow)
            height: visible ? implicitHeight : 0
            enabled: visible && !sidebar.places.busy
        }
        HicsMenuItem {
            onTriggered: sidebar.rename(sidebar.contextRow)
            visible: placeMenu.bookmark
            height: visible ? implicitHeight : 0
            text: qsTr("Rename bookmark")
            symbol: "edit"
            enabled: sidebar.contextRow !== null && sidebar.contextRow.bookmarkId.length > 0 &&
                     !sidebar.places.busy
        }
        HicsMenuItem {
            onTriggered: sidebar.moveWithinGroup(sidebar.contextRow, -1)
            visible: placeMenu.bookmark
            height: visible ? implicitHeight : 0
            objectName: "moveBookmarkUp"
            text: qsTr("Move up")
            symbol: "arrow_upward"
            unavailableReason: sidebar.reorderReason(sidebar.contextRow, -1)
            enabled: !unavailableReason.length
        }
        HicsMenuItem {
            onTriggered: sidebar.moveWithinGroup(sidebar.contextRow, 1)
            visible: placeMenu.bookmark
            height: visible ? implicitHeight : 0
            objectName: "moveBookmarkDown"
            text: qsTr("Move down")
            symbol: "arrow_downward"
            unavailableReason: sidebar.reorderReason(sidebar.contextRow, 1)
            enabled: !unavailableReason.length
        }
        HicsMenuItem {
            onTriggered: sidebar.places.removeBookmark(sidebar.contextRow.bookmarkId)
            visible: placeMenu.bookmark
            height: visible ? implicitHeight : 0
            objectName: "removeBookmarkAction"
            text: qsTr("Remove bookmark")
            symbol: "bookmark_remove"
            enabled: sidebar.contextRow !== null && sidebar.contextRow.bookmarkId.length > 0 &&
                     !sidebar.places.busy
        }
    }
    Timer {
        onTriggered: {
            const point = sidebar.serverOffer ? destinations.mapFromItem(null, sidebar.serverPoint.x,
                                                                           sidebar.serverPoint.y)
                        : sidebar.dragPosition && sidebar.draggedId.length
                        ? sidebar.dragPosition.mapToItem(destinations, 0, 0)
                        : sidebar.pinHover?.mapToItem(destinations, 0, sidebar.pinHover.drag.y);
            if (!point || (sidebar.serverOffer && !destinations.contains(point)))
                return;
            const edge = Theme.space2XL;
            const delta = point.y < edge ? -Theme.spaceM : point.y > destinations.height - edge
                                           ? Theme.spaceM : 0;
            if (delta)
                destinations.contentY = Math.max(destinations.originY, Math.min(
                                                     destinations.contentY + delta,
                                                     destinations.originY + Math.max(0,
                                                                                     destinations.contentHeight
                                                                                     - destinations.height)));
        }
        interval: 40
        repeat: true
        running: (sidebar.draggedId.length > 0 && sidebar.dragPosition !== null)
                 || !!sidebar.serverOffer || (sidebar.draggedFolder.length > 0 && !!sidebar.pinHover)
    }
    ColumnLayout {
        anchors.fill: parent
        anchors.margins: Theme.spaceS
        spacing: Theme.spaceS
        // A pending section write must not push the list away from the pointer.
        // Reserve the larger header height in either state, including wrapped translations.
        Item {
            Layout.fillWidth: true
            implicitHeight: Math.max(normalHeader.implicitHeight, progressHeader.implicitHeight)
            RowLayout {
                id: normalHeader
                anchors.fill: parent
                visible: !sidebar.places.busy || editor.visible
                spacing: 0
                Label {
                    Layout.fillWidth: true
                    text: qsTr("Places")
                    color: Theme.mOnSurface
                    font.bold: true
                    elide: Text.ElideRight
                }
                ToolbarButton {
                    onClicked: transfer.open()
                    objectName: "transferGroups"
                    text: qsTr("Transfer bookmark groups")
                    symbol: "swap_horiz"
                    compact: true
                    enabled: sidebar.places.ready && !sidebar.places.busy
                }
                ToolbarButton {
                    onClicked: {
                        importReview.requested = true;
                        sidebar.places.importBookmarks();
                    }
                    objectName: "importBookmarksButton"
                    text: qsTr("Preview GTK and KDE bookmarks")
                    symbol: "download"
                    compact: true
                    enabled: sidebar.places.ready && !sidebar.places.busy
                }
                ToolbarButton {
                    onClicked: {
                        sidebar.places.refresh();
                        sidebar.places.refreshTags();
                    }
                    objectName: "refreshPlacesButton"
                    text: qsTr("Refresh places")
                    symbol: "refresh"
                    compact: true
                    enabled: !sidebar.places.busy
                }
            }
            RowLayout {
                id: progressHeader
                anchors.fill: parent
                visible: sidebar.places.busy && !editor.visible
                spacing: Theme.spaceXS
                Label {
                    Layout.fillWidth: true
                    objectName: "placesWriteStatus"
                    text: sidebar.places.editStopping ? qsTranslate("CopyDialog", "Cancelling…") : qsTr(
                                                            "Updating places…")
                    Accessible.role: Accessible.AlertMessage
                    color: Theme.mOnSurfaceVariant
                    wrapMode: Text.Wrap
                }
                ToolbarButton {
                    onClicked: sidebar.places.cancelBookmarkEdit()
                    objectName: "cancelBookmarkEdit"
                    compact: true
                    visible: sidebar.places.editingBookmarks && !editor.visible
                    enabled: !sidebar.places.editStopping
                    text: qsTranslate("PropertiesDialog", "Cancel")
                    symbol: "close"
                }
            }
        }
        TextField {
            id: search
            onAccepted: if (!inputMethodComposing && text.trim() && rows.count)
                            sidebar.choose(sidebar.currentRow())
            Keys.onDownPressed: event => sidebar.stepMatch(event, 1)
            Keys.onUpPressed: event => sidebar.stepMatch(event, -1)
            Keys.onTabPressed: event => {
                event.accepted = !inputMethodComposing && rows.count > 0;
                if (event.accepted) {
                    if (destinations.currentIndex < 0 || !sidebar.rankedQuery)
                        destinations.currentIndex = 0;
                    destinations.forceActiveFocus(Qt.TabFocusReason);
                }
            }
            Keys.onEscapePressed: event => {
                event.accepted = !inputMethodComposing && text.length > 0;
                if (event.accepted)
                    clear();
            }
            onTextChanged: sidebar.filterText = text
            objectName: "placesSearch"
            ContextMenu.menu: TextPasteMenu {
                editor: search
                policy: placeSearchPaste
            }
            Layout.fillWidth: true
            implicitHeight: Math.max(Theme.fieldHeight, contentHeight + Theme.spaceXS)
            placeholderText: qsTr("Find a place")
            Accessible.name: placeholderText
            color: Theme.mOnSurface
            placeholderTextColor: Theme.mOnSurfaceVariant
            font.family: Theme.fontFamily
            font.pointSize: Theme.bodySmallPointSize
            padding: Theme.spaceS
            leftPadding: Theme.spaceM
            rightPadding: clearPlaceFilter.visible ? clearPlaceFilter.width + Theme.spaceS : Theme.spaceM
            selectByMouse: true
            selectionColor: Theme.primaryContainer
            selectedTextColor: Theme.mOnPrimaryContainer
            background: Rectangle {
                color: Theme.surfaceContainer
                radius: Theme.radiusFull
                border.width: search.activeFocus ? Theme.focusStrokeWidth : 1
                border.color: search.activeFocus ? Theme.focusRingColor : Theme.outline
            }
            ToolbarButton {
                id: clearPlaceFilter
                onClicked: {
                    search.clear();
                    search.forceActiveFocus();
                }
                objectName: "clearPlaceFilter"
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                visible: search.text.length > 0
                enabled: !search.inputMethodComposing
                text: qsTranslate("FilterBar", "Clear filter")
                symbol: "close"
                compact: true
            }
        }
        Label {
            Layout.fillWidth: true
            visible: sidebar.filterText.trim().length > 0
            color: Theme.mOnSurfaceVariant
            text: qsTr("Clear the filter to reorder bookmarks")
            wrapMode: Text.Wrap
        }
        TextPasteStatus {
            objectName: "placesPasteStatus"
            policy: placeSearchPaste
        }
        ToolbarButton {
            onClicked: sidebar.places.undoImport()
            objectName: "undoBookmarkImport"
            text: qsTr("Undo import")
            symbol: "undo"
            visible: sidebar.places.canUndoImport
            enabled: !sidebar.places.busy
            compact: sidebar.width < Theme.space2XL * 7
        }
        Label {
            objectName: "bookmarkImportNotice"
            Layout.fillWidth: true
            visible: text.length > 0
            color: Theme.mOnSurfaceVariant
            font.pointSize: Theme.bodySmallPointSize
            wrapMode: Text.Wrap
            Accessible.role: Accessible.AlertMessage
            text: {
                const counts = sidebar.places.importResult.split(",");
                if (counts[0] === "undo")
                    //: %1 removed count, %2 changed or missing count.
                    return qsTr("Removed: %1 · Changed or missing: %2").arg(counts[1]).arg(counts[2]);
                //: %1 new bookmarks, %2 duplicates, %3 unsupported entries.
                return counts.length === 3 ? qsTr("Imported: %1 · Duplicates: %2 · Skipped: %3").arg(
                                                 counts[0]).arg(counts[1]).arg(counts[2]) : "";
            }
        }
        Label {
            Layout.fillWidth: true
            visible: !editor.visible && sidebar.places.error.length > 0
                     && !["duplicate", "limit", "label"].includes(sidebar.places.error)
            text: sidebar.places.error === "saved" ? qsTr(
                                                         "Could not load saved searches. Check searches.toml and refresh.") :
                                                     sidebar.places.error === "import" ? qsTr(
                                                                                             "Import failed. Check GTK and KDE bookmarks and the 500 bookmark limit.") :
                                                                                         qsTr("Could not update places. Check bookmarks.toml and retry. Your saved bookmarks were not removed.")
            color: Theme.error
            wrapMode: Text.Wrap
            Accessible.role: Accessible.AlertMessage
        }
        Label {
            Layout.fillWidth: true
            visible: sidebar.places.watchError.length > 0
            text: qsTr("Automatic updates are unavailable. Use Refresh places.")
            color: Theme.error
            wrapMode: Text.Wrap
        }
        ColumnLayout {
            Layout.fillWidth: true
            visible: !!sidebar.unavailableAttempt
            spacing: Theme.spaceXS
            Label {
                objectName: "unavailablePlaceName"
                Layout.fillWidth: true
                text: sidebar.unavailableAttempt?.label || ""
                textFormat: Text.PlainText
                elide: Text.ElideMiddle
                color: Theme.mOnSurface
                font.bold: true
            }
            Label {
                objectName: "unavailablePlaceReason"
                Layout.fillWidth: true
                text: sidebar.unavailableAttempt?.backend
                      ? qsTr("The backend for this location is unavailable.")
                      : sidebar.unavailableAttempt?.bookmarkId
                        ? qsTr("This folder is unavailable. The bookmark has been kept.")
                        : qsTr("This folder is unavailable. Check the path and access permissions.")
                color: Theme.error
                wrapMode: Text.Wrap
                Accessible.role: Accessible.AlertMessage
            }
            ToolbarButton {
                onClicked: {
                    sidebar.retryAttempt = sidebar.unavailableAttempt;
                    sidebar.places.refresh();
                }
                objectName: "retryPlace"
                enabled: !sidebar.places.busy && !!sidebar.unavailableAttempt
                text: qsTranslate("HicsFileManager", "Retry")
                symbol: "refresh"
            }
            ToolbarButton {
                onClicked: repair.showFor(sidebar.unavailableAttempt)
                objectName: "repairPlace"
                visible: !!repair.entry(sidebar.unavailableAttempt)
                enabled: !sidebar.places.busy
                text: qsTr("Change folder")
                symbol: "folder_open"
            }
        }
        Label {
            Layout.fillWidth: true
            visible: sidebar.places.sectionError
            color: Theme.error
            text: qsTr("Cannot read or save section settings.")
            wrapMode: Text.Wrap
            Accessible.role: Accessible.AlertMessage
        }
        Label {
            objectName: "placesNoMatches"
            Layout.fillWidth: true
            visible: sidebar.places.ready && !rows.count && sidebar.filterText.trim().length > 0
            text: qsTr("No matching places")
            color: Theme.mOnSurfaceVariant
            font.pointSize: Theme.bodySmallPointSize
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            Accessible.role: Accessible.StaticText
        }
        ListView {
            id: destinations
            // Keep the grabbed source alive while the viewport scrolls.
            property real dragExtent: 0
            function keepHitVisible() {
                if (sidebar.currentRow()?.kind === "tagHit" && !moving)
                    positionViewAtIndex(currentIndex, ListView.Contain);
            }
            onHeightChanged: if (visible && currentIndex >= 0)
                                 Qt.callLater(keepHitVisible)
            function activateCurrent(event) {
                if (event.isAutoRepeat)
                    return;
                const row = sidebar.currentRow();
                if ((event.modifiers & ~Qt.KeypadModifier) === Qt.ControlModifier) {
                    sidebar.openTab(row);
                    return;
                }
                if (row?.id === "section/recent" && sidebar.singleRecent)
                    sidebar.recentRequested();
                else
                    sidebar.choose(row);
            }
            readonly property var exportModel: sidebar.Window.window?.activeFileView
                                               ?.activeDirectoryModel
            function exportable(row) {
                const model = exportModel;
                return !!row && row.available && !!model && row.uri.startsWith(model.rootLocation(
                                                                                   )) && row.uri
                        !== model.rootLocation() && ["system", "xdg", "bookmark"].includes(
                            row.kind);
            }
            function copyPlace(row) {
                if (!exportable(row) || sidebar.places.busy || sidebar.reorderActive)
                    return;
                const current = sidebar.positionOf(row.id);
                if (current >= 0 && rows.get(current).uri === row.uri && exportable(rows.get(
                                                                                        current)))
                    exportModel.copyUris([row.uri], 2);
            }
            signal pasteAfterClose(var request)
            function canPastePlace(row) {
                const host = sidebar.Window.window;
                return exportable(row) && !sidebar.places.busy && !sidebar.reorderActive
                        && host.pasteJobsIdle && !host.pasteView && !host.otherModalOpen
                        && host.activeFileView.writableLocation &&
                        !host.activeFileView.newFolderEditing && !exportModel.busy &&
                        !exportModel.trashing && !exportModel.creatingDirectory;
            }
            function pastePlace(row, deferred = false) {
                if (!canPastePlace(row))
                    return;
                const host = sidebar.Window.window;
                const view = host.activeFileView;
                const index = sidebar.positionOf(row.id);
                if (index < 0 || !exportable(rows.get(index)) || rows.get(index).uri !== row.uri)
                    return;
                if (host.anyModalOpen) {
                    if (!deferred && host.narrowPlaces)
                        pasteAfterClose({
                                            id: row.id,
                                            uri: row.uri,
                                            view,
                                            location: view.activeLocation
                                        });
                    return;
                }
                const destination = exportModel.localDestination(row.uri);
                if (destination.length)
                    view.pasteIntoRequested(destination, -1, "");
            }
            // The window history shortcut also uses Alt+Down. Keep both
            // directions local even when a boundary disallows movement.
            Keys.onShortcutOverride: event => {
                if (event.modifiers === Qt.AltModifier && (event.key === Qt.Key_Up
                                                           || event.key === Qt.Key_Down)
                        && sidebar.currentRow()?.bookmarkId)
                    event.accepted = true;
            }
            Keys.onReturnPressed: event => destinations.activateCurrent(event)
            Keys.onEnterPressed: event => destinations.activateCurrent(event)
            Keys.onPressed: event => {
                if (event.key === Qt.Key_Space && !event.modifiers && sidebar.currentRow()?.kind !== "section") {
                    event.accepted = true;
                    destinations.activateCurrent(event);
                    return;
                }
                if (event.key === Qt.Key_Escape && sidebar.draggedId.length) {
                    sidebar.cancelReorder();
                    event.accepted = true;
                    return;
                }
                if (!event.modifiers && rows.count && (event.key === Qt.Key_Home || event.key
                                                       === Qt.Key_End)) {
                    destinations.currentIndex = event.key === Qt.Key_Home ? 0 : rows.count - 1;
                    destinations.positionViewAtIndex(destinations.currentIndex,
                                                     ListView.Contain);
                    event.accepted = true;
                    return;
                }
                const row = sidebar.currentRow();
                if (event.matches(StandardKey.Paste) && destinations.exportable(row)) {
                    event.accepted = true;
                    if (!event.isAutoRepeat)
                        destinations.pastePlace(row);
                    return;
                }
                if (event.matches(StandardKey.Copy) && destinations.exportable(row)) {
                    event.accepted = true;
                    if (!event.isAutoRepeat)
                        destinations.copyPlace(row);
                    return;
                }
                if (row && !event.modifiers && !sidebar.filterText.trim().length) {
                    const back = sidebar.LayoutMirroring.enabled ? Qt.Key_Right : Qt.Key_Left;
                    const forward = sidebar.LayoutMirroring.enabled ? Qt.Key_Left : Qt.Key_Right;
                    if (event.key === back && row.kind !== "section") {
                        destinations.currentIndex = sidebar.positionOf("section/" + row.group);
                        event.accepted = true;
                        return;
                    }
                    if (row.kind === "section" && [back, forward, Qt.Key_Space].includes(
                                event.key)) {
                        if (event.isAutoRepeat) {
                            event.accepted = true;
                            return;
                        }
                        if (event.key === Qt.Key_Space || sidebar.collapsed(row.group) === (
                                    event.key === forward))
                            sidebar.toggle(row.group);
                        event.accepted = true;
                        return;
                    }
                }
                if ((event.key === Qt.Key_F2 || (event.key === Qt.Key_R && event.modifiers === (
                                                     Qt.ControlModifier | Qt.AltModifier))) && row
                        && row.bookmarkId.length) {
                    sidebar.rename(row);
                    event.accepted = true;
                } else if (event.key === Qt.Key_Delete && row && row.bookmarkId.length &&
                           !sidebar.places.busy) {
                    sidebar.places.removeBookmark(row.bookmarkId);
                    event.accepted = true;
                } else if ((event.key === Qt.Key_Up || event.key === Qt.Key_Down)
                           && event.modifiers === Qt.AltModifier && row?.bookmarkId) {
                    sidebar.moveWithinGroup(row, event.key === Qt.Key_Up ? -1 : 1);
                    event.accepted = true;
                } else if (row && row.uri.length && (event.key === Qt.Key_Menu || (event.key
                                                                                   === Qt.Key_F10
                                                                                   && event.modifiers
                                                                                   === Qt.ShiftModifier))) {
                    sidebar.contextRow = row;
                    const anchor = destinations.currentItem ?? destinations;
                    placeMenu.popup(anchor, 0, anchor.height);
                    event.accepted = true;
                }
            }
            objectName: "placesList"
            // The list is one tab stop: a row's arrow-key focus must not trap Tab
            // inside a virtualized set of delegates on the way to the footer.
            KeyNavigation.tab: storageButton
            KeyNavigation.backtab: search
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            cacheBuffer: Math.max(0, sidebar.reorderActive ? dragExtent : height)
            model: rows
            spacing: Theme.spaceXS
            keyNavigationEnabled: true
            activeFocusOnTab: true
            Accessible.role: Accessible.List
            Accessible.name: qsTr("Places")
            ScrollBar.vertical: ScrollBar {}
            delegate: Item {
                id: destination
                required property int index
                required property var model
                readonly property bool combined: model.id === "section/recent" && sidebar.singleRecent
                readonly property Item pinTarget: pinDrop
                readonly property bool pinAllowed: sidebar.draggedFolder.length > 0 && !places.busy
                                                   && !sidebar.filterText.trim().length
                                                   && ["devices", "places", "recent", "bookmarks"].includes(
                                                       model.group.split("/")[0])
                readonly property bool canExport: destinations.exportable(model)
                readonly property var record: ({
                                                   id: model.id,
                                                   uri: model.uri,
                                                   label: model.label,
                                                   icon: model.icon,
                                                   group: model.group,
                                                   kind: model.kind,
                                                   badge: model.badge,
                                                   available: model.available,
                                                   bookmarkId: model.bookmarkId,
                                                   bookmarkIndex: model.bookmarkIndex,
                                                   tagKey: model.tagKey || ""
                                               })
                width: ListView.view.width
                height: button.implicitHeight
                z: sidebar.draggedId === model.bookmarkId && sidebar.draggedId.length ? 2 : 0
                Loader {
                    active: destination.combined
                    x: button.width
                    width: parent.width - button.width
                    height: parent.height
                    sourceComponent: ToolbarButton {
                        onClicked: {
                            destinations.currentIndex = destination.index;
                            destinations.forceActiveFocus();
                            sidebar.recentRequested();
                        }
                        objectName: "recentButton"
                        text: qsTr("Recent files")
                        symbol: "history"
                        textAlignment: Text.AlignLeft
                    }
                }
                PinZone {
                    id: pinDrop
                    pinGroup: destination.model.group
                    rowY: destination.y
                    objectName: enabled ? (button.heading ? (destination.model.group === "bookmarks"
                                ? "bookmarkHeaderDrop" : "pinHeader-" + destination.model.group)
                                : "pinGap-" + destination.model.id) : ""
                    width: parent.width
                    y: button.heading ? 0 : button.height - Theme.scaled(8)
                    height: parent.height - y + destinations.spacing
                    z: 5
                    enabled: destination.pinAllowed
                }
                FileDrop {
                    onContainsDragChanged: {
                        if (containsDrag && sidebar.draggedFolder.length)
                            sidebar.pinHover = this;
                        else if (sidebar.pinHover === this)
                            sidebar.pinHover = null;
                    }
                    objectName: "placeDrop-" + (destination.model.bookmarkId
                                                || destination.model.id)
                    anchors.fill: button
                    z: 4
                    host: sidebar.Window.window
                    ownerView: host?.activeFileView || null
                    folderUri: folder && destination.model.uri.length ? folder.canonicalLocation(
                                                                            destination.model.uri) :
                                                                        ""
                    enabled: !sidebar.serverOffer && destination.model.kind !== "saved" && destination.model.available && !
                             !folder && folderUri.startsWith(folder.rootLocation()) &&
                             !sidebar.draggedId.length
                }
                Item {
                    id: dragPoint
                    // The row stays in its layout; only the internal drag position
                    // follows the pointer, so neighbouring targets receive move/drop.
                    x: {
                        const scroll = destinations.contentY;
                        return destination.mapFromItem(null, reorder.dragScenePosition.x,
                                                       reorder.dragScenePosition.y).x;
                    }
                    y: {
                        const scroll = destinations.contentY;
                        return destination.mapFromItem(null, reorder.dragScenePosition.x,
                                                       reorder.dragScenePosition.y).y;
                    }
                    Drag.source: destination
                    Drag.keys: ["hics-bookmark"]
                    Drag.supportedActions: Qt.MoveAction
                    Label {
                        visible: sidebar.draggedId.length > 0 && sidebar.draggedId
                                 === destination.model.bookmarkId
                        x: Math.max(-dragPoint.x + Theme.spaceS, Math.min(Theme.spaceS,
                                                                          destinations.width
                                                                          - width - dragPoint.x
                                                                          - Theme.spaceS))
                        y: -height - Theme.spaceS
                        width: Math.min(implicitWidth, destinations.width - Theme.spaceM)
                        //: %1 is the source and %2 the destination. Where present, %3 gives diagnostic detail.
                        text: sidebar.dropLabel.length ? qsTr("Move %1 to %2").arg(
                                                             Format.displayName(
                                                                 sidebar.draggedLabel)).arg(
                                                             Format.displayName(sidebar.dropLabel)) :
                                                         sidebar.draggedLabel
                        color: Theme.mOnPrimaryContainer
                        padding: Theme.spaceS
                        wrapMode: Text.Wrap
                        font.pointSize: Theme.bodySmallPointSize
                        background: Rectangle {
                            color: Theme.primaryContainer
                            radius: Theme.radiusMedium
                            border.color: Theme.primary
                            border.width: 1
                        }
                    }
                }
                DragHandler {
                    id: reorder
                    property bool releaseObserved: false
                    property string pressedUri: ""
                    property string pressedId: ""
                    property bool exported: false
                    // A bookmark dragged within the rail is reordered. Leaving the
                    // rail horizontally changes to a native folder offer exactly once.
                    function offerOutside(point) {
                        if (exported || !destination.canExport || pressedUri
                                !== destination.model.uri || pressedId !== destination.model.id ||
                                !sidebar.visible || !sidebar.enabled || sidebar.places.busy)
                            return false;
                        const x = sidebar.mapFromItem(null, point.x, point.y).x;
                        if (destination.model.bookmarkId.length && x >= 0 && x < sidebar.width)
                            return false;
                        exported = true;
                        sidebar.cancelReorder();
                        // A bookmark exports a copy-only URI, never permission to
                        // trash or move the referenced directory.
                        const view = sidebar.Window.window?.activeFileView;
                        if (view)
                            view.offerFileDrag(pressedUri, [pressedUri]);
                        return true;
                    }
                    // Qt resets centroid before release grab notifications. Keep the
                    // last pressed position until deferred drop classifies the grab.
                    property point dragScenePosition: Qt.point(0, 0)
                    onCentroidChanged: {
                        if (centroid.pressedButtons & Qt.LeftButton) {
                            dragScenePosition = centroid.scenePosition;
                            if (active && sidebar.dragPosition === dragPoint)
                                offerOutside(centroid.scenePosition);
                        }
                    }
                    onActiveChanged: {
                        if (active) {
                            releaseObserved = false;
                            if (pressedId !== destination.model.id || pressedUri
                                    !== destination.model.uri || offerOutside(
                                        centroid.scenePosition) ||
                                    sidebar.reorderReason(destination.model, 0).length)
                                return;
                            ++sidebar.reorderGeneration;
                            destinations.dragExtent = Math.max(destinations.height,
                                                               destinations.contentHeight);
                            sidebar.draggedId = destination.model.bookmarkId;
                            sidebar.draggedGroup = destination.model.group;
                            sidebar.draggedIndex = destination.model.bookmarkIndex;
                            sidebar.draggedLabel = sidebar.labelFor(destination.record);
                            sidebar.dragPosition = dragPoint;
                            destinations.forceActiveFocus();
                            dragPoint.Drag.active = true;
                        } else {
                            if (exported || sidebar.dragPosition !== dragPoint)
                                return;
                            // Qt 6.12 deactivates before emitting canceled(). Finish
                            // after that dispatch so a canceled grab cannot commit.
                            const generation = sidebar.reorderGeneration;
                            Qt.callLater(() => {
                                if (generation !== sidebar.reorderGeneration)
                                    return;
                                if (reorder.releaseObserved && sidebar.reorderActive
                                        && sidebar.visible && sidebar.enabled &&
                                        !sidebar.places.busy) {
                                    // drop() owns native finalization now. A reentrant
                                    // model update may cancel logical state, but cannot
                                    // call Drag.cancel() from inside the drop event.
                                    sidebar.dragPosition = null;
                                    dragPoint.Drag.drop();
                                } else
                                    dragPoint.Drag.cancel();
                                dragPoint.Drag.active = false;
                                sidebar.cancelReorder();
                            });
                        }
                    }
                    onCanceled: if (sidebar.dragPosition === dragPoint)
                                    sidebar.cancelReorder()
                    onGrabChanged: (transition, point) => {
                        if (transition === PointerDevice.GrabPassive) {
                            pressedId = destination.model.id;
                            pressedUri = destination.model.uri;
                            exported = false;
                        }
                        if (transition === PointerDevice.UngrabExclusive && point.state
                                === EventPoint.Released) {
                            dragScenePosition = point.scenePosition;
                            releaseObserved = true;
                        }
                    }
                    target: null
                    acceptedButtons: Qt.LeftButton
                    acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
                    enabled: (destination.canExport || destination.model.bookmarkId.length > 0) &&
                             !sidebar.places.busy
                }
                DropArea {
                    onEntered: drag => {
                        if (!sidebar.draggedId.length || sidebar.draggedId
                                === destination.model.bookmarkId)
                            drag.accepted = false;
                        else {
                            sidebar.dropId = destination.model.bookmarkId;
                            sidebar.dropLabel = sidebar.labelFor(destination.record);
                        }
                    }
                    onExited: if (sidebar.dropId === destination.model.bookmarkId) {
                                  sidebar.dropId = "";
                                  sidebar.dropLabel = "";
                              }
                    onDropped: drop => {
                        if (sidebar.draggedId.length && sidebar.draggedId
                                !== destination.model.bookmarkId && !sidebar.places.busy) {
                            const id = sidebar.draggedId;
                            const delta = destination.model.bookmarkIndex - sidebar.draggedIndex;
                            sidebar.draggedId = "";
                            if (delta)
                                sidebar.places.moveBookmark(id, delta);
                            drop.acceptProposedAction();
                        }
                    }
                    anchors.fill: parent
                    keys: ["hics-bookmark"]
                    enabled: !sidebar.reorderReason(destination.model, 0).length
                             && (!sidebar.draggedId.length || sidebar.draggedGroup === destination.model.group)
                }
                ToolbarButton {
                    id: button
                    Keys.onPressed: event => {
                        if (event.key === Qt.Key_Space && event.isAutoRepeat)
                            event.accepted = true;
                    }
                    Keys.onReleased: event => {
                        if (event.key === Qt.Key_Space && event.isAutoRepeat)
                            event.accepted = true;
                    }
                    readonly property bool bookmarkPress: pressed && (destination.canExport
                                                                      || destination.model.bookmarkId.length
                                                                      > 0) && sidebar.visible
                                                          && sidebar.enabled && !sidebar.places.busy
                    readonly property bool mutedPlace: destination.model.kind === "xdg" && !destination.model.available
                    readonly property bool heading: destination.model.kind === "section"
                    onBookmarkPressChanged: {
                        if (bookmarkPress)
                            sidebar.pressedBookmark = button;
                        else if (sidebar.pressedBookmark === button)
                            sidebar.pressedBookmark = null;
                    }
                    Component.onDestruction: {
                        if (sidebar.pressedBookmark === button)
                            sidebar.pressedBookmark = null;
                    }
                    onClicked: {
                        destinations.currentIndex = destination.index;
                        destinations.forceActiveFocus();
                        sidebar.choose(destination.record);
                    }
                    implicitHeight: Math.max(sidebar.presentation === 2 ? Theme.controlHeight(28, 32, 48) : Theme.placesHeight, contentItem.implicitHeight + Theme.spaceXS)
                    objectName: destination.model.kind === "recent" ? "recentButton" : "place-"
                                                                      + destination.model.id
                    width: destination.combined ? Theme.touchTargetSize : parent.width
                    height: implicitHeight
                    text: {
                        const name = sidebar.labelFor(destination.record);
                        if (!sidebar.rankedQuery)
                            return name;
                        const kind = destination.model.kind;
                        const detail = kind === "tag" || kind === "tagHit" ? qsTr("Folder tags")
                                     : sidebar.searchDetails.get(destination.model.id);
                        return detail ? [name, detail].join("\n") : name;
                    }
                    wrapText: text.includes("\n") || destination.model.kind === "tagStatus" || destination.model.kind === "volume"
                    //: %1 identifies the unavailable item for assistive technology.
                    toolTipText: !destination.model.uri.length ? text : destination.model.available
                                                                 ? Format.displayPath(destination.model.uri) : qsTr(
                                                                       "%1 — unavailable").arg(
                                                                       Format.displayPath(
                                                                           destination.model.uri))
                    symbol: heading ? (sidebar.collapsed(destination.model.group) ? (mirrored
                                                                                     ? "chevron_left" :
                                                                                       "chevron_right") :
                                                                                    "expand_more") :
                                      sidebar.iconFor(destination.record)
                    trailingSymbol: destination.model.available || mutedPlace ? "" : "warning"
                    checked: destination.model.uri.length > 0 && sidebar.currentUri
                             === destination.model.uri
                    contentItem: RowLayout {
                        spacing: Theme.spaceS
                        MaterialIcon {
                            symbol: button.symbol
                            color: button.mutedPlace ? Theme.mOnSurfaceVariant : button.contentColor
                        }
                        Rectangle {
                            visible: destination.model.kind === "tag"
                                     && destination.model.badge.length > 0
                            color: visible ? destination.model.badge : "transparent"
                            implicitWidth: Theme.spaceM
                            implicitHeight: width
                            radius: width / 2
                            border.width: 1
                            border.color: Theme.outline
                        }
                        Text {
                            Layout.fillWidth: true
                            Layout.minimumWidth: 0
                            visible: !destination.combined
                            text: button.text
                            maximumLineCount: sidebar.rankedQuery && button.wrapText ? 3 : 2147483647
                            wrapMode: button.wrapText ? Text.Wrap : Text.NoWrap
                            textFormat: Text.PlainText
                            elide: Text.ElideRight
                            color: button.heading ? Theme.mOnSurfaceVariant : button.contentColor
                            font.pointSize: button.heading ? Theme.bodySmallPointSize :
                                                             button.font.pointSize
                            font.weight: button.heading ? Font.DemiBold : button.font.weight
                            verticalAlignment: Text.AlignVCenter
                        }
                        MaterialIcon {
                            visible: !button.mutedPlace && (!destination.model.available || destination.model.kind === "volume")
                            symbol: destination.model.available ? "folder_open" : "warning"
                            color: Theme.mOnSurfaceVariant
                        }
                    }
                    Accessible.role: heading ? Accessible.Button : Accessible.ListItem
                    Accessible.focusable: true
                    Accessible.selected: destination.model.uri.length > 0
                                         && destination.model.available && sidebar.currentUri
                                         === destination.model.uri
                    Accessible.focused: button.activeFocus || (destinations.activeFocus
                                                               && destinations.currentIndex
                                                               === destination.index)
                    Accessible.checkable: heading || destination.model.kind === "tag"
                    Accessible.checked: heading ? !sidebar.collapsed(destination.model.group) :
                                                  destination.model.kind === "tag"
                                                  && sidebar.expandedTag
                                                  === destination.record.tagKey
                    Accessible.description: heading ? (sidebar.collapsed(destination.model.group)
                                                       ? qsTr("Collapsed") : qsTr("Expanded")) : ""
                    //: %1 identifies the unavailable item for assistive technology.
                    Accessible.name: destination.model.available ? text : qsTr(
                                                                       "%1, unavailable").arg(
                                                                       Format.displayName(text))
                    TapHandler {
                        onTapped: sidebar.openTab(destination.model)
                        acceptedButtons: Qt.MiddleButton
                        enabled: sidebar.canOpenInNewTab(destination.model)
                    }
                    TapHandler {
                        onTapped: point => {
                            destinations.currentIndex = destination.index;
                            sidebar.contextRow = destination.record;
                            placeMenu.popup(button, point.position.x, point.position.y);
                        }
                        enabled: destination.model.uri.length > 0 || destination.model.bookmarkId.length > 0
                        acceptedButtons: Qt.RightButton
                    }
                    Rectangle {
                        anchors.fill: parent
                        color: "transparent"
                        radius: Theme.radiusLarge
                        objectName: "placeCurrentOutline"
                        border.width: ((destinations.activeFocus || (search.activeFocus && sidebar.rankedQuery.length))
                                       && destinations.currentIndex
                                       === destination.index) || (sidebar.dropId.length
                                                                  && sidebar.dropId
                                                                  === destination.model.bookmarkId)
                                      ? Theme.focusStrokeWidth : 0
                        border.color: Theme.focusRingColor
                    }
                }
            }
            // The unassigned tail opens the group editor, never a file operation.
            PinZone {
                id: blankPin
                objectName: "pinBlank"
                parent: destinations
                pinGroup: "bookmarks"
                rowY: y
                x: 0
                y: Math.max(0, destinations.originY + destinations.contentHeight
                            - destinations.contentY + destinations.spacing)
                height: Math.max(0, destinations.height - y)
                width: destinations.width
                z: 5
                enabled: height > 0 && sidebar.draggedFolder.length > 0 && !places.busy
                         && !sidebar.filterText.trim().length
            }
        }
        Rectangle {
            objectName: "storageFooterDivider"
            Layout.fillWidth: true
            implicitHeight: 1
            color: Theme.outlineVariant
        }
        ToolbarButton {
            id: storageButton
            KeyNavigation.backtab: destinations
            onClicked: sidebar.storageRequested()
            objectName: "storageButton"
            Layout.fillWidth: true
            text: qsTr("Network and drives")
            symbol: "storage"
            wrapText: true
        }
    }
}
