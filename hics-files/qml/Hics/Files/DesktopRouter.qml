pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

Dialog {
    id: router
    required property var host
    required property var pane
    required property var folder
    required property var details
    required property var banner
    required property var launcher
    property var request: null
    property var groups: new Map()
    property var choices: []
    property var pendingRemote: []
    property string inspected: ""
    property string notice
    property int completed: 0
    property string awaiting: ""
    readonly property bool blocked: host.anyModalOpen || folder.busy || folder.sorting
                                    || folder.refreshing || pane.switching || pane.newFolderEditing
                                    || pane.contextMenuShowing
    property int remoteEpoch: 0
    function remoteGroups(paths, select) {
        const byParent = new Map();
        for (const raw of paths) {
            const uri = raw.replace(/^[^:]+/, scheme => scheme.toLowerCase());
            const root = uri.indexOf("/", uri.indexOf("://") + 3);
            const path = root < 0 ? "" : uri.slice(root).replace(/\/+$/, "");
            let parent = uri;
            let name = "";
            if (select && path.length && !/[?#]/.test(path)) {
                const split = path.lastIndexOf("/") + 1;
                try {
                    name = decodeURIComponent(path.slice(split));
                } catch (_) {
                    name = "";
                }
                if (!name || name === "." || name === ".." || /[\x00/]/.test(name)) {
                    warn(qsTr("Some requested items could not be found."));
                    continue;
                }
                // A share itself is the root of an SMB connection.
                if (uri.startsWith("smb://") && split === 1)
                    name = "";
                else
                    parent = uri.slice(0, root) + path.slice(0, split);
            }
            if (!byParent.has(parent))
                byParent.set(parent, {
                                 address: parent,
                                 names: []
                             });
            const group = byParent.get(parent);
            if (name && !group.names.includes(name))
                group.names.push(name);
        }
        return Array.from(byParent.values());
    }
    function nextRemote() {
        if (!pendingRemote.length)
            return;
        const storage = host.ensureStorageDialog();
        const next = pendingRemote.shift();
        storage.showAddress(pane, next.address, next.names);
    }
    function scheduleRemote() {
        const epoch = ++remoteEpoch;
        Qt.callLater(function () {
            if (epoch === remoteEpoch)
                nextRemote();
        });
    }
    function acceptRequest(message) {
        launcher.presentDesktopRequest(host, message.startup || "");
        delete message.startup;
        if (banner.reviewOp === "desktop")
            banner.visible = false;
        ++remoteEpoch;
        pendingRemote = [];
        request = message;
        notice = "";
        Qt.callLater(drain);
    }
    function finishRequest() {
        request = null;
        awaiting = "";
        ++completed;
        launcher.desktopReady();
    }
    function warn(message) {
        notice = message;
        banner.show(message, "desktop");
    }
    function showDetails(uri) {
        inspected = uri;
        details.returnFocusItem = pane;
        details.showFor(uri, folder.folderLabel(uri));
    }
    function drain() {
        if (request && !request.uris.length) {
            finishRequest();
            return;
        }
        if (request && request.method === "ShowItemProperties" && ((visible && JSON.stringify(
                                                                        choices) === JSON.stringify(
                                                                        request.uris)) || (
                                                                       details.visible
                                                                       && request.uris.length === 1
                                                                       && inspected
                                                                       === request.uris[0]))) {
            finishRequest();
            return;
        }
        if (blocked)
            return;
        if (request && !awaiting) {
            host.secondaryActive = false;
            const paths = request.uris;
            if (request.limited)
                warn(request.method === "ShowFolders" ? qsTr(
                                                            "Only the first five folders were opened.") :
                                                        qsTr("Only the first 50 items were requested."));
            if (request.method === "ShowItemProperties") {
                if (paths.length === 1)
                    showDetails(paths[0]);
                else {
                    choices = paths;
                    open();
                }
                finishRequest();
                return;
            }
            const remote = paths.filter(uri => new RegExp(
                                                   "^(sftp|ftp|ftps|smb|davs|dav|nfs|s3|mtp|gphoto2|"
                                                   + "afc|obex|google-drive|onedrive|owncloud|nextcloud)://",
                                                   "i").test(uri));
            const local = paths.filter(uri => !remote.includes(uri));
            if (remote.length) {
                pendingRemote = remoteGroups(remote, request.method === "ShowItems");
                if (!local.length) {
                    nextRemote();
                    finishRequest();
                    return;
                }
            }
            const batch = new Map();
            for (const uri of local.length ? local : paths) {
                const parentUri = request.method === "ShowItems" ? folder.parentLocation(uri) : "";
                const key = parentUri || uri;
                if (!batch.has(key))
                    batch.set(key, []);
                if (parentUri)
                    batch.get(key).push(uri);
            }
            const tabs = host.tabLocations.slice();
            const keys = tabs.map(path => folder.canonicalLocation(path));
            for (const key of Array.from(groups.keys()))
                if (!keys.includes(key))
                    groups.delete(key);
            for (const key of Array.from(batch.keys())) {
                if (!awaiting)
                    awaiting = key;
                if (!keys.includes(key)) {
                    tabs.push(key);
                    keys.push(key);
                }
                if (batch.get(key).length)
                    groups.set(key, batch.get(key));
            }
            if (tabs.length !== host.tabLocations.length)
                host.tabLocations = tabs;
            const target = keys.indexOf(awaiting);
            if (target !== host.activeTab)
                host.switchTab(target);
            else if (folder.canonicalLocation(folder.location) !== awaiting)
                folder.openDirectory(awaiting);
            Qt.callLater(drain);
            return;
        }
        const here = folder.canonicalLocation(folder.location);
        if (awaiting && here !== awaiting) {
            groups.delete(awaiting);
            warn(qsTr("The requested folder is unavailable."));
            finishRequest();
            return;
        }
        const items = groups.get(here);
        if (items) {
            if (pane.treeActive || pane.columnsActive) {
                pane.setMode("list");
                Qt.callLater(drain);
                return;
            }
            if (!folder.showHidden && items.some(uri => uri.slice(uri.lastIndexOf("/") + 1).startsWith(
                                                            "."))) {
                folder.toggleHidden(pane.currentIndex);
                Qt.callLater(drain);
                return;
            }
            groups.delete(here);
            const rows = JSON.parse(folder.desktopRows(JSON.stringify(items))).filter(row => row
                                                                                             >= 0);
            if (rows.length) {
                pane.currentIndex = rows[0];
                pane.moveCursor(rows[0], Qt.NoModifier);
                for (let i = 1; i < rows.length; ++i)
                    folder.selectRow(rows[i], 1);
                pane.forceActiveFocus();
            }
            if (rows.length !== items.length)
                warn(qsTr("Some requested items could not be found."));
        }
        if (request) {
            nextRemote();
            finishRequest();
        }
    }
    onBlockedChanged: if (!blocked)
                          Qt.callLater(drain)
    onOpened: {
        itemsList.currentIndex = 0;
        itemsList.forceActiveFocus();
    }
    onClosed: if (!details.visible)
                  pane.forceActiveFocus()

    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(560), parent ? parent.width - Theme.space3XL : 560)
    height: Math.min(Theme.scaled(160) + itemsList.contentHeight, parent ? parent.height - Theme.space3XL :
                                                                           400)
    padding: Theme.spaceL
    modal: true
    title: qsTr("Choose an item to inspect")
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusDialog
        border.color: Theme.outline
        border.width: 1
    }
    header: Label {
        text: router.title
        color: Theme.mOnSurface
        padding: Theme.spaceL
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontHeadline
        wrapMode: Text.Wrap
    }
    contentItem: ColumnLayout {
        ReviewList {
            id: itemsList
            Keys.onReturnPressed: if (currentItem)
                                      currentItem.click()
            Keys.onEnterPressed: if (currentItem)
                                     currentItem.click()
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            spacing: Theme.spaceXS
            model: router.choices
            keyNavigationEnabled: true
            activeFocusOnTab: true
            ScrollBar.vertical: ScrollBar {}
            delegate: ToolbarButton {
                id: desktopChoice
                required property string modelData
                onClicked: {
                    router.close();
                    router.showDetails(modelData);
                }
                width: itemsList.width - Theme.spaceL
                textAlignment: Text.AlignLeft
                text: Format.displayName(router.folder.folderLabel(modelData)) + "  ·  " + modelData
                toolTipText: modelData
                contentItem: Text {
                    text: desktopChoice.text
                    color: desktopChoice.contentColor
                    font: desktopChoice.font
                    textFormat: Text.PlainText
                    elide: Text.ElideMiddle
                    FullTextHint {}
                    verticalAlignment: Text.AlignVCenter
                }
                checked: ListView.isCurrentItem
            }
        }
        ToolbarButton {
            onClicked: router.close()
            Layout.alignment: Qt.AlignRight
            text: qsTr("Close")
        }
    }
    Connections {
        function onLocationChanged() {
            Qt.callLater(router.drain);
        }
        target: router.folder
    }
    Connections {
        function onClosed() {
            router.inspected = "";
        }
        target: router.details
    }
    Connections {
        function onRemoteOpened(uri) {
            // Keep a highlighted result visible until the user dismisses it.
            if (!router.host.storageDialogRef.requestedNames.length)
                router.scheduleRemote();
        }
        function onRemoteFailed(uri) {
            router.scheduleRemote();
        }
        function onClosed() {
            router.scheduleRemote();
        }
        target: router.host.storageDialogRef
    }
}
