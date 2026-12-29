pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

Dialog {
    id: dialog
    required property var places
    property Item returnFocusItem
    property string bookmarkId: ""
    property bool submitted: false
    readonly property bool mirrorLocation: false
    readonly property bool pasteBusy: (bookmarkNamePaste ? bookmarkNamePaste.busy : false) || (
                                          bookmarkPathPaste ? bookmarkPathPaste.busy : false)
    readonly property bool pasteFailed: (bookmarkNamePaste ? bookmarkNamePaste.readError.length > 0
                                                             || bookmarkNamePaste.pasteRejected :
                                                             false) || (bookmarkPathPaste
                                                                        ? bookmarkPathPaste.readError.length
                                                                          > 0 || bookmarkPathPaste.pasteRejected :
                                                                          false)
    readonly property string accessibleName: title
    function showFor(uri, label, id) {
        if (places.busy)
            return;
        bookmarkId = id || "";
        path.text = uri;
        name.text = label || qsTr("Bookmark");
        submitted = false;
        open();
    }
    function submit() {
        if (places.busy || !name.text.trim().length || !path.text.length)
            return;
        submitted = true;
        if (bookmarkId.length)
            places.renameBookmark(bookmarkId, name.text);
        else
            places.addBookmark(path.text, name.text);
    }
    onOpened: {
        name.forceActiveFocus();
        name.selectAll();
    }
    onAboutToHide: {
        bookmarkNamePaste.invalidateScope();
        bookmarkPathPaste.invalidateScope();
    }
    onClosed: {
        bookmarkNamePaste.invalidateScope();
        bookmarkPathPaste.invalidateScope();
        if (returnFocusItem)
            returnFocusItem.forceActiveFocus();
    }
    objectName: "bookmarkEditor"
    title: bookmarkId.length ? qsTr("Rename bookmark") : qsTr("Add bookmark")
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.space2XL * 18, parent ? parent.width - Theme.space3XL : Theme.space2XL
                                                  * 18)

    padding: Theme.spaceL
    modal: true
    closePolicy: submitted && places.busy ? Popup.NoAutoClose : Popup.CloseOnEscape
                                            | Popup.CloseOnPressOutside

    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusLarge
        border.color: Theme.outline
        border.width: 1
    }
    header: Label {
        text: dialog.title
        color: Theme.mOnSurface
        font.bold: true
        padding: Theme.spaceL
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceM
        Label {
            text: qsTr("Name")
            color: Theme.mOnSurfaceVariant
        }
        TextField {
            id: name
            onAccepted: if (!inputMethodComposing)
                            dialog.submit()
            objectName: "bookmarkName"
            ContextMenu.menu: TextPasteMenu {
                editor: name
                policy: bookmarkNamePaste
            }
            Layout.fillWidth: true
            implicitHeight: Math.max(Theme.touchTargetSize, Theme.scaled(40))
            maximumLength: 256
            enabled: !dialog.places.busy
            Accessible.name: qsTr("Bookmark name")
            color: Theme.mOnSurface
            placeholderTextColor: Theme.mOnSurfaceVariant
            font.family: Theme.fontFamily
            font.pointSize: Theme.bodySmallPointSize
            padding: Theme.spaceS
            leftPadding: Theme.spaceM
            rightPadding: Theme.spaceM
            selectByMouse: true
            selectionColor: Theme.primaryContainer
            selectedTextColor: Theme.mOnPrimaryContainer
            background: Rectangle {
                color: Theme.surfaceContainer
                radius: Theme.radiusSmall
                border.width: name.activeFocus ? Theme.focusStrokeWidth : 1
                border.color: name.activeFocus ? Theme.focusRingColor : Theme.outline
            }
        }
        Label {
            text: qsTr("Location")
            color: Theme.mOnSurfaceVariant
        }
        TextField {
            id: path
            onAccepted: if (!inputMethodComposing)
                            dialog.submit()
            objectName: "bookmarkLocation"
            ContextMenu.menu: TextPasteMenu {
                editor: path
                policy: bookmarkPathPaste
            }
            Layout.fillWidth: true
            implicitHeight: Math.max(Theme.touchTargetSize, Theme.scaled(40))
            maximumLength: 16384
            readOnly: dialog.bookmarkId.length > 0
            enabled: !dialog.places.busy
            Accessible.name: qsTr("Bookmark location")
            color: Theme.mOnSurface
            placeholderTextColor: Theme.mOnSurfaceVariant
            font.family: Theme.fontFamily
            font.pointSize: Theme.bodySmallPointSize
            padding: Theme.spaceS
            leftPadding: Theme.spaceM
            rightPadding: Theme.spaceM
            selectByMouse: true
            selectionColor: Theme.primaryContainer
            selectedTextColor: Theme.mOnPrimaryContainer
            LayoutMirroring.enabled: dialog.mirrorLocation
            background: Rectangle {
                color: Theme.surfaceContainer
                radius: Theme.radiusSmall
                border.width: path.activeFocus ? Theme.focusStrokeWidth : 1
                border.color: path.activeFocus ? Theme.focusRingColor : Theme.outline
            }
        }
        TextPasteStatus {
            objectName: "bookmarkPasteStatus"
            busy: dialog.pasteBusy
            failed: dialog.pasteFailed
        }
        Label {
            Layout.fillWidth: true
            visible: dialog.places.error.length > 0
            text: qsTr(
                      "Could not save the bookmark. Check its name and location, or retry after checking bookmarks.toml. The previous bookmarks are kept.")
            wrapMode: Text.Wrap
            color: Theme.error
            Accessible.role: Accessible.AlertMessage
        }
        Label {
            objectName: "editorWriteStatus"
            Layout.fillWidth: true
            visible: dialog.submitted && dialog.places.busy
            text: dialog.places.editStopping ? qsTranslate("CopyDialog", "Cancelling…") :
                                               qsTranslate("PlacesSidebar", "Updating places…")
            color: Theme.mOnSurfaceVariant
            wrapMode: Text.Wrap
            Accessible.role: Accessible.AlertMessage
        }
        RowLayout {
            Layout.fillWidth: true
            Item {
                Layout.fillWidth: true
            }
            ToolbarButton {
                onClicked: dialog.submitted && dialog.places.busy ? dialog.places.cancelBookmarkEdit(
                                                                        ) : dialog.close()
                objectName: "cancelEditorWrite"
                text: qsTr("Cancel")
                symbol: "close"
                enabled: !dialog.places.busy || (dialog.submitted && dialog.places.editingBookmarks
                                                 && !dialog.places.editStopping)
            }
            ToolbarButton {
                onClicked: dialog.submit()
                objectName: "bookmarkSave"
                text: qsTr("Save")
                symbol: "check"
                enabled: !dialog.places.busy && name.text.trim().length > 0 && path.text.length > 0
            }
        }
    }
    Shortcut {
        onActivated: dialog.places.cancelBookmarkEdit()
        sequence: "Escape"
        autoRepeat: false
        enabled: dialog.visible && dialog.submitted && dialog.places.editingBookmarks
    }
    // REQ-UX-023: bookmark name and location fields use the product-owned
    // bounded async clipboard policy.
    FilenamePastePolicy {
        id: bookmarkNamePaste
        target: name
        plainText: true
    }
    FilenamePastePolicy {
        id: bookmarkPathPaste
        target: path
        plainText: true
    }
    Connections {
        function onBookmarkEditCancelled() {
            if (dialog.submitted) {
                dialog.submitted = false;
                Qt.callLater(() => {
                    if (dialog.visible && !dialog.places.busy)
                        name.forceActiveFocus();
                });
            }
        }
        function onBusyChanged() {
            if (dialog.submitted && !dialog.places.busy) {
                dialog.submitted = false;
                if (!dialog.places.error.length)
                    dialog.close();
            }
        }
        target: dialog.places
    }
}
