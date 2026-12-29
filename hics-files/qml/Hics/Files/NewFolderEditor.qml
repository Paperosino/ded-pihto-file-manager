pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Native
import Hics.Files 1.0

Rectangle {
    id: editor
    required property var directoryModel
    property alias text: nameField.text
    property bool pasteRejected: false
    property bool clipboardReadFailed: false
    property real inputRevision: 0
    readonly property bool inputMethodComposing: nameField.inputMethodComposing
    readonly property point fieldCenter: {
        // Observe the local layout explicitly; supporting text changes the outer
        // height, but must not move the alignment reference below the name field.
        nameField.x;
        nameField.y;
        nameField.width;
        nameField.height;
        nameRow.x;
        nameRow.y;
        contents.x;
        contents.y;
        return nameField.mapToItem(editor, nameField.width / 2, nameField.height / 2);
    }
    readonly property real fieldHeight: nameField.height
    readonly property real fieldTop: fieldCenter.y - nameField.height / 2
    readonly property real fieldBottom: fieldCenter.y + nameField.height / 2
    property string templateKey: ""
    property string groupingSnapshot: ""
    property bool fileMode: false
    property bool renameMode: false
    property bool galleryPlacement: false
    // Captured by beginRename; preference changes never disturb an active draft.
    property bool renameSelectBasenameOnly: true
    property bool continuationPending: false
    property bool anchoredPlacement: true
    property real viewportHeight: 0
    property real viewportTop: 0
    property real viewportWidth: width
    property rect reservedActionRect: Qt.rect(0, 0, 0, 0)
    readonly property bool reservedActions: renameMode && reservedActionRect.width > 0
                                            && reservedActionRect.height > 0
    readonly property bool detachedActions: renameMode && (reservedActions || !actionsInline)
    readonly property point inlineActionPosition: {
        actionSlot.x;
        actionSlot.y;
        nameRow.x;
        nameRow.y;
        contents.x;
        contents.y;
        return actionSlot.mapToItem(editor, 0, 0);
    }
    property rect sourceEntryRect: Qt.rect(0, 0, 0, 0)
    readonly property real entryTop: sourceEntryRect.width > 0 ? sourceEntryRect.y - y : fieldTop
    readonly property real entryBottom: sourceEntryRect.width > 0 ? sourceEntryRect.y
                                                                    + sourceEntryRect.height - y :
                                                                    fieldBottom
    readonly property real actionBlockWidth: actionRow.width
    readonly property real actionBlockHeight: actionRow.height + (galleryPlacement ? 0 :
                                                                                     actionPurpose.implicitHeight
                                                                                     + Theme.spaceXS)
    readonly property bool actionsAbove: detachedActions && !reservedActions && y + entryTop
                                         - viewportTop >= actionBlockHeight + Theme.small
    readonly property bool actionsBelow: detachedActions && !reservedActions && !actionsAbove
                                         && viewportHeight - y - entryBottom >= actionBlockHeight
                                         + Theme.small
    readonly property bool actionsBeside: detachedActions && !reservedActions && !actionsAbove &&
                                          !actionsBelow
    readonly property real actionBlockY: reservedActions ? reservedActionRect.y - y + (
                                                               reservedActionRect.height
                                                               - actionBlockHeight) / 2 :
                                                           actionsAbove ? entryTop - Theme.small
                                                                          - actionBlockHeight :
                                                                          actionsBelow
                                                                          ? entryBottom
                                                                            + Theme.small : Math.max(
                                                                                viewportTop - y,
                                                                                Math.min(entryTop,
                                                                                         viewportHeight
                                                                                         - y - actionBlockHeight))
    readonly property real occupiedTop: detachedActions ? Math.min(0, entryTop, actionBlockY) : 0
    readonly property real occupiedBottom: detachedActions ? Math.max(contents.implicitHeight,
                                                                      entryBottom, actionBlockY
                                                                      + actionBlockHeight) :
                                                             contents.implicitHeight
    // A narrow caption must not reduce supporting text to a one-word column or
    // a strip above the card. Use free pane space beside the whole editing group.
    readonly property real supportGroupLeft: Math.min(x, sourceEntryRect.width > 0
                                                      ? sourceEntryRect.x : x, x + actionRow.x)
    readonly property real supportGroupRight: Math.max(x + width, sourceEntryRect.width > 0
                                                       ? sourceEntryRect.x + sourceEntryRect.width :
                                                         x + width, x + actionRow.x
                                                       + actionRow.width)
    readonly property real supportRoomLeft: Math.max(0, supportGroupLeft - Theme.small)
    readonly property real supportRoomRight: Math.max(0, viewportWidth - supportGroupRight
                                                      - Theme.small)
    readonly property bool supportOnRight: detachedActions && supportRoomRight >= Theme.spaceL * 10
    readonly property bool supportBeside: supportOnRight || (detachedActions && supportRoomLeft
                                                             >= Theme.spaceL * 10)
    readonly property real supportRoomAbove: Math.max(0, y + occupiedTop - viewportTop
                                                      - Theme.small)

    readonly property real supportRoomBelow: Math.max(0, viewportHeight - y - occupiedBottom
                                                      - Theme.small)
    readonly property bool supportAbove: renameMode && supportScroll.implicitHeight
                                         > supportRoomBelow && supportRoomAbove > supportRoomBelow
    readonly property real preferredRenameWidth: Math.min(Theme.spaceL * 24, Math.max(Theme.spaceL
                                                                                      * 10, nameMeasure.advanceWidth
                                                                                      + Theme.spaceL
                                                                                      * 2)) + actionRow.implicitWidth
                                                 + Theme.small
    readonly property bool actionsInline: !renameMode || (!reservedActions && width >= Theme.spaceL
                                                          * 10 + actionRow.implicitWidth
                                                          + Theme.small)
    property var renameSubmissionAdmission: null
    property string targetUri: ""
    property var submittedSelection: null
    readonly property bool nameOwnsFocus: nameField.activeFocus
    readonly property bool hasNameSelection: nameField.selectionStart < nameField.selectionEnd
    // ContextMenu.menu is deferred: inspecting it during component construction
    // would instantiate the menu before the field has completed construction.
    property var textMenuInstance: null
    readonly property bool nativeMenuVisible: textMenuInstance !== null && textMenuInstance.visible
    property var outsideFocusAdmission: null
    signal cancelRequested
    signal synchronousRenameRejected
    function discardSubmittedSelection() {
        submittedSelection = null;
        if (errorFocus)
            errorFocus.stop();
    }
    function containsEditingPoint(scenePosition) {
        // Detached actions and support are separate surfaces; gaps remain outside.
        for (const item of [nameField, fieldPurpose, actionRow, actionSurface, supportScroll]) {
            if (!item.visible)
                continue;
            const p = item.mapFromItem(null, scenePosition.x, scenePosition.y);
            if (p.x >= 0 && p.y >= 0 && p.x < item.width && p.y < item.height)
                return true;
        }
        return false;
    }
    function selectionSnapshot() {
        return {
            owner: directoryModel,
            target: targetUri,
            text: nameField.text,
            cursor: nameField.cursorPosition,
            start: nameField.selectionStart,
            end: nameField.selectionEnd
        };
    }
    function focusExisting() {
        nameField.forceActiveFocus();
    }
    function restoreRenameSelection() {
        const saved = submittedSelection;
        if (!renameMode || !visible || directoryModel.creatingDirectory ||
                !directoryModel.creationError.length || nameField.readOnly
                || nameField.inputMethodComposing || !saved || saved !== submittedSelection
                || saved.owner !== directoryModel || saved.target !== targetUri || saved.text
                !== nameField.text)
            return;
        let focusOwner = editor.Window.window ? editor.Window.window.activeFocusItem : null;
        while (focusOwner && focusOwner !== editor)
            focusOwner = focusOwner.parent;
        if (focusOwner !== editor && (!outsideFocusAdmission || !outsideFocusAdmission()))
            return;
        nameField.forceActiveFocus();
        // Qt 6.12 emits readOnlyChanged after its cursor reset. Restore here,
        // before the first error frame, including the selection's active edge.
        if (saved.start === saved.end)
            nameField.cursorPosition = saved.cursor;
        else if (saved.cursor === saved.start)
            nameField.select(saved.end, saved.start);
        else
            nameField.select(saved.start, saved.end);
        discardSubmittedSelection();
    }
    function focusAfterError() {
        if (renameMode)
            restoreRenameSelection();
        else
            errorFocus.restart();
    }
    function selectNameAll() {
        // Qt 6.12 undo can leave its internal selection cache inconsistent with
        // the public range. Reset it before requesting the full selection.
        nameField.deselect();
        nameField.selectAll();
    }
    function focusName() {
        discardSubmittedSelection();
        nameField.forceActiveFocus();
        const end = renameMode && renameSelectBasenameOnly && !directoryModel.renameDirectory
              ? nameField.text.lastIndexOf(".") : -1;
        if (end > 0) {
            nameField.deselect();
            nameField.select(0, end);
        } else
            selectNameAll();
    }
    function submit(direction = 0, savedSelection = null) {
        if (filenamePaste.confirmationBlocked || directoryModel.volumeReadOnly
                || directoryModel.creatingDirectory || continuationPending
                || nameField.inputMethodComposing)
            return;
        if (renameMode) {
            // Admission can synchronously make the field read-only. Capture the
            // active selection edge before Qt resets its cursor for that change.
            const selection = savedSelection || selectionSnapshot();
            if (renameSubmissionAdmission && !renameSubmissionAdmission(direction, savedSelection
                                                                        !== null))
                return;
            errorFocus.stop();
            submittedSelection = selection;
            const owner = directoryModel;
            owner.renameEntry(nameField.text);
            // Repeating the same validation error emits no changed signal.
            // Only the still-current submission may recover its field state.
            if (submittedSelection === selection && renameMode && visible && directoryModel
                    === owner && targetUri === selection.target && !owner.creatingDirectory
                    && owner.creationError.length) {
                synchronousRenameRejected();
                focusAfterError();
            }
        } else if (!fileMode && groupingSnapshot.length) {
            if (directoryModel.groupIntoFolder(groupingSnapshot, nameField.text))
                cancelRequested();
            else
                focusAfterError();
        } else if (fileMode && templateKey.length)
            directoryModel.createFromTemplate(templateKey, nameField.text);
        else if (fileMode)
            directoryModel.createFile(nameField.text);
        else
            directoryModel.createDirectory(nameField.text);
    }
    onDirectoryModelChanged: {
        if (filenamePaste)
            filenamePaste.invalidateScope();
        discardSubmittedSelection();
        pasteRejected = false;
        clipboardReadFailed = false;
    }
    onTargetUriChanged: {
        if (filenamePaste)
            filenamePaste.invalidateScope();
        discardSubmittedSelection();
        pasteRejected = false;
        clipboardReadFailed = false;
    }
    onRenameModeChanged: {
        if (filenamePaste)
            filenamePaste.invalidateScope();
        discardSubmittedSelection();
        pasteRejected = false;
        clipboardReadFailed = false;
    }
    onVisibleChanged: {
        if (filenamePaste)
            filenamePaste.invalidateScope();
        if (!visible) {
            pasteRejected = false;
            discardSubmittedSelection();
            if (textMenuInstance && textMenuInstance.visible)
                textMenuInstance.close();
        }
    }
    height: renameMode ? (reservedActions && !anchoredPlacement ? occupiedBottom :
                                                                  contents.implicitHeight) :
                         contents.implicitHeight + Theme.small * 2 + (supportScroll.visible
                                                                      ? Theme.small
                                                                        + supportScroll.height : 0)
    color: renameMode && anchoredPlacement ? "transparent" : Theme.surfaceContainerHigh
    radius: Theme.radiusMedium
    border.width: renameMode && anchoredPlacement ? 0 : 1
    border.color: Theme.outline
    FilenamePastePolicy {
        id: filenamePaste
        onReadFailed: editor.clipboardReadFailed = true
        onBusyChanged: if (busy)
                           editor.clipboardReadFailed = false
        onRejected: editor.pasteRejected = true
        onAdjusted: editor.pasteRejected = false
        target: nameField
        inputRevision: editor.inputRevision
        escaped: editor.renameMode && editor.directoryModel.renameEscaped
        blocked: editor.directoryModel.creatingDirectory || editor.continuationPending
    }
    TextMetrics {
        id: nameMeasure
        font: nameField.font
        text: nameField.text
    }
    Timer {
        id: errorFocus
        onTriggered: {
            if (editor.renameMode || !editor.visible || editor.directoryModel.creatingDirectory ||
                    !editor.directoryModel.creationError.length || nameField.inputMethodComposing)
                return;
            nameField.forceActiveFocus();
        }
        interval: 0
    }
    ColumnLayout {
        id: contents
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.margins: editor.renameMode ? 0 : Theme.small
        spacing: Theme.small
        GridLayout {
            id: nameRow
            columns: editor.renameMode ? (editor.actionsInline ? 2 : 1) : 3
            columnSpacing: Theme.small
            rowSpacing: Theme.spaceXS
            Layout.fillWidth: true
            MaterialIcon {
                visible: !editor.renameMode
                symbol: editor.renameMode ? "edit" : editor.fileMode ? "note_add" :
                                                                       "create_new_folder"
                color: Theme.primary
            }
            TextField {
                id: nameField
                readonly property bool filenameClipboardPending: filenamePaste.confirmationBlocked
                function submit() {
                    if (!inputMethodComposing)
                        editor.submit();
                }
                onReadOnlyChanged: if (!readOnly)
                                       editor.restoreRenameSelection()
                ContextMenu.onRequested: editor.textMenuInstance = nameField.ContextMenu.menu
                onTextEdited: {
                    editor.discardSubmittedSelection();
                    editor.pasteRejected = false;
                    editor.clipboardReadFailed = false;
                }
                // §9's commit-and-next applies only to the name field. Other
                // editor controls retain their normal form traversal (VIS-118).
                Keys.onPressed: event => {
                    if (!inputMethodComposing && event.matches(StandardKey.SelectAll)) {
                        editor.selectNameAll();
                        event.accepted = true;
                    } else
                        event.accepted = false;
                }
                Keys.onTabPressed: event => {
                    if (!editor.renameMode || inputMethodComposing) {
                        event.accepted = false;
                        return;
                    }
                    event.accepted = true;
                    if (!event.isAutoRepeat)
                        editor.submit(event.modifiers & Qt.ShiftModifier ? -1 : 1);
                }
                Keys.onBacktabPressed: event => {
                    if (!editor.renameMode || inputMethodComposing) {
                        event.accepted = false;
                        return;
                    }
                    event.accepted = true;
                    if (!event.isAutoRepeat)
                        editor.submit(-1);
                }
                Keys.onReturnPressed: event => {
                    if (event.isAutoRepeat) {
                        event.accepted = true;
                        return;
                    }
                    if (inputMethodComposing) {
                        event.accepted = false;
                        return;
                    }
                    submit();
                    event.accepted = true;
                }
                Keys.onEnterPressed: event => {
                    if (event.isAutoRepeat) {
                        event.accepted = true;
                        return;
                    }
                    if (inputMethodComposing) {
                        event.accepted = false;
                        return;
                    }
                    submit();
                    event.accepted = true;
                }
                Keys.onEscapePressed: event => {
                    if (inputMethodComposing) {
                        event.accepted = false;
                        return;
                    }
                    if (!editor.directoryModel.creatingDirectory)
                        editor.cancelRequested();
                    event.accepted = true;
                }
                objectName: "newFolderName"
                Layout.fillWidth: true
                Layout.minimumWidth: editor.renameMode ? 0 : Theme.scaled(100)
                implicitHeight: Math.max(Theme.touchTargetSize, Theme.scaled(40))
                enabled: editor.renameMode || !editor.directoryModel.creatingDirectory
                readOnly: editor.renameMode && (editor.directoryModel.creatingDirectory
                                                || editor.continuationPending)
                selectByMouse: true
                ContextMenu.menu: HicsMenu {
                    objectName: "renameTextContextMenu"
                    popupType: Popup.Item
                    exitFocusTarget: nameField
                    HicsMenuItem {
                        onTriggered: nameField.undo()
                        objectName: "renameTextUndoAction"
                        text: qsTr("Undo")
                        symbol: "undo"
                        enabled: !nameField.readOnly && nameField.canUndo
                    }
                    HicsMenuItem {
                        onTriggered: nameField.redo()
                        objectName: "renameTextRedoAction"
                        text: qsTr("Redo")
                        symbol: "redo"
                        enabled: !nameField.readOnly && nameField.canRedo
                    }
                    MenuSeparator {}
                    HicsMenuItem {
                        onTriggered: filenamePaste.cut()
                        objectName: "renameTextCutAction"
                        text: qsTr("Cut", "verb")
                        symbol: "content_cut"
                        enabled: !nameField.readOnly && editor.hasNameSelection
                    }
                    HicsMenuItem {
                        onTriggered: filenamePaste.copy()
                        objectName: "renameTextCopyAction"
                        text: qsTr("Copy")
                        symbol: "content_copy"
                        enabled: editor.hasNameSelection
                    }
                    HicsMenuItem {
                        onTriggered: filenamePaste.paste()
                        objectName: "renameTextPasteAction"
                        text: qsTr("Paste")
                        symbol: "content_paste"
                        enabled: !nameField.readOnly && nameField.canPaste
                    }
                    HicsMenuItem {
                        onTriggered: nameField.remove(nameField.selectionStart,
                                                      nameField.selectionEnd)
                        objectName: "renameTextDeleteAction"
                        text: qsTr("Delete")
                        symbol: "delete"
                        enabled: !nameField.readOnly && editor.hasNameSelection
                    }
                    MenuSeparator {}
                    HicsMenuItem {
                        onTriggered: editor.selectNameAll()
                        objectName: "renameTextSelectAllAction"
                        text: qsTr("Select all")
                        symbol: "select_all"
                        enabled: nameField.length > 0
                    }
                }
                color: Theme.mOnSurface
                selectionColor: Theme.primaryContainer
                selectedTextColor: Theme.mOnPrimaryContainer
                placeholderTextColor: Theme.mOnSurfaceVariant
                placeholderText: editor.renameMode ? qsTr("New name") : editor.fileMode ? qsTr(
                                                                                              "New file name") :
                                                                                          qsTr("New folder name")
                Accessible.name: editor.renameMode ? qsTr("Object name") : editor.fileMode ? qsTr(
                                                                                                 "New file name") :
                                                                                             qsTr("New folder name")
                background: Rectangle {
                    color: Theme.surfaceContainer
                    radius: Theme.radiusSmall
                    border.width: nameField.activeFocus ? Theme.focusStrokeWidth : 1
                    border.color: editor.directoryModel.creationError.length ? Theme.error :
                                                                               nameField.activeFocus
                                                                               ? Theme.focusRingColor :
                                                                                 Theme.mOutline
                    Label {
                        id: fieldPurpose
                        objectName: "renameFieldPurpose"
                        visible: editor.renameMode && (!editor.detachedActions
                                                       || editor.galleryPlacement)
                        x: editor.galleryPlacement ? nameField.leftPadding - leftPadding :
                                                     Theme.small
                        y: -implicitHeight / 2
                        text: editor.galleryPlacement ? qsTr("Name") : qsTr("Object name")
                        color: editor.directoryModel.creationError.length ? Theme.error :
                                                                            nameField.activeFocus
                                                                            ? Theme.primary :
                                                                              Theme.mOnSurfaceVariant
                        font.pixelSize: Theme.fontSmall
                        leftPadding: Theme.small
                        rightPadding: Theme.small
                        background: Rectangle {
                            color: Theme.surfaceContainer
                        }
                    }
                }
            }
            Item {
                id: actionSlot
                visible: !editor.detachedActions
                implicitWidth: actionRow.implicitWidth
                implicitHeight: actionRow.implicitHeight
                Layout.alignment: Qt.AlignVCenter
            }
        }
    }
    Rectangle {
        id: actionSurface
        objectName: "renameActionSurface"
        x: actionRow.x
        y: editor.actionBlockY
        width: actionRow.width
        height: editor.actionBlockHeight
        visible: editor.detachedActions
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusSmall
    }
    Label {
        id: actionPurpose
        visible: editor.detachedActions && !editor.galleryPlacement
        x: actionRow.x
        y: editor.actionBlockY
        width: actionRow.width
        text: qsTr("Object name")
        color: editor.directoryModel.creationError.length ? Theme.error : Theme.mOnSurfaceVariant
        font.pixelSize: Theme.fontSmall
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.Wrap
    }
    RowLayout {
        id: actionRow
        // Actions may be wider than an icon caption. They never size the field.
        x: editor.reservedActions ? Math.max(editor.reservedActionRect.x - editor.x, Math.min(
                                                 editor.fieldCenter.x - width / 2,
                                                 editor.reservedActionRect.x
                                                 + editor.reservedActionRect.width - editor.x
                                                 - width)) : editor.detachedActions
                                    ? editor.actionsBeside && editor.sourceEntryRect.width > 0
                                      ? editor.sourceEntryRect.x + editor.sourceEntryRect.width
                                        + Theme.small + width <= editor.viewportWidth
                                        ? editor.sourceEntryRect.x + editor.sourceEntryRect.width
                                          + Theme.small - editor.x : editor.sourceEntryRect.x
                                          - Theme.small - width - editor.x : Math.max(-editor.x,
                                                                                      Math.min(editor.fieldCenter.x
                                                                                               - width / 2,
                                                                                               editor.viewportWidth
                                                                                               - editor.x
                                                                                               - width)) :
                                          editor.inlineActionPosition.x
        y: editor.detachedActions ? editor.actionBlockY + (editor.galleryPlacement ? 0 :
                                                                                     actionPurpose.implicitHeight
                                                                                     + Theme.spaceXS) :
                                    editor.inlineActionPosition.y
        width: implicitWidth
        height: implicitHeight
        spacing: Theme.spaceXS
        ToolbarButton {
            onClicked: editor.submit()
            objectName: "createFolderConfirm"
            text: editor.renameMode ? qsTr("Rename") : editor.fileMode ? qsTr("Create file") : qsTr(
                                                                             "Create folder")

            symbol: "check"
            compact: true
            enabled: !filenamePaste.confirmationBlocked && !editor.directoryModel.volumeReadOnly &&
                     !editor.directoryModel.creatingDirectory && !editor.continuationPending
                     && nameField.text.length > 0
        }
        ToolbarButton {
            onClicked: editor.cancelRequested()
            objectName: "createFolderCancel"
            text: editor.renameMode ? qsTr("Discard rename") : editor.fileMode ? qsTr(
                                                                                     "Discard file creation") :
                                                                                 qsTr("Discard folder creation")
            symbol: "close"
            compact: true
            enabled: !editor.directoryModel.creatingDirectory
        }
    }
    ScrollView {
        id: supportScroll
        objectName: "renameSupportScroll"
        visible: (editor.renameMode && editor.directoryModel.renameEscaped) || filenamePaste.busy
                 || editor.clipboardReadFailed || editor.pasteRejected
                 || editor.directoryModel.creatingDirectory || editor.continuationPending
                 || editor.directoryModel.creationError.length > 0
        x: editor.supportBeside ? editor.supportOnRight ? editor.supportGroupRight + Theme.small
                                                          - editor.x : editor.supportGroupLeft
                                                          - Theme.small - width - editor.x :
                                                          editor.detachedActions ? Math.max(
                                                                                       -editor.x,
                                                                                       Math.min(0,
                                                                                                editor.viewportWidth
                                                                                                - editor.x
                                                                                                - width)) :
                                                                                   editor.renameMode
                                                                                   ? 0 : Theme.small
        width: editor.supportBeside ? Math.min(editor.preferredRenameWidth, editor.supportOnRight
                                               ? editor.supportRoomRight : editor.supportRoomLeft) :
                                      editor.detachedActions ? Math.max(editor.width, Math.min(
                                                                            editor.viewportWidth,
                                                                            editor.preferredRenameWidth)) :
                                                               editor.width - (editor.renameMode
                                                                               ? 0 : Theme.small
                                                                                 * 2)
        padding: editor.renameMode ? Theme.small : 0
        // Basic/Fusion/Material put the bar over the control's right edge. Keep
        // its actual width reserved even while hidden, so wrapping cannot toggle it.
        rightPadding: editor.renameMode ? Theme.small + supportScroll.ScrollBar.vertical.width : 0
        implicitHeight: supportContents.implicitHeight + topPadding + bottomPadding
        height: !visible ? 0 : editor.supportBeside ? Math.min(implicitHeight, Math.max(0,
                                                                                        editor.viewportHeight
                                                                                        - editor.viewportTop)) :
                                                      editor.renameMode ? Math.min(implicitHeight,
                                                                                   editor.supportAbove
                                                                                   ? editor.supportRoomAbove :
                                                                                     editor.supportRoomBelow) :
                                                                          implicitHeight
        y: editor.supportBeside ? Math.max(editor.viewportTop, Math.min(editor.y + editor.entryTop,
                                                                        editor.viewportHeight
                                                                        - height)) - editor.y :
                                  editor.supportAbove ? editor.occupiedTop - height - Theme.small :
                                                        editor.occupiedBottom + Theme.small + (
                                                            editor.renameMode ? 0 : Theme.small)
        clip: true
        contentWidth: availableWidth
        contentHeight: supportContents.implicitHeight
        ScrollBar.horizontal.policy: ScrollBar.AlwaysOff
        background: Rectangle {
            visible: editor.renameMode
            color: Theme.surfaceContainerHigh
            radius: Theme.radiusSmall
        }
        ColumnLayout {
            id: supportContents
            width: supportScroll.availableWidth
            spacing: Theme.small
            Label {
                objectName: "filenameClipboardBusy"
                Layout.fillWidth: true
                visible: filenamePaste.busy
                text: qsTr("Reading clipboard…")
                color: Theme.mOnSurfaceVariant
                wrapMode: Text.Wrap
            }
            Label {
                objectName: "filenameClipboardReadError"
                Layout.fillWidth: true
                visible: editor.clipboardReadFailed
                text: qsTr("Could not read clipboard. Try copying the text again.")
                color: Theme.error
                wrapMode: Text.Wrap
                Accessible.role: Accessible.AlertMessage
            }
            Label {
                objectName: "filenamePasteError"
                Layout.fillWidth: true
                visible: editor.pasteRejected
                text: qsTr(
                          "Paste needs complete byte escapes. Select the complete escape sequence or correct the byte name first.")
                textFormat: Text.PlainText
                color: Theme.error
                wrapMode: Text.Wrap
                Accessible.role: Accessible.AlertMessage
            }
            Label {
                objectName: "byteRenameHint"
                Layout.fillWidth: true
                visible: editor.renameMode && editor.directoryModel.renameEscaped &&
                         !editor.directoryModel.creatingDirectory &&
                         !editor.directoryModel.creationError.length
                //: %1, %2 and %3 are literal byte escape examples. Preserve their order.
                text: qsTr(
                          "Byte name: %1 — one byte, %2 — newline, %3 — backslash. Escape sequences keep the original bytes.").arg(
                          "\\xHH").arg("\\n").arg("\\\\")
                textFormat: Text.PlainText
                color: Theme.mOnSurfaceVariant
                wrapMode: Text.Wrap
            }
            Label {
                wrapMode: Text.Wrap
                Layout.fillWidth: true
                visible: (editor.directoryModel.creatingDirectory || editor.continuationPending) &&
                         !editor.directoryModel.creationError.length
                text: editor.renameMode ? qsTr("Renaming…") : editor.fileMode ? qsTr(
                                                                                    "Creating file…") :
                                                                                qsTr("Creating folder…")
                color: Theme.mOnSurfaceVariant
            }
            Label {
                objectName: "renameInlineError"
                Layout.fillWidth: true
                visible: editor.directoryModel.creationError.length > 0
                text: editor.directoryModel.creationError
                textFormat: Text.PlainText
                color: Theme.error
                wrapMode: Text.Wrap
                Accessible.role: Accessible.AlertMessage
            }
        }
    }
}
