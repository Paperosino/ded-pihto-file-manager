pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

Dialog {
    id: editor

    required property var metadata
    required property Item trigger
    readonly property string accessibleName: qsTr("Change owner and group")
    readonly property bool pending: client.busy
    readonly property bool editing: prepared && !submitted
    property bool prepared: false
    property bool submitted: false
    property bool stopping: false
    property string uri
    property string identity
    signal refreshRequested

    function reveal(item) {
        if (!opened || !item.visible)
            return;
        const view = scroll.contentItem;
        const top = item.mapToItem(view.contentItem, 0, 0).y;
        if (top < view.contentY)
            view.contentY = Math.max(0, top - Theme.spaceS);
        else if (top + item.height > view.contentY + view.height)
            view.contentY = Math.max(0, Math.min(view.contentHeight, top + item.height
                                                 + Theme.spaceS) - view.height);
    }
    function dismiss() {
        if (pending) {
            if (stopping)
                return;
            stopping = true;
            client.cancel();
        } else {
            close();
        }
    }
    function submit() {
        if (!apply.enabled)
            return;
        uidPaste.invalidateScope();
        gidPaste.invalidateScope();
        client.start(uri, uid.text, gid.text, recursive.visible && recursive.checked);
        submitted = true;
        cancelButton.forceActiveFocus();
    }
    function outcome() {
        if (pending)
            return stopping ? qsTr("Stopping…") : qsTr("Waiting for authorization or changes…");
        switch (client.status) {
        case "success":
            return qsTr("Ownership changed.");
        case "partial":
            return qsTr("Some items could not be changed.");
        case "denied":
            return qsTr("Authorization denied.");
        case "cancelled":
            return qsTr("Stopped. Completed changes were kept.");
        case "limit":
            return qsTr("The traversal limit was reached. Some items were skipped.");
        case "unavailable":
            return qsTr("The ownership service is unavailable.");
        default:
            return qsTr("Could not change ownership. Check the file and account IDs.");
        }
    }

    onAboutToShow: {
        stopping = false;
        submitted = false;
        recursive.checked = false;
        uri = metadata.requestedUri;
        identity = metadata.ownershipIdentity;
        prepared = client.prepare(uri, identity);
        scroll.contentItem.contentY = 0;
    }
    onOpened: {
        if (editing)
            uid.forceActiveFocus();
        else
            cancelButton.forceActiveFocus();
    }
    onClosed: {
        uidPaste.invalidateScope();
        gidPaste.invalidateScope();
        uid.clear();
        gid.clear();
        prepared = false;
        if (pending)
            client.cancel();
        else
            client.reset();
        if (submitted && metadata.requestedUri === uri)
            refreshRequested();
        else if (trigger.visible)
            trigger.forceActiveFocus();
    }
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(530), parent ? parent.width - Theme.space2XL : Theme.scaled(530))
    height: Math.min(Theme.scaled(570), parent ? parent.height - Theme.space2XL : Theme.scaled(570))
    padding: Theme.spaceL
    modal: true
    closePolicy: pending ? Popup.NoAutoClose : Popup.CloseOnEscape
    font.family: Theme.fontFamily
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusDialog
        border.color: Theme.outline
        border.width: 1
    }
    header: Label {
        text: editor.accessibleName
        font.pixelSize: Theme.fontHeadline
        color: Theme.mOnSurface
        padding: Theme.spaceL
        bottomPadding: Theme.spaceS
        wrapMode: Text.Wrap
    }
    contentItem: ScrollView {
        id: scroll
        clip: true
        contentWidth: availableWidth
        ColumnLayout {
            width: scroll.availableWidth
            spacing: editor.height < editor.width ? Theme.spaceXS : Theme.spaceS
            Note {
                text: editor.metadata.displayName
            }
            Note {
                visible: !editor.submitted
                //: %1 is the current owner and group shown in Properties.
                text: qsTr("Current owner and group: %1").arg(editor.metadata.owner)
            }
            Note {
                text: qsTr(
                          "You may lose access. Special permissions and file capabilities may be cleared. Stopping does not undo changes.")
                padding: Theme.spaceM
                color: Theme.mOnErrorContainer
                background: Rectangle {
                    color: Theme.mErrorContainer
                    radius: Theme.radiusSmall
                }
            }
            Note {
                visible: editor.editing
                text: qsTr("Enter existing numeric IDs from 1 to 4294967294.")
            }
            Note {
                visible: editor.prepared
                text: uid.Accessible.name
            }
            AccountField {
                id: uid
                Keys.onReturnPressed: gid.forceActiveFocus()
                objectName: "ownershipUid"
                Accessible.name: qsTr("New owner (UID)")
                ContextMenu.menu: TextPasteMenu {
                    editor: uid
                    policy: uidPaste
                }
            }
            TextPasteStatus {
                policy: uidPaste
            }
            Note {
                visible: editor.prepared
                text: gid.Accessible.name
            }
            AccountField {
                id: gid
                objectName: "ownershipGid"
                Accessible.name: qsTr("New group (GID)")
                ContextMenu.menu: TextPasteMenu {
                    editor: gid
                    policy: gidPaste
                }
            }
            TextPasteStatus {
                policy: gidPaste
            }
            ToolbarButton {
                id: recursive
                onActiveFocusChanged: if (activeFocus)
                                          editor.reveal(recursive)
                objectName: "ownershipRecursive"
                visible: editor.prepared && editor.metadata.kind === 1
                enabled: editor.editing
                Layout.fillWidth: true
                wrapText: true
                checkable: true
                symbol: checked ? "check_box" : "check_box_outline_blank"
                text: qsTr("Include folder contents (100,000 items total)")
                Accessible.role: Accessible.CheckBox
                Accessible.checked: checked
            }
            Note {
                id: result
                onTextChanged: {
                    if (result.text && editor.opened) {
                        Qt.callLater(editor.reveal, result);
                        Accessible.announce(result.text);
                    }
                }
                objectName: "ownershipResult"
                visible: !editor.editing && !editor.pending
                text: {
                    if (editor.editing || editor.pending)
                        return "";
                    if (!editor.submitted || client.status === "unavailable")
                        return editor.outcome();
                    if (recursive.visible && recursive.checked) {
                        //: %1 is the outcome. Counts are changed, failed, visited and skipped.
                        return qsTr("%1\nChanged: %2. Errors: %3.\nVisited: %4. Skipped: %5.").arg(
                                    editor.outcome()).arg(client.changed).arg(client.failed).arg(
                                    client.visited).arg(client.skipped);
                    }
                    //: %1 is the outcome, %2 the count of changed items and %3 the error count.
                    return qsTr("%1\nChanged: %2. Errors: %3.").arg(editor.outcome()).arg(
                                client.changed).arg(client.failed);
                }
                Accessible.role: Accessible.AlertMessage
            }
        }
    }
    footer: RowLayout {
        // Keep progress and Stop together even when the form must scroll.
        BusyIndicator {
            Layout.leftMargin: Theme.spaceL
            Layout.bottomMargin: Theme.spaceM
            Layout.preferredWidth: Theme.space2XL
            Layout.preferredHeight: Theme.space2XL
            visible: editor.pending && !Theme.reducedMotion
            running: visible
            Accessible.ignored: true
        }
        Note {
            onTextChanged: {
                if (text && editor.opened)
                    Accessible.announce(text);
            }
            objectName: "ownershipProgress"
            visible: editor.pending
            Layout.leftMargin: Theme.reducedMotion ? Theme.spaceL : 0
            Layout.bottomMargin: Theme.spaceM
            text: editor.pending ? editor.outcome() : ""
            Accessible.role: Accessible.AlertMessage
        }
        Item {
            visible: !editor.pending
            Layout.fillWidth: true
        }
        ToolbarButton {
            id: cancelButton
            onClicked: editor.dismiss()
            objectName: "ownershipCancel"
            text: editor.pending ? qsTr("Stop") : editor.editing ? qsTr("Cancel") : qsTr("Close")
            Layout.bottomMargin: Theme.spaceM
            Layout.rightMargin: apply.visible ? 0 : Theme.spaceL
            wrapText: true
        }
        ToolbarButton {
            id: apply
            onClicked: editor.submit()
            objectName: "ownershipApply"
            Layout.rightMargin: Theme.spaceL
            Layout.bottomMargin: Theme.spaceM
            text: qsTr("Apply")
            symbol: "check"
            destructive: true
            wrapText: true
            visible: editor.editing
            enabled: editor.editing && uid.valid && gid.valid && !uidPaste.busy && !gidPaste.busy
                     && editor.uri === editor.metadata.requestedUri && editor.identity
                     === editor.metadata.ownershipIdentity
        }
    }
    Connections {
        function onRequestedUriChanged() {
            if (editor.visible && editor.uri !== editor.metadata.requestedUri)
                editor.dismiss();
        }
        target: editor.metadata
    }
    OwnershipClient {
        id: client
        onBusyChanged: {
            if (!busy && !editor.visible)
                client.reset();
        }
    }
    Shortcut {
        onActivated: editor.dismiss()
        sequence: "Escape"
        enabled: editor.opened && editor.pending
    }

    FilenamePastePolicy {
        id: uidPaste
        target: uid
        plainText: true
        blocked: !editor.editing
    }
    FilenamePastePolicy {
        id: gidPaste
        target: gid
        plainText: true
        blocked: !editor.editing
    }

    component Note: Label {
        Layout.fillWidth: true
        font.pixelSize: Theme.fontNormal
        color: Theme.mOnSurface
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
        Accessible.name: text
    }
    component AccountField: TextField {
        id: field
        readonly property bool valid: /^[1-9][0-9]{0,9}$/.test(text) && Number(text) < 4294967295 &&
                                      !inputMethodComposing
        onActiveFocusChanged: if (activeFocus)
                                  Qt.callLater(editor.reveal, field)
        visible: editor.prepared
        enabled: editor.editing
        inputMethodHints: Qt.ImhDigitsOnly
        Layout.fillWidth: true
        Layout.preferredHeight: Theme.scaled(Theme.touchTargetSize)
        font.pixelSize: Theme.fontLarger
        padding: Theme.small
        color: Theme.mOnSurface
        selectedTextColor: Theme.onSurface
        selectionColor: Theme.primaryContainer
        selectByMouse: true
        background: Rectangle {
            color: Theme.surfaceContainer
            radius: Theme.radiusSmall
            border.width: field.activeFocus ? Theme.focusStrokeWidth : 1
            border.color: field.activeFocus ? Theme.focusRingColor : Theme.outline
        }
    }
}
