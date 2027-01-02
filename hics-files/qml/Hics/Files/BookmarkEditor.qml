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
    property string targetUri: ""
    property bool justPinned: false
    property string problem: ""
    readonly property var bindings: JSON.parse(places.entries || "[]").filter(
        row => row.uri === targetUri && row.bookmarkId)
    readonly property var current: bindings.find(row => row.bookmarkId === bookmarkId)
    property string proposedSection: ""
    readonly property string originalSection: current?.section || proposedSection
    readonly property string groupName: originalSection === String.fromCharCode(31) + "recent" ? qsTranslate("PlacesSidebar", "Recent")
        : originalSection === String.fromCharCode(31) + "devices" ? qsTranslate("PlacesSidebar", "Devices")
        : originalSection === String.fromCharCode(31) + "places" ? qsTranslate("PlacesSidebar", "Locations")
        : originalSection || qsTranslate("PlacesSidebar", "Bookmarks")
    readonly property string chosenSection: originalSection.startsWith(String.fromCharCode(31)) && sectionInput.text === groupName
                                            ? originalSection : sectionInput.text.trim()
    readonly property bool pasteBusy: (bookmarkNamePaste ? bookmarkNamePaste.busy : false) || (
                                          bookmarkSectionPaste ? bookmarkSectionPaste.busy : false)
    readonly property bool pasteFailed: (bookmarkNamePaste ? bookmarkNamePaste.readError.length > 0
                                                             || bookmarkNamePaste.pasteRejected :
                                                             false) || (bookmarkSectionPaste
                                                                        ? bookmarkSectionPaste.readError.length
                                                                          > 0 || bookmarkSectionPaste.pasteRejected :
                                                                          false)
    readonly property string accessibleName: title
    signal reveal(string rowId)
    function showFor(uri, label, id, fresh = false, proposed = "") {
        if (places.busy)
            return;
        targetUri = uri;
        proposedSection = proposed;
        bookmarkId = id || "";
        justPinned = fresh;
        details.checked = false;
        scroll.contentItem.contentY = scroll.contentItem.originY;
        name.text = label;
        sectionInput.text = originalSection.length ? groupName : "";
        problem = id || proposed.length ? "" : places.error;
        submitted = false;
        open();
    }
    readonly property bool canSubmit: !places.busy && targetUri.length > 0
                                      && !name.inputMethodComposing && !sectionInput.inputMethodComposing
                                      && !bookmarkNamePaste.confirmationBlocked && !bookmarkSectionPaste.confirmationBlocked
    function submit(copy = false) {
        if (!canSubmit)
            return;
        problem = "";
        submitted = true;
        places.bindBookmark(copy ? "" : bookmarkId, targetUri, name.text, chosenSection);
    }
    function remove() {
        if (places.busy || !bookmarkId)
            return;
        submitted = true;
        places.removeBookmark(bookmarkId);
    }
    onOpened: {
        name.forceActiveFocus();
        name.selectAll();
    }
    onAboutToHide: {
        bookmarkNamePaste.invalidateScope();
        bookmarkSectionPaste.invalidateScope();
    }
    onClosed: {
        bookmarkNamePaste.invalidateScope();
        bookmarkSectionPaste.invalidateScope();
        if (returnFocusItem)
            returnFocusItem.forceActiveFocus();
    }
    objectName: "bookmarkEditor"
    title: justPinned ? qsTr("Bookmark added") : bookmarkId.length ? qsTr("Edit bookmark") : qsTr("Add bookmark")
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.space2XL * 22, parent ? parent.width - Theme.space3XL : Theme.space2XL
                                                  * 22)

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
    contentItem: ScrollView {
        id: scroll
        clip: true
        contentWidth: availableWidth
        implicitHeight: Math.min(form.implicitHeight, Math.max(Theme.touchTargetSize * 2,
                                 (dialog.parent?.height ?? 600) - dialog.header.implicitHeight - 2 * dialog.padding - Theme.space3XL))
        ColumnLayout {
            FormFocus { viewport: scroll.contentItem }
            id: form
            width: scroll.availableWidth
            spacing: Theme.spaceM
            RowLayout {
                visible: !!dialog.current
                Layout.fillWidth: true
                Label {
                    Layout.fillWidth: true
                    objectName: "bookmarkMembership"
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    //: %1 is the user-defined bookmark group name.
                    text: dialog.current?.available === false ? qsTr("Unavailable · %1").arg(dialog.groupName)
                    //: %1 is the user-defined bookmark group name.
                                                             : qsTr("Already in %1").arg(dialog.groupName)
                    color: Theme.mOnSurface
                }
                ToolbarButton {
                    onClicked: {
                        const id = dialog.current.id;
                        dialog.close();
                        dialog.reveal(id);
                    }
                    objectName: "showBookmark"
                    text: qsTr("Show")
                    symbol: "visibility"
                    compact: dialog.width < Theme.scaled(430)
                    enabled: !dialog.places.busy
                }
                ToolbarButton {
                    onClicked: dialog.remove()
                    objectName: "removeBinding"
                    text: dialog.justPinned ? qsTr("Undo") : qsTranslate("PlacesSidebar", "Remove bookmark")
                    symbol: dialog.justPinned ? "undo" : "bookmark_remove"
                    compact: !dialog.justPinned || dialog.width < Theme.scaled(430)
                    enabled: !dialog.places.busy
                }
            }
            Label {
                text: qsTr("Name")
                color: Theme.mOnSurfaceVariant
            }
            TextField {
                id: name
                onAccepted: if (!inputMethodComposing)
                                dialog.submit()
                objectName: "bookmarkName"
                placeholderText: dialog.places.bookmarkTitle(dialog.targetUri)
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
                text: qsTr("Group")
                color: Theme.mOnSurfaceVariant
            }
            TextField {
                id: sectionInput
                onAccepted: if (!inputMethodComposing)
                                dialog.submit()
                objectName: "bookmarkSection"
                ContextMenu.menu: TextPasteMenu {
                    editor: sectionInput
                    policy: bookmarkSectionPaste
                }
                Layout.fillWidth: true
                implicitHeight: Math.max(Theme.touchTargetSize, Theme.scaled(40))
                maximumLength: 256
                placeholderText: qsTranslate("PlacesSidebar", "Bookmarks")
                enabled: !dialog.places.busy
                Accessible.name: qsTr("Group")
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
                    border.width: sectionInput.activeFocus ? Theme.focusStrokeWidth : 1
                    border.color: sectionInput.activeFocus ? Theme.focusRingColor : Theme.outline
                }
            }
            TextPasteStatus {
                objectName: "bookmarkPasteStatus"
                busy: dialog.pasteBusy
                failed: dialog.pasteFailed
            }
            Label {
                Layout.fillWidth: true
                objectName: "bookmarkProblem"
                visible: dialog.problem.length > 0
                text: dialog.problem === "duplicate" ? qsTr("This group already contains this location.")
                      : dialog.problem === "label" ? qsTr("Invalid name or group. Use up to 256 bytes without control characters.")
                      : dialog.problem === "limit" ? qsTr("The limit of 500 bookmarks has been reached.")
                      : qsTr("Could not save the bookmark. Check write access and try again.")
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
            Label {
                visible: details.checked
                objectName: "bookmarkLocation"
                Layout.fillWidth: true
                text: dialog.targetUri
                elide: Text.ElideMiddle
                textFormat: Text.PlainText
                color: Theme.mOnSurfaceVariant
            }
            RowLayout {
                Layout.fillWidth: true
                ToolbarButton {
                    id: details
                    objectName: "bookmarkDetails"
                    text: qsTranslate("CopyReportDialog", "Details")
                    symbol: "info"
                    compact: true
                    checkable: true
                }
                ToolbarButton {
                    id: copyBinding
                    onClicked: dialog.submit(true)
                    visible: !!dialog.current && dialog.chosenSection !== dialog.originalSection
                    enabled: dialog.canSubmit
                    objectName: "copyBinding"
                    text: qsTr("Also add to group")
                    symbol: "add"
                    compact: dialog.width < Theme.scaled(520)
                }
                Item {
                    Layout.fillWidth: true
                }
                ToolbarButton {
                    onClicked: dialog.submitted && dialog.places.busy ? dialog.places.cancelBookmarkEdit(
                                                                            ) : dialog.close()
                    objectName: "cancelEditorWrite"
                    text: dialog.submitted ? qsTr("Cancel") : qsTranslate("PropertiesDialog", "Close")
                    symbol: "close"
                    compact: dialog.width < Theme.scaled(440) || copyBinding.visible
                    enabled: !dialog.places.busy || (dialog.submitted && dialog.places.editingBookmarks
                                                     && !dialog.places.editStopping)
                }
                ToolbarButton {
                    onClicked: dialog.submit()
                    objectName: "bookmarkSave"
                    text: qsTr("Save")
                    symbol: "check"
                    compact: dialog.width < Theme.scaled(360)
                    enabled: dialog.canSubmit
                }
            }
        }
    }
    Shortcut {
        onActivated: dialog.places.cancelBookmarkEdit()
        sequence: "Escape"
        autoRepeat: false
        enabled: dialog.visible && dialog.submitted && dialog.places.editingBookmarks
    }
    // REQ-UX-023: bookmark name and group fields use the product-owned
    // bounded async clipboard policy.
    FilenamePastePolicy {
        id: bookmarkNamePaste
        target: name
        plainText: true
    }
    FilenamePastePolicy {
        id: bookmarkSectionPaste
        target: sectionInput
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
                dialog.problem = dialog.places.error;
                if (!dialog.problem.length || dialog.problem === "saved")
                    dialog.close();
            }
        }
        target: dialog.places
    }
}
