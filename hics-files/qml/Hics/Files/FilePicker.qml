pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

// A picker owns its own FolderModel. Only the host acts on the frozen result.
Dialog {
    id: dialog
    property int mode: FilePicker.OpenFile
    property bool localOnly: false
    // The host owns authentication and connection lifetime. Borrow a dedicated session.
    property StorageModel remoteModel: null
    readonly property bool network: !!remoteModel && !localOnly
    readonly property var listing: network && remoteModel.remote ? JSON.parse(remoteModel.remote) :
                                                                   null

    property var remoteRows: []
    property string pendingStart: ""
    property bool startFailed: false
    property int startSteps: 0
    readonly property int selectionCount: network ? remoteRows.length : picker.selectedCount
    readonly property bool inArchive: picker.location.startsWith("archive://")
    readonly property bool inVirtualFolder: inArchive || picker.location.startsWith("search://")
    readonly property string currentUri: network ? (settled && !startFailed && listing
                                                    ? remoteModel.pickerUri(-1) : "") :
                                                   inVirtualFolder ? (localOnly ? "" :
                                                                                  picker.location) :
                                                                     picker.canonicalLocation(
                                                                         picker.location)
    property string category: ""
    property string startDirectory: ""
    property string controlPrefix: "picker"
    property bool confirmationAllowed: true
    property Item returnFocusItem
    property string confirmText: foldersOnly ? qsTr("Select folder") : qsTr("Open")
    property string accessibleName: foldersOnly ? qsTr("Select folder") : qsTr("Choose files")
    readonly property bool foldersOnly: mode === FilePicker.SelectFolder
    readonly property FolderModel destination: picker
    property bool pathEdited: false
    property string previousFolder: ""
    readonly property bool settled: network ? !pendingStart && !remoteModel.busy &&
                                              !remoteModel.waiting : !picker.busy &&
                                              !picker.refreshing && !picker.sorting
    signal picked(var uris, string sources)
    enum Mode {
        SelectFolder,
        OpenFile,
        OpenFiles
    }
    function advanceStart() {
        if (!opened || !network || !pendingStart || remoteModel.busy)
            return;
        const status = remoteModel.failure || startSteps >= 129 ? -1 : remoteModel.pickerStep(
                                                                      pendingStart);


        if (status === 1 && remoteModel.busy) {
            ++startSteps;
            return;
        }
        startFailed = status !== 0;
        pendingStart = "";
    }
    function navigate(path, enterContainer = false) {
        if (destinationInput.inputMethodComposing || destinationPaste.confirmationBlocked)
            return;
        picker.clearSelection();
        if (localOnly && (enterContainer || path.startsWith("archive://") || path.startsWith(
                              "search://"))) {
            pathEdited = true;
            destinationInput.text = path;
            return;
        }
        pathEdited = !((enterContainer || path.startsWith("archive://")) && !localOnly ? picker.openPickerArchive(
                                                                                             path, enterContainer) :
                                                                                         picker.openDirectory(
                                                                                             path));
        if (!pathEdited)
            destinationInput.text = picker.location;
    }
    function activate(row, toggle) {
        if (!settled || row < 0)
            return;
        if (network) {
            const item = listing?.items[row];
            if (!item || !currentUri.length)
                return;
            if (item.folder)
                remoteModel.visit(row);
            else if (!foldersOnly && remoteModel.pickerUri(row)) {
                if (mode !== FilePicker.OpenFiles || !toggle)
                    remoteRows = [row];
                else if (remoteRows.includes(row))
                    remoteRows = remoteRows.filter(i => i !== row);
                else if (remoteRows.length < 10000)
                    remoteRows = remoteRows.concat([row]);
            }
            return;
        }
        if (picker.isDirectoryRow(row)) {
            pathEdited = false;
            picker.clearSelection();
            picker.openRow(row);
        } else if (!foldersOnly && picker.isFileRow(row)) {
            picker.selectRow(row, mode === FilePicker.OpenFiles && toggle ? 1 : 0);
        }
    }
    function submit() {
        if (!confirmButton.enabled || !opened)
            return;
        if (network) {
            const result = foldersOnly ? [currentUri] : [];
            let size = 0;
            if (!foldersOnly) {
                for (const index of remoteRows.slice().sort((a, b) => a - b)) {
                    const address = remoteModel.pickerUri(index);
                    size += address.length;
                    if (!address || size > 4 * 1024 * 1024)
                        return;
                    result.push(address);
                }
            }
            if (!result.length || !currentUri)
                return;
            picked(result, "[]");
            close();
            return;
        }
        const folder = currentUri;
        const sources = foldersOnly || inArchive ? "[]" : picker.selectedSourcesJson();
        const uris = foldersOnly ? [folder] : JSON.parse(picker.selectedUrisJson() || "[]");
        if (!folder || !sources || !uris.length || (!foldersOnly && uris.length
                                                    !== picker.selectedCount))
            return;
        if (!foldersOnly && !inArchive && JSON.parse(sources).length !== uris.length)
            return;
        if (!inVirtualFolder)
            picker.rememberPickerFolder(category);
        picked(uris, sources);
        close();
    }
    onRemoteModelChanged: if (visible)
                              reject()
    onOpened: {
        pathEdited = false;
        picker.clearSelection();
        remoteRows = [];
        if (network) {
            previousFolder = "";
            startSteps = 0;
            startFailed = false;
            pendingStart = startDirectory;
            advanceStart();
            cancelButton.forceActiveFocus();
            return;
        }
        previousFolder = picker.pickerFolder(category);
        if (startDirectory.length)
            navigate(startDirectory);
        else if (previousFolder.length)
            picker.restoreDirectory(previousFolder);
        else
            picker.goHome();
        if (!pathEdited)
            destinationInput.text = picker.location;
        cancelButton.forceActiveFocus();
    }
    onAboutToHide: {
        pendingStart = "";
        destinationPaste.invalidateScope();
    }
    onClosed: {
        destinationPaste.invalidateScope();
        picker.stopWatching();
        if (returnFocusItem)
            returnFocusItem.forceActiveFocus();
    }

    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(560, parent ? parent.width - 32 : 560)
    height: Math.min(520, parent ? parent.height - 32 : 520)
    padding: Theme.space2XL
    modal: true
    focus: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside

    font.family: Theme.fontFamily
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.blobLargeRadius
        border.width: 1
        border.color: Theme.outline
    }
    header: Label {
        text: dialog.accessibleName
        textFormat: Text.PlainText
        elide: Text.ElideRight
        font.pixelSize: Theme.fontLarge
        color: Theme.mOnSurface
        padding: Theme.space2XL
        bottomPadding: Theme.spaceM
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceM
        RowLayout {
            Layout.fillWidth: true
            spacing: Theme.spaceS
            visible: !dialog.network
            TextField {
                id: destinationInput
                onTextEdited: dialog.pathEdited = true
                onAccepted: dialog.navigate(text)
                objectName: dialog.controlPrefix + "DestinationInput"
                ContextMenu.menu: TextPasteMenu {
                    editor: destinationInput
                    policy: destinationPaste
                }
                Layout.fillWidth: true
                implicitHeight: Math.max(Theme.touchTargetSize, Theme.scaled(40))
                placeholderText: qsTr("Folder path")
                placeholderTextColor: Theme.mOnSurfaceVariant
                Accessible.name: qsTr("Folder path")
                selectByMouse: true
                color: Theme.mOnSurface
                selectedTextColor: Theme.mOnPrimaryContainer
                selectionColor: Theme.primaryContainer
                font.family: Theme.fontFamily
                background: Rectangle {
                    color: Theme.surfaceContainer
                    radius: Theme.radiusSmall
                    border.color: destinationInput.activeFocus ? Theme.focusRingColor :
                                                                 Theme.outline
                    border.width: destinationInput.activeFocus ? Theme.focusStrokeWidth : 1
                }
            }
            ToolbarButton {
                onClicked: dialog.navigate(destinationInput.text)
                objectName: dialog.controlPrefix + "OpenDestination"
                text: qsTr("Go")
                symbol: "arrow_forward"
                compact: true
                enabled: dialog.settled && destinationInput.text.length > 0 &&
                         !destinationPaste.confirmationBlocked
            }
        }

        TextPasteStatus {
            objectName: dialog.controlPrefix + "PasteStatus"
            policy: destinationPaste
        }

        RowLayout {
            Layout.fillWidth: true
            spacing: Theme.spaceS
            ToolbarButton {
                onClicked: {
                    if (dialog.network)
                        dialog.remoteModel.visit(-1);
                    else {
                        dialog.pathEdited = false;
                        picker.clearSelection();
                        picker.goUp();
                    }
                }
                objectName: dialog.controlPrefix + "UpButton"
                text: qsTr("Up")
                symbol: "arrow_upward"
                compact: true
                enabled: dialog.settled && (dialog.network ? !!dialog.currentUri && !!dialog.listing
                                                             ?.back : picker.location !== "/")
            }
            Label {
                objectName: dialog.controlPrefix + "DestinationPath"
                Layout.fillWidth: true
                text: !dialog.network ? picker.location : dialog.listing?.scheme === "mtp"
                                        && dialog.currentUri ? Format.displayPath(
                                                                   dialog.listing.displayPath
                                                                   || "MTP") : dialog.currentUri
                textFormat: Text.PlainText
                color: Theme.mOnSurfaceVariant
                elide: Text.ElideMiddle
            }
            ToolbarButton {
                onClicked: dialog.navigate(dialog.previousFolder)
                objectName: dialog.controlPrefix + "PreviousFolder"
                visible: dialog.previousFolder.length > 0
                enabled: dialog.settled
                symbol: "history"
                toolTipText: qsTr("Last folder")
                Accessible.name: toolTipText
            }
        }
        ArchiveEncodingBar {
            listing: picker
        }
        Label {
            Layout.fillWidth: true
            visible: text.length > 0
            text: dialog.network ? (dialog.remoteModel.failure || (!dialog.currentUri
                                                                   && dialog.settled) ? qsTr(
                                                                                            "Remote folder unavailable") :
                                                                                        "") : picker.error
                                   || (picker.archiveTruncated ? qsTr(
                                                                     "Damaged archive. Showing recovered entries. Integrity is not guaranteed.") :
                                                                 "")
            textFormat: Text.PlainText
            maximumLineCount: 3
            elide: Text.ElideRight
            color: Theme.error
            wrapMode: Text.Wrap
        }
        ScrollView {
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            ScrollBar.vertical.policy: ScrollBar.AsNeeded
            ListView {
                id: moveFolderList
                Keys.onRightPressed: event => {
                    event.accepted = !!currentItem && currentItem.canEnter;
                    if (event.accepted)
                        currentItem.enterArchive();
                }
                function activateCurrent(event, toggle) {
                    if (!event.isAutoRepeat && currentItem)
                        currentItem.activateRow(toggle);
                }
                Keys.onReturnPressed: event => activateCurrent(event, false)
                Keys.onEnterPressed: event => activateCurrent(event, false)
                Keys.onSpacePressed: event => activateCurrent(event, true)
                Keys.onEscapePressed: event => {
                    event.accepted = true;
                    dialog.reject();
                }
                objectName: dialog.controlPrefix + "FolderList"
                model: dialog.network ? (dialog.currentUri ? dialog.listing.items : []) : picker
                spacing: Theme.rowGap
                activeFocusOnTab: true
                enabled: visible
                keyNavigationEnabled: true
                currentIndex: count > 0 ? 0 : -1
                // One focus outline follows the cursor, independently of selection.
                highlightMoveDuration: 0
                highlightResizeDuration: 0
                highlight: Rectangle {
                    z: 2
                    visible: moveFolderList.activeFocus && !!moveFolderList.currentItem
                             && moveFolderList.currentItem.visible
                    color: "transparent"
                    radius: Theme.radiusSmall
                    border.width: Theme.focusStrokeWidth
                    border.color: Theme.focusRingColor
                    Accessible.ignored: true
                }
                delegate: Rectangle {
                    id: folderRow
                    required property int index
                    required property var model
                    readonly property bool canEnter: !!dialog && !dialog.network &&
                                                     !dialog.localOnly && !isDirectory && enabled
                                                     && picker.archiveCandidate(model.entryUri)
                    readonly property bool isDirectory: dialog.network ? model.modelData.folder :
                                                                         model.isDirectory
                    readonly property bool isSelected: dialog.network ? dialog.remoteRows.includes(
                                                                            index) : model.isSelected
                    function enterArchive() {
                        if (!canEnter)
                            return;
                        moveFolderList.forceActiveFocus();
                        dialog.navigate(model.entryUri, true);
                    }
                    function activateRow(toggle) {
                        if (!visible || !enabled)
                            return;
                        if (dialog.foldersOnly && canEnter)
                            enterArchive();
                        else
                            dialog.activate(index, toggle);
                    }
                    Accessible.onPressAction: folderRow.activateRow(true)
                    objectName: dialog.controlPrefix + "Row" + index
                    visible: folderRow.isDirectory || !dialog.foldersOnly || canEnter
                    enabled: !!dialog && dialog.settled && (dialog.network ? !!dialog.currentUri : (
                                                                                 folderRow.isDirectory
                                                                                 || picker.isFileRow(
                                                                                     index)))
                    Accessible.selected: isSelected
                    height: visible ? Math.max(Theme.touchTargetSize, Theme.scaled(40)) : 0
                    width: ListView.view.width
                    radius: Theme.radiusSmall
                    color: isSelected ? Theme.primaryContainer : folderHover.hovered
                                        ? Theme.surfaceContainer : "transparent"
                    Accessible.role: Accessible.ListItem
                    Accessible.name: rowLabel.text
                    HoverHandler {
                        id: folderHover
                    }
                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: Theme.spaceM
                        anchors.rightMargin: Theme.spaceM
                        spacing: Theme.spaceS
                        MaterialIcon {
                            symbol: folderRow.isDirectory ? "folder" : "description"
                            color: folderRow.isSelected ? Theme.onPrimaryContainer : Theme.primary
                            font.pixelSize: Theme.iconMedium
                        }
                        Label {
                            id: rowLabel
                            Layout.fillWidth: true
                            text: dialog.network ? folderRow.model.modelData.label :
                                                   folderRow.model.name
                            textFormat: Text.PlainText
                            color: folderRow.isSelected ? Theme.onPrimaryContainer :
                                                          Theme.mOnSurface
                            elide: Text.ElideMiddle
                            font.family: Theme.fontFamily
                        }
                        ToolbarButton {
                            id: archiveButton
                            onClicked: folderRow.enterArchive()
                            objectName: dialog.controlPrefix + "Archive" + folderRow.index
                            visible: folderRow.canEnter
                            symbol: "chevron_right"
                            toolTipText: qsTr("Browse archive")
                            Accessible.name: toolTipText
                            contentColor: folderRow.isSelected ? Theme.onPrimaryContainer :
                                                                 Theme.mOnSurface
                        }
                    }
                    Item {
                        anchors.fill: parent
                        anchors.rightMargin: archiveButton.visible ? archiveButton.width
                                                                     + Theme.spaceM : 0
                        TapHandler {
                            onTapped: {
                                moveFolderList.currentIndex = folderRow.index;
                                moveFolderList.forceActiveFocus();
                                folderRow.activateRow(true);
                            }
                        }
                    }
                }
            }
        }
    }
    footer: Item {
        implicitHeight: Theme.scaled(80)
        RowLayout {
            anchors.fill: parent
            anchors.margins: Theme.space2XL
            anchors.topMargin: Theme.spaceM
            spacing: Theme.spaceS
            Item {
                Layout.fillWidth: true
            }
            ToolbarButton {
                id: cancelButton
                onClicked: dialog.reject()
                objectName: dialog.controlPrefix + "Cancel"
                text: qsTr("Cancel")
            }
            ToolbarButton {
                id: confirmButton
                onClicked: dialog.submit()
                objectName: dialog.controlPrefix + "Confirm"
                text: dialog.confirmText
                enabled: dialog.confirmationAllowed && dialog.settled && (dialog.network ?
                                                                              !dialog.remoteModel.failure :
                                                                              !picker.error.length)
                         && !dialog.pathEdited && !destinationPaste.confirmationBlocked &&
                         !destinationInput.inputMethodComposing && dialog.currentUri.length > 0 && (
                             dialog.foldersOnly || (dialog.mode === FilePicker.OpenFile
                                                    && dialog.selectionCount === 1) || (dialog.mode
                                                                                        === FilePicker.OpenFiles
                                                                                        && dialog.selectionCount
                                                                                        > 0))
            }
        }
    }
    enter: Transition {
        NumberAnimation {
            property: "opacity"
            from: 0
            to: 1
            duration: Motion.popupEffectsDuration
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Motion.popupEffectsCurve
        }
    }
    exit: Transition {
        NumberAnimation {
            property: "opacity"
            from: 1
            to: 0
            duration: Motion.popupEffectsDuration
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Motion.popupEffectsCurve
        }
    }
    Connections {
        function onBusyChanged() {
            dialog.remoteRows = [];
            if (dialog.pendingStart)
                Qt.callLater(dialog.advanceStart);
        }
        function onRemoteChanged() {
            dialog.remoteRows = [];
        }
        target: dialog.remoteModel
    }
    // REQ-UX-023: product-owned bounded async clipboard publication/paste for
    // the destination text.
    FilenamePastePolicy {
        id: destinationPaste
        target: destinationInput
        plainText: true
    }
    // Embedded consumers can share the window shortcut guard without knowing its panels.
    Binding {
        readonly property Window host: dialog.ApplicationWindow.window
        target: host && "pickerOpen" in host ? host : null
        property: "pickerOpen"
        value: true
        when: dialog.visible && !!target
        restoreMode: Binding.RestoreBindingOrValue
    }
    FolderModel {
        id: picker
        onLocationChanged: if (!dialog.pathEdited)
                               destinationInput.text = location
        objectName: dialog.controlPrefix + "DestinationModel"
    }
}
