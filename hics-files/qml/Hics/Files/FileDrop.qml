pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import Hics.Files 1.0

// The receiver owns the mutation. Copy is the transport acknowledgement,
// never permission for a foreign drag source to unlink after asynchronous work.
DropArea {
    id: target
    required property var host
    required property var ownerView
    property var viewport: null
    property string folderUri: ""
    property string offered: ""
    property string observed: ""
    property bool ordinaryDrag: false
    property bool returning: false
    property string releasedUri: ""
    property bool ownRow: false
    property bool sameDevice: false
    property int allowedActions: 0
    property bool portalDrag: false
    readonly property string transferMime: "application/vnd.portal.filetransfer"
    readonly property var folder: ownerView?.activeDirectoryModel || null
    property string destination: ""
    property string identity: ""
    property string reason: ""
    property string capture: ""
    property string mode: ""
    property bool cut: false
    property bool pending: false
    property bool invalidated: false
    property int rowIndex: -1
    property point pointer: Qt.point(0, 0)
    property rect bounds: Qt.rect(0, 0, width, height)
    property string lastRaw: ""
    property string lastSources: ""
    property string lastReason: ""
    property string lastDeferredRaw: ""
    property bool lastDeferredRequested: false
    readonly property string effectLabel: reason ? "⊘  " + reason : pending ? qsTr(
                                                                                  "Checking folder…") :
                                                                              mode === "link" ? qsTr(
                                                                                                    "Create link here") :
                                                                                                mode === "move"
                                                                                                ? qsTr("Move here") :
                                                                                                  qsTr("Copy here")
    readonly property var tree: viewport && ownerView ? ownerView.readyTreeItem : null
    function invalidateTarget() {
        if (!containsDrag || !destination)
            return;
        invalidated = true;
        rejectTarget(qsTr("The destination is unavailable."));
    }
    function stopHold() {
        hold.stop();
        if (tree)
            tree.waitingUri = "";
    }
    function leaveTree() {
        stopHold();
        if (tree)
            tree.finishSpring();
    }
    function clearTarget() {
        stopHold();
        if (!releasedUri && host && host.dropReceiver === target)
            host.inspectDrop(null, "");
        destination = "";
        identity = "";
        capture = "";
        observed = "";
        ordinaryDrag = false;
        returning = false;
        ownRow = false;
        sameDevice = false;
        reason = "";
        mode = "";
        pending = false;
        rowIndex = -1;
    }
    readonly property string folderHint: qsTr("Drop files on a folder.")
    function rejectTarget(message) {
        clearTarget();
        reason = message;
    }
    function checked(uri, snapshot, readOnly, sources, same, unchanged) {
        // An early release is never a deferred write. Complete only the
        // pending identity check, so a genuine refusal is still explained.
        if (releasedUri && uri === releasedUri) {
            releasedUri = "";
            if (host.dropReceiver === target)
                host.dropReceiver = null;
            if (!unchanged) {
                lastReason = readOnly ? qsTr("Read-only folder") : qsTr(
                                           "The destination is unavailable.");
                ownerView.transferProblem(lastReason);
            }
            return;
        }
        if (uri !== destination || !pending)
            return;
        pending = false;
        if (ordinaryDrag && unchanged) {
            returning = true;
            stopHold();
            return;
        }
        if (ownRow) {
            rejectTarget(qsTr("The destination is unavailable."));
            return;
        }
        if (!snapshot) {
            invalidated = true;
            rejectTarget(readOnly ? qsTr("Read-only folder") : qsTr(
                                        "The destination is unavailable."));
        } else if (!sources && !portalDrag && offered && !Format.webDrop(offered).length) {
            invalidated = true;
            rejectTarget(qsTr("Cannot copy this file list here. Use local files and a different folder."));
        } else {
            capture = snapshot;
            observed = sources;
            sameDevice = same;
            mode = effect(allowedActions);
            if (tree && rowIndex >= 0 && !tree.rows[rowIndex]?.expanded) {
                tree.waitingUri = destination;
                tree.waitProgress = 0;
                hold.started = Format.dragClockMs();
                hold.start();
            }
        }
    }
    function recursiveTarget(uri) {
        const sources = host.draggingUris;
        if (!sources)
            return false;
        for (let path = uri; path.length > 7; path = path.slice(0, path.lastIndexOf("/")))
            if (sources.has(path))
                return true;
        return false;
    }
    function effect(actions) {
        if (portalDrag || host.dragCopyOnly)
            return "copy";
        const ctrl = !!(Format.dragModifiers() & Qt.ControlModifier);
        const shift = !!(Format.dragModifiers() & Qt.ShiftModifier);
        const local = !!host.draggingUris;
        if (ctrl && shift && (local || (actions & Qt.LinkAction)))
            return "link";
        if (ctrl)
            return "copy";
        if (cut)
            return "move";
        return (sameDevice || shift) && (local || (actions & Qt.MoveAction)) ? "move" : "copy";
    }
    function locate(event) {
        pointer = Qt.point(event.x, event.y);
        if (invalidated)
            return;
        if (!folder || host.dropQueue.length >= 8 || host.otherModalOpen || folder.busy
                || folder.refreshing || folder.trashing || ownerView.newFolderEditing) {
            rejectTarget(qsTr("Wait for the current operation to finish."));
            return;
        }
        if (viewport && folder.volumeReadOnly) {
            rejectTarget(qsTr("Read-only folder"));
            return;
        }
        if (!(event.supportedActions & Qt.CopyAction)) {
            rejectTarget(qsTr("No safe transfer is available."));
            return;
        }
        const ordinary = !!host.draggingUris && !!host.dragSnapshot && !host.dragCopyOnly
                && !portalDrag && !(Format.dragModifiers() & (Qt.ControlModifier | Qt.ShiftModifier
                                                               | Qt.AltModifier | Qt.MetaModifier));
        let own = false;
        let uri = folderUri;
        let index = -1;
        let key = "";
        let rect = Qt.rect(0, 0, width, height);
        if (viewport) {
            index = viewport.indexAt(event.x + viewport.contentX, event.y + viewport.contentY);
            if (index >= 0) {
                const row = viewport.itemAtIndex(index);
                const node = tree ? tree.rows[index] : null;
                uri = tree ? node?.uri : folder.rowUri(index);
                own = ordinary && host.draggingUris.has(uri);
                if (!row || (!own && !(tree ? node?.directory : folder.isDirectoryRow(index)))) {
                    rejectTarget(folderHint);
                    return;
                }
                const pos = row.mapToItem(target, 0, 0);
                rect = Qt.rect(pos.x, pos.y, row.width, row.height);
                key = tree ? node.sourceSnapshot : folder.rowIdentity(index);
            } else
                uri = folder.canonicalLocation(folder.location);
        }
        if (!uri || (index >= 0 && !key) || (!own && recursiveTarget(uri))) {
            rejectTarget(qsTr("The destination is unavailable."));
            return;
        }
        if (destination !== uri || identity !== key || ordinaryDrag !== ordinary) {
            clearTarget();
            ordinaryDrag = ordinary;
            ownRow = own;
            destination = uri;
            identity = key;
            rowIndex = index;
            pending = true;
            host.inspectDrop(target, uri);
        }
        bounds = rect;
        allowedActions = event.supportedActions;
        mode = effect(allowedActions);
        event.action = Qt.CopyAction;
    }
    function portalOffer(event) {
        return event.formats.includes("application/vnd.portal.filetransfer")
                || event.formats.includes("application/vnd.portal.files");
    }
    onEntered: drag => {
        portalDrag = portalOffer(drag);
        if (portalDrag) {
            invalidated = false;
            offered = "";
            cut = false;
            clearTarget();
            locate(drag);
            return;
        }
        if (drag.formats.indexOf("application/x-hics-archive-lease") >= 0) {
            drag.accepted = false;
            return;
        }
        invalidated = false;
        offered = drag.getDataAsString("text/uri-list");
        cut = !host.draggingUris && ((drag.formats.indexOf("application/x-kde-cutselection") >= 0 &&
                                      /^1(\r?\n)?$/.test(drag.getDataAsString(
                                                             "application/x-kde-cutselection"))) || (
                                         drag.formats.indexOf("x-special/gnome-copied-files") >= 0
                                         && /^cut\r?\n/.test(drag.getDataAsString(
                                                                 "x-special/gnome-copied-files"))));
        clearTarget();
        locate(drag);
    }
    onPositionChanged: drag => locate(drag)
    onExited: {
        leaveTree();
        clearTarget();
    }
    onEnabledChanged: if (!enabled) {
                          leaveTree();
                          clearTarget();
                      }
    onDropped: drop => {
        if (viewport && folder?.volumeReadOnly) {
            drop.accepted = false;
            lastReason = qsTr("Read-only folder");
            leaveTree();
            clearTarget();
            return;
        }
        if (portalDrag || portalOffer(drop)) {
            const previous = destination;
            const pinned = identity;
            locate(drop);
            drop.accepted = false;
            const key = portalDrag && drop.formats.includes(transferMime) ? drop.getDataAsString(
                                                                                transferMime) : "";
            if (!reason && capture && previous === destination && pinned === identity &&
                    /^[!-~]{1,256}$/.test(key) && host.importPortal(key, destination, capture))
                drop.accept(Qt.CopyAction);
            else if (reason !== folderHint)
                ownerView.transferProblem(reason || qsTr("No safe transfer is available."));
            leaveTree();
            clearTarget();
            return;
        }
        const web = Format.webDrop(drop.getDataAsString("text/uri-list"));
        if (web.length && web === Format.webDrop(offered)) {
            drop.accepted = false;
            leaveTree();
            clearTarget();
            host.offerDownload(web);
            return;
        }
        const previous = destination;
        const pinned = identity;
        const shown = mode;
        locate(drop);
        drop.accepted = false;
        if ((returning || pending) && ordinaryDrag && previous === destination && pinned === identity
                && offered === drop.getDataAsString("text/uri-list")) {
            if (pending)
                releasedUri = destination;
            leaveTree();
            clearTarget();
            lastReason = "";
            lastSources = "";
            return;
        }
        if (!reason && (!capture || previous !== destination || pinned !== identity || shown
                        !== mode))
            reason = qsTr("The destination is unavailable.");
        if (!reason) {
            const raw = drop.getDataAsString("text/uri-list");
            lastRaw = raw;
            const gnome = drop.formats.indexOf("x-special/gnome-copied-files") >= 0
                  ? drop.getDataAsString("x-special/gnome-copied-files") || "invalid" : "";
            const kde = drop.formats.indexOf("application/x-kde-cutselection") >= 0
                  ? drop.getDataAsString("application/x-kde-cutselection") || "invalid" : "";
            const sources = raw ? folder.dropSources(raw, destination, gnome, kde, cut) : "";
            lastSources = sources || "";
            if (!sources || offered !== raw || ((host.dragSnapshot || host.dragCopyOnly) &&
                                                !observed))
                reason = qsTr(
                            "Cannot copy this file list here. Use local files and a different folder.");
            else {
                drop.accept(Qt.CopyAction);
                folder.probeDropMime(sources);
                host.commitDrop(ownerView, sources, destination, rowIndex, identity, mode, capture,
                                observed);
            }
        }
        leaveTree();
        lastReason = reason;
        if (reason && reason !== folderHint)
            ownerView.transferProblem(reason);
        clearTarget();
    }
    keys: ["text/uri-list", transferMime, "application/vnd.portal.files"]
    Timer {
        id: hold
        property double started: 0
        onTriggered: {
            const list = target.tree;
            const row = list?.rows[target.rowIndex];
            if (!list || !target.containsDrag || !row || row.uri !== target.destination || row.expanded
                    || row.sourceSnapshot !== target.identity || list.indexAt(target.pointer.x
                                                                              + list.contentX,
                                                                              target.pointer.y
                                                                              + list.contentY)
                    !== target.rowIndex) {
                target.stopHold();
                return;
            }
            const elapsed = Format.dragClockMs() - started;
            list.waitProgress = Math.min(1, elapsed / hicsPreferences.dragOpenFolderMs);
            if (list.waitProgress >= 1) {
                target.stopHold();
                list.springOpen(target.rowIndex);
            }
        }
        interval: 16
        repeat: true
    }
    Shortcut {
        onActivated: {
            target.invalidated = true;
            target.leaveTree();
            target.clearTarget();
        }
        sequence: "Escape"
        enabled: target.containsDrag && !!target.tree
    }
    Rectangle {
        visible: target.containsDrag && !target.returning && !target.reason && !!target.destination
        x: target.bounds.x
        y: target.bounds.y
        width: target.bounds.width
        height: target.bounds.height
        color: "transparent"
        radius: Theme.radiusMedium
        border.width: Theme.focusStrokeWidth
        border.color: Theme.primary
    }
    // Format.dragFiles uses an 88x40 logical pixmap at (+8,+8). Keep
    // the emblem beside its lower right edge, outside the native drag surface.
    Rectangle {
        id: emblem
        readonly property point pos: visible && parent ? target.mapToItem(parent, target.pointer.x,
                                                                          target.pointer.y) :
                                                         Qt.point(0, 0)
        objectName: "dropEffectEmblem"
        parent: target.Overlay.overlay
        visible: badge.visible
        z: badge.z + 1
        width: 16
        height: 16
        radius: width / 2
        x: pos.x + 96 + width <= (parent?.width || 0) ? pos.x + 96 : Math.max(0, pos.x - width)
        y: Math.min(Math.max(0, pos.y + 48 - height), (parent?.height || 0) - height)
        color: target.reason ? Theme.errorContainer : Theme.primaryContainer
        MaterialIcon {
            anchors.centerIn: parent
            font.pixelSize: Theme.fontBodyLarge
            symbol: target.reason ? "block" : target.pending ? "schedule" : target.mode === "move"
                                                               ? "arrow_forward" : target.mode
                                                                 === "link" ? "link" : "add"
            color: target.reason ? Theme.onErrorContainer : Theme.onPrimaryContainer
        }
    }
    // A separate overlay in window coordinates never inherits drag pixmap scale.
    Rectangle {
        id: badge
        readonly property point pos: visible && parent ? target.mapToItem(parent, target.width / 2,
                                                                          target.viewport
                                                                          ? target.height - height
                                                                            - Theme.spaceM :
                                                                            target.height
                                                                            + Theme.spaceXS) :
                                                         Qt.point(0, 0)
        objectName: "dropEffectBadge"
        parent: target.Overlay.overlay
        visible: target.containsDrag && !target.returning && target.enabled && (!!target.reason || !!target.destination)
        z: 100
        x: Math.max(0, Math.min(pos.x - width / 2, (parent?.width || 0) - width))
        y: Math.max(0, Math.min(pos.y, (parent?.height || 0) - height))
        radius: Theme.radiusLarge
        width: Math.min(parent?.width || 0, dropText.implicitWidth + Theme.spaceXL * 2)
        height: dropText.height + Theme.spaceL
        color: target.reason ? Theme.errorContainer : Theme.primaryContainer
        Label {
            id: dropText
            width: parent.width - Theme.spaceXL
            anchors.centerIn: parent
            textFormat: Text.PlainText
            maximumLineCount: 4
            elide: Text.ElideMiddle
            text: {
                if (!target.ownerView?.splitPane || target.reason || target.pending || !target.destination)
                    return target.effectLabel;
                const center = target.mapToItem(target.host.contentItem, target.width / 2, 0);
                const direction = center.x < target.host.width / 2 ? "←" : "→";
                return target.effectLabel + "  " + direction + "\n" + Format.displayLocation(target.destination);
            }
            color: target.reason ? Theme.onErrorContainer : Theme.onPrimaryContainer
            font.family: Theme.fontFamily
            wrapMode: Text.WrapAtWordBoundaryOrAnywhere
            horizontalAlignment: Text.AlignHCenter
        }
    }
}
