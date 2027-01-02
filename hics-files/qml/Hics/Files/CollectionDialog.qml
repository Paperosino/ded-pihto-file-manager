pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

Dialog {
    id: basket
    required property var host
    required property bool archiveAvailable
    property var returning: null
    property var records: []
    property var broken: []
    property int serial: 0
    property int cursor: -1
    property string action: ""
    property string problem: ""
    readonly property bool checking: cursor >= 0
    readonly property bool ready: records.length > 0 && !checking && !broken.length
    signal transfer(string sources, string destination)
    signal archive(string sources)
    signal reveal(var hit, var receipt)
    function resumeResults(receipt) {
        returning = receipt;
        open();
    }

    function append(snapshot) {
        if (!snapshot || checking)
            return false;
        const entries = JSON.parse(snapshot);
        const seen = new Set(records.map(item => item.uri));
        const next = records.slice();
        for (const entry of entries) {
            if (!entry.identity || !entry.uri.startsWith("file:///"))
                return false;
            if (!seen.has(entry.uri)) {
                seen.add(entry.uri);
                next.push(entry);
            }
        }
        if (!entries.length || next.length > 512 || !host.folder.sourceNamesJson(JSON.stringify(next)))
            return false;
        records = next;
        problem = "";
        return true;
    }
    function acceptDrop(drop) {
        drop.accepted = false;
        if (checking || !(drop.supportedActions & Qt.CopyAction) ||
                drop.formats.includes("application/x-hics-archive-lease") ||
                drop.formats.includes("application/vnd.portal.filetransfer") ||
                drop.formats.includes("application/vnd.portal.files"))
            return;
        const files = reader.dropList(drop.getDataAsString("text/uri-list"));
        if (!files)
            return;
        const pinned = host.dragSnapshot;
        if (pinned) {
            if (JSON.stringify(JSON.parse(pinned).map(item => item.uri)) !== files || !append(pinned))
                return;
        } else {
            const urls = JSON.parse(files);
            if (!urls.length || urls.length > 512 || !urls.every(uri => uri.startsWith("file:///")))
                return;
            action = "add";
            cursor = 0;
            reader.freezeDrop(++serial, files);
        }
        drop.accept(Qt.CopyAction);
    }
    function stop() {
        ++serial;
        reader.cancelDrops();
        cursor = -1;
        action = "";
    }
    function validate(nextAction = "") {
        if (checking)
            return;
        action = nextAction;
        cursor = 0;
        broken = [];
        problem = "";
        advance();
    }
    function advance() {
        if (cursor < records.length) {
            reader.freezeDrop(++serial, JSON.stringify([records[cursor].uri]));
            return;
        }
        cursor = -1;
        const requested = action;
        action = "";
        if (!requested || !ready || !visible)
            return;
        const snapshot = JSON.stringify(records);
        const target = requested === "send" ? host.otherFileView?.activeDirectoryModel : host.folder;
        if (!target || target.busy || (requested === "archive" && !archiveAvailable)) {
            problem = qsTr("Destination unavailable");
            return;
        }
        if (requested === "clipboard") {
            target.copyUris(records.map(item => item.uri), 2);
            close();
            return;
        }
        const path = target.canonicalLocation(target.location);
        if (!path.startsWith("file:///")) {
            problem = qsTr("Choose a local destination folder.");
            return;
        }
        close();
        if (requested === "archive")
            archive(snapshot);
        else
            transfer(snapshot, path);
    }
    onOpened: {
        if (!problem)
            validate();
        if (returning) {
            const saved = returning;
            returning = null;
            list.forceLayout();
            const match = records.findIndex(item => item.uri === saved.uri);
            list.currentIndex = match >= 0 ? match : Math.min(saved.index, list.count - 1);
            list.forceLayout();
            list.contentY = list.originY + Math.min(saved.scroll, Math.max(0, list.contentHeight - list.height));
            if (list.currentIndex >= 0)
                list.positionViewAtIndex(list.currentIndex, ListView.Contain);
            list.forceActiveFocus();
        }
    }
    onClosed: { stop(); problem = ""; }
    objectName: "collectionDialog"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.space2XL * 24, (parent?.width ?? 720) - Theme.spaceXL)
    height: Math.min(Theme.space2XL * 20, (parent?.height ?? 600) - Theme.spaceXL)
    padding: Theme.spaceL
    modal: true
    focus: true
    closePolicy: Popup.CloseOnEscape
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusLarge
        border.color: Theme.outline
        border.width: 1
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceS
        RowLayout {
            Label {
                Layout.fillWidth: true
                color: Theme.mOnSurface
                font.pixelSize: Theme.fontLarge
                text: qsTr("Temporary collection")
                wrapMode: Text.Wrap
            }
            ToolbarButton {
                onClicked: basket.close()
                objectName: "collectionClose"
                compact: true
                symbol: "close"
                text: qsTr("Close")
            }
        }
        Label {
            Layout.fillWidth: true
            color: Theme.mOnSurfaceVariant
            //: %1 is the number of references in this window.
            text: qsTr("References: %1 · Kept until this window closes. Originals stay in place.").arg(basket.records.length)
            wrapMode: Text.Wrap
        }
        Label {
            Layout.fillWidth: true
            color: basket.problem || basket.broken.length ? Theme.error : Theme.mOnSurfaceVariant
            text: basket.problem || (basket.checking ? qsTr("Checking files…") :
                  basket.broken.length ? qsTr("Remove unavailable or replaced items to continue.") :
                  qsTr("Drop files on the collection button. Removing a reference keeps the original."))
            wrapMode: Text.Wrap
        }
        ReviewList {
            id: list
            markCurrent: true
            Keys.onReturnPressed: if (currentItem?.canReveal) currentItem.reveal()
            Keys.onEnterPressed: if (currentItem?.canReveal) currentItem.reveal()
            objectName: "collectionList"
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            model: basket.records
            ScrollBar.vertical: ScrollBar {}
            delegate: RowLayout {
                id: row
                readonly property bool canReveal: revealButton.enabled
                function reveal(): void { revealButton.click(); }
                required property var modelData
                required property int index
                readonly property bool missing: basket.broken.includes(index)
                width: list.width - Theme.spaceL
                Label {
                    objectName: "collectionPath" + row.index
                    Layout.fillWidth: true
                    font.family: Theme.fontFamily
                    textFormat: Text.PlainText
                    color: row.missing ? Theme.error : Theme.mOnSurface
                    //: %1 is a path whose original file could not be verified.
                    text: row.missing ? qsTr("Unavailable · %1").arg(Format.displayPath(row.modelData.uri)) :
                                        Format.displayPath(row.modelData.uri)
                    wrapMode: Text.WrapAnywhere
                }
                ToolbarButton {
                    id: revealButton
                    onClicked: {
                        const item = row.modelData;
                        const parentUri = basket.host.folder.parentLocation(item.uri);
                        if (!parentUri)
                            return;
                        const receipt = {uri: item.uri, index: row.index, scroll: Math.max(0, list.contentY - list.originY)};
                        basket.close();
                        basket.reveal({uri: item.uri, parentUri, snapshot: JSON.stringify([item])}, receipt);
                    }
                    objectName: "collectionReveal" + row.index
                    text: qsTranslate("SearchDialog", "Show in folder")
                    enabled: !basket.checking && !row.missing
                    symbol: "folder_open"
                    compact: true
                }
                ToolbarButton {
                    onClicked: {
                        basket.records = basket.records.filter((_, i) => i !== row.index);
                        basket.validate();
                    }
                    objectName: "collectionRemove" + row.index
                    text: qsTr("Remove from collection")
                    compact: true
                    symbol: "close"
                    enabled: !basket.checking
                }
            }
        }
        Flow {
            Layout.fillWidth: true
            spacing: Theme.spaceXS
            ToolbarButton {
                onClicked: {
                    if (basket.append(basket.host.activeFileView.selectionSourcesJson()))
                        basket.validate();
                    else
                        basket.problem = qsTr("Select local items. The collection holds up to 512 items.");
                }
                objectName: "collectionAdd"
                enabled: !basket.checking
                text: qsTr("Add selection")
            }
            ToolbarButton {
                onClicked: basket.validate()
                enabled: !basket.checking
                text: qsTr("Refresh")
            }
            ToolbarButton {
                onClicked: basket.validate("clipboard")
                objectName: "collectionClipboard"
                enabled: basket.ready
                text: qsTr("Copy")
            }
            ToolbarButton {
                onClicked: basket.validate("copy")
                objectName: "collectionCopy"
                enabled: basket.ready
                text: qsTr("Copy to…")
            }
            ToolbarButton {
                onClicked: basket.validate("archive")
                objectName: "collectionArchive"
                enabled: basket.ready && basket.archiveAvailable
                text: qsTr("Create TAR here")
            }
            ToolbarButton {
                onClicked: basket.validate("send")
                objectName: "collectionSend"
                enabled: basket.ready && !!basket.host.otherFileView
                text: qsTr("Send to other pane")
            }
        }
    }
    PasteJob {
        id: reader
        onDropFrozen: (request, frozen) => {
            if (request !== basket.serial || !basket.checking)
                return;
            if (basket.action === "add") {
                basket.cursor = -1;
                basket.action = "";
                if (!basket.append(frozen)) {
                    basket.problem = qsTr("Could not add the dropped files.");
                    basket.open();
                }
                return;
            }
            const observed = frozen ? JSON.parse(frozen)[0] : null;
            const source = basket.records[basket.cursor];
            if (!observed || observed.uri !== source.uri ||
                    JSON.stringify(observed.identity) !== JSON.stringify(source.identity))
                basket.broken = basket.broken.concat([basket.cursor]);
            ++basket.cursor;
            basket.advance();
        }
    }
}
