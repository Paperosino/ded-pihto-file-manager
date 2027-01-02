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
    property var filteredRows: null
    property bool localOnly: false
    // The host owns authentication and connection lifetime. Borrow a dedicated session.
    property StorageModel remoteModel: null
    readonly property bool network: !!remoteModel && !localOnly
    readonly property var listing: network && remoteModel.remote ? JSON.parse(remoteModel.remote) :
                                                                   null

    property var remoteSelection: []
    property bool rechecking: false
    property bool selectionLost: false
    readonly property var remoteRows: rechecking ? [] : remoteSelection.map(entry => entry.row)
    readonly property bool pickDirectories: mode === FilePicker.SelectFolders
    readonly property bool multiple: pickDirectories || mode === FilePicker.OpenFiles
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
    property string requestingApplication: ""
    property string sourceSummary: ""
    property bool deferLocalClose: false
    property bool confirmationAllowed: true
    property TextField initialNameField: null
    property Item returnFocusItem
    property string confirmText: foldersOnly ? qsTr("Select folder") : qsTr("Open")
    property string accessibleName: foldersOnly ? qsTr("Select folder") : qsTr("Choose files")
    readonly property bool foldersOnly: pickDirectories || mode === FilePicker.SelectFolder
    readonly property FolderModel destination: picker
    property bool pathEdited: false
    property string previousFolder: ""
    readonly property bool settled: network ? !pendingStart && !remoteModel.busy &&
                                              !remoteModel.waiting : !picker.busy &&
                                              !picker.refreshing && !picker.sorting
    // Visits are private to this opening. Only submit remembers a category.
    property var past: []
    property var future: []
    property var pendingVisit: null
    function beginVisit(direction = 0, up = false) {
        if (!opened || !settled || pendingVisit || !currentUri)
            return;
        pendingVisit = {direction, from: {uri: currentUri, up: !up,
                                          offset: moveFolderList.contentY - moveFolderList.originY}};
        Qt.callLater(finishVisit);
    }
    function finishVisit() {
        if (!pendingVisit || !settled || !opened)
            return;
        const {direction, from} = pendingVisit;
        pendingVisit = null;
        if (!currentUri || from.uri === currentUri)
            return;
        const target = direction < 0 ? past[past.length - 1] : future[future.length - 1];
        const restore = direction && target && target.uri === currentUri;
        if (restore && direction < 0) {
            past = past.slice(0, -1);
            future = future.concat([from]);
        } else {
            past = past.slice(-127).concat([from]);
            future = restore ? future.slice(0, -1) : [];
        }
        moveFolderList.forceLayout();
        const limit = Math.max(0, moveFolderList.contentHeight - moveFolderList.height);
        moveFolderList.contentY = moveFolderList.originY + (restore ? Math.min(limit, Math.max(
                                                                              0, target.offset)) : 0);
    }
    function revisit(direction) {
        const stack = direction < 0 ? past : future;
        if (!stack.length || !settled || pendingVisit || destinationInput.inputMethodComposing
                || destinationPaste.confirmationBlocked)
            return;
        const target = stack[stack.length - 1];
        if (!network) {
            navigate(target.uri, false, direction);
            return;
        }
        // Never replay a remote row index from an earlier listing.
        if (target.up && listing?.back) {
            beginVisit(direction, true);
            remoteModel.visit(-1);
        } else if (!target.up) {
            for (let i = 0; i < listing.items.length; ++i) {
                if (listing.items[i].folder && remoteModel.pickerUri(i) === target.uri) {
                    beginVisit(direction);
                    remoteModel.visit(i);
                    return;
                }
            }
        }
    }
    onSettledChanged: {
        if (settled && pendingVisit)
            Qt.callLater(finishVisit);
        if (settled && rechecking)
            Qt.callLater(restoreSelection);
    }
    signal picked(var uris, string sources)
    enum Mode {
        SelectFolder,
        OpenFile,
        OpenFiles,
        SelectFolders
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
    function navigate(path, enterContainer = false, direction = 0) {
        if (destinationInput.inputMethodComposing || destinationPaste.confirmationBlocked)
            return;
        picker.clearSelection();
        if (localOnly && (enterContainer || path.startsWith("archive://") || path.startsWith(
                              "search://"))) {
            pathEdited = true;
            destinationInput.text = path;
            return;
        }
        if (direction !== null) {
            if (placesOnly)
                showPlaces = false;
            beginVisit(direction);
        }
        pathEdited = !((enterContainer || path.startsWith("archive://")) && !localOnly ? picker.openPickerArchive(
                                                                                             path, enterContainer) :
                                                                                         picker.openDirectory(
                                                                                             path));
        if (!pathEdited)
            destinationInput.text = picker.location;
    }
    function clearPicked(lost = false) {
        remoteSelection = [];
        selectionLost = lost;
        rechecking = false;
        picker.clearSelection();
    }
    function checkListing() {
        if (!remoteSelection.length || !network)
            return;
        rechecking = true;
        Qt.callLater(restoreSelection);
    }
    function restoreSelection() {
        if (!network || !rechecking || !settled)
            return;
        if (remoteModel.failure || !currentUri || !listing?.items ||
                remoteSelection.some(entry => entry.folder !== currentUri || !entry.version)) {
            clearPicked(true);
            return;
        }
        const wanted = new Map(remoteSelection.map(entry => [entry.uri, entry.version]));
        const found = [];
        const seen = new Set();
        for (let row = 0; row < listing.items.length; ++row) {
            if (listing.items[row].folder)
                continue;
            const uri = remoteModel.pickerUri(row);
            if (!wanted.has(uri))
                continue;
            const version = remoteModel.pickerVersion(row);
            if (seen.has(uri) || version !== wanted.get(uri)) {
                clearPicked(true);
                return;
            }
            seen.add(uri);
            found.push({row, uri, version, folder: currentUri});
        }
        if (found.length !== remoteSelection.length) {
            clearPicked(true);
            return;
        }
        remoteSelection = found;
        rechecking = false;
    }
    function activate(row, toggle) {
        if (!settled || rechecking || row < 0)
            return;
        if (network) {
            const item = listing?.items[row];
            if (!item || !currentUri.length)
                return;
            if (item.folder) {
                beginVisit();
                remoteModel.visit(row);
            } else if (!foldersOnly && remoteModel.pickerUri(row)) {
                selectionLost = false;
                const entry = {row, uri: remoteModel.pickerUri(row), folder: currentUri,
                               version: remoteModel.pickerVersion(row)};
                if (!multiple || !toggle)
                    remoteSelection = [entry];
                else if (remoteRows.includes(row))
                    remoteSelection = remoteSelection.filter(item => item.row !== row);
                else if (remoteRows.length < 10000)
                    remoteSelection = remoteSelection.concat([entry]);
            }
            return;
        }
        if (pickDirectories && toggle && picker.isDirectoryRow(row)) {
            picker.selectRow(row, 1);
            return;
        }
        if (picker.isDirectoryRow(row)) {
            pathEdited = false;
            picker.clearSelection();
            beginVisit();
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
                for (const entry of remoteSelection.slice().sort((a, b) => a.row - b.row)) {
                    const address = remoteModel.pickerUri(entry.row);
                    if (address !== entry.uri || currentUri !== entry.folder ||
                            remoteModel.pickerVersion(entry.row) !== entry.version) {
                        clearPicked(true);
                        return;
                    }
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
        const currentFolderOnly = foldersOnly && !pickDirectories;
        const sources = currentFolderOnly || inArchive ? "[]" : picker.selectedSourcesJson();
        const uris = currentFolderOnly ? [folder] : JSON.parse(picker.selectedUrisJson() || "[]");
        if (!folder || !sources || !uris.length || (!currentFolderOnly && uris.length
                                                    !== picker.selectedCount))
            return;
        if (!currentFolderOnly && !inArchive && JSON.parse(sources).length !== uris.length)
            return;
        if (!inVirtualFolder)
            picker.rememberPickerFolder(category);
        picked(uris, sources);
        if (!deferLocalClose)
            close();
    }
    onRemoteModelChanged: if (visible)
                              reject()
    property bool details: false
    property bool showPlaces: true
    readonly property bool wide: availableWidth >= Theme.scaled(590)
    readonly property bool placesVisible: !network && showPlaces
    readonly property bool placesOnly: placesVisible && !wide
    onOpened: {
        showPlaces = wide;
        if (!network)
            placeLoader.active = true;
        past = [];
        future = [];
        pendingVisit = null;
        pathEdited = false;
        clearPicked();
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
            navigate(startDirectory, false, null);
        else if (previousFolder.length)
            picker.restoreDirectory(previousFolder);
        else
            picker.goHome();
        if (!pathEdited)
            destinationInput.text = picker.location;
        const field = initialNameField;
        if (field && field.visible && field.enabled) {
            field.forceActiveFocus();
            const dot = field.text.lastIndexOf(".");
            field.select(0, dot > 0 ? dot : field.text.length);
        } else {
            cancelButton.forceActiveFocus();
        }
    }
    onAboutToHide: {
        pendingVisit = null;
        past = [];
        future = [];
        pendingStart = "";
        destinationPaste.invalidateScope();
    }
    onClosed: {
        placeLoader.active = false;
        if (findBar.visibleBar)
            findBar.close();
        destinationPaste.invalidateScope();
        picker.stopWatching();
        if (returnFocusItem)
            returnFocusItem.forceActiveFocus();
    }

    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(860), parent ? parent.width - 32 : 860)
    height: Math.min(Theme.scaled(620), parent ? parent.height - 32 : 620)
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
        Label {
            objectName: dialog.controlPrefix + "SourceSummary"
            Layout.fillWidth: true
            visible: text.length > 0
            text: dialog.sourceSummary
            textFormat: Text.PlainText
            elide: Text.ElideMiddle
            color: Theme.mOnSurface
        }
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
                onClicked: dialog.revisit(-1)
                objectName: dialog.controlPrefix + "BackButton"
                enabled: dialog.settled && !dialog.pendingVisit && dialog.past.length > 0
                symbol: "arrow_back"
                toolTipText: qsTr("Back")
                Accessible.name: toolTipText
            }
            ToolbarButton {
                onClicked: dialog.revisit(1)
                objectName: dialog.controlPrefix + "ForwardButton"
                enabled: dialog.settled && !dialog.pendingVisit && dialog.future.length > 0
                symbol: "arrow_forward"
                toolTipText: qsTr("Forward")
                Accessible.name: toolTipText
            }
            ToolbarButton {
                onClicked: {
                    if (dialog.placesOnly)
                        dialog.showPlaces = false;
                    dialog.beginVisit(0, true);
                    if (dialog.network)
                        dialog.remoteModel.visit(-1);
                    else {
                        dialog.pathEdited = false;
                        picker.clearSelection();
                        picker.goUp();
                    }
                }
                objectName: dialog.controlPrefix + "UpButton"
                toolTipText: qsTr("Up")
                Accessible.name: toolTipText
                symbol: "arrow_upward"
                compact: true
                enabled: dialog.settled && (dialog.network ? !!dialog.currentUri && !!dialog.listing
                                                             ?.back : picker.location !== "/")
            }
            Label {
                objectName: dialog.controlPrefix + "DestinationPath"
                visible: dialog.network || dialog.wide
                Layout.minimumWidth: 0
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
                onClicked: dialog.showPlaces = !dialog.showPlaces
                objectName: dialog.controlPrefix + "PlacesButton"
                visible: !dialog.network
                checked: dialog.placesVisible
                symbol: "folder_special"
                toolTipText: qsTranslate("PlacesSidebar", "Places")
                Accessible.name: toolTipText
            }
            ToolbarButton {
                onClicked: {
                    if (dialog.placesOnly)
                        dialog.showPlaces = false;
                    dialog.details = !dialog.details;
                }
                objectName: dialog.controlPrefix + "ViewButton"
                visible: !dialog.network
                checked: dialog.details
                symbol: dialog.details ? "list" : "table_rows"
                toolTipText: dialog.details ? qsTranslate("HicsFileManager", "List")
                                            : qsTranslate("HicsFileManager", "Table")
                Accessible.name: toolTipText
            }
            ToolbarButton {
                onClicked: {
                    if (dialog.placesOnly) {
                        dialog.showPlaces = false;
                        findBar.open();
                    } else if (findBar.visibleBar)
                        findBar.close();
                    else
                        findBar.open();
                }
                objectName: dialog.controlPrefix + "FindButton"
                visible: !dialog.network
                checked: findBar.visibleBar
                symbol: "search"
                toolTipText: qsTranslate("HicsFileManager", "Filter this folder")
                Accessible.name: toolTipText
            }
            ToolbarButton {
                onClicked: dialog.navigate(dialog.previousFolder)
                objectName: dialog.controlPrefix + "PreviousFolder"
                visible: dialog.previousFolder.length > 0
                enabled: dialog.settled
                symbol: "history"
                toolTipText: qsTr("Last used folder")
                Accessible.name: toolTipText
            }
        }
        // A standalone picker can be embedded in a host with its own Find shortcut.
        Keys.onShortcutOverride: event => {
            if (!dialog.network && !findBar.navigationItem.inputMethodComposing &&
                    event.key === Qt.Key_F && event.modifiers === Qt.ControlModifier)
                event.accepted = true;
        }
        Keys.onPressed: event => {
            if (!dialog.network && !findBar.navigationItem.inputMethodComposing &&
                    event.key === Qt.Key_F && event.modifiers === Qt.ControlModifier) {
                event.accepted = true;
                if (dialog.placesOnly)
                    dialog.showPlaces = false;
                findBar.open();
                findBar.navigationItem.selectAll();
            }
        }
        FilterBar {
            id: findBar
            objectName: dialog.controlPrefix + "Filter"
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            directoryModel: picker
            returnFocusItem: moveFolderList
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
        Label {
            objectName: dialog.controlPrefix + "SelectionLost"
            visible: dialog.network && dialog.selectionLost
            Layout.fillWidth: true
            text: qsTr("The selection could not be verified. Select the files again.")
            wrapMode: Text.Wrap
            color: Theme.error
            font.family: Theme.fontFamily
        }
        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumHeight: 0
            Loader {
                id: placeLoader
                active: false
                visible: dialog.placesVisible
                Layout.fillHeight: true
                Layout.fillWidth: !dialog.wide
                Layout.preferredWidth: dialog.wide ? Theme.scaled(194) : 0
                Layout.minimumWidth: 0
                sourceComponent: Rectangle {
                    color: Theme.surfaceContainer
                    radius: Theme.radiusSmall
                    PlacesModel {
                        id: places
                        Component.onCompleted: refresh()
                    }
                    FilenamePastePolicy {
                        id: lookupPaste
                        target: lookup
                        plainText: true
                    }
                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: Theme.spaceS
                        TextField {
                            id: lookup
                            objectName: dialog.controlPrefix + "PlaceSearch"
                            Layout.fillWidth: true
                            implicitHeight: Theme.touchTargetSize
                            placeholderText: qsTranslate("PlacesSidebar", "Find a place")
                            Accessible.name: placeholderText
                            color: Theme.onSurface
                            placeholderTextColor: Theme.onSurfaceVariant
                            leftPadding: Theme.spaceM
                            rightPadding: clearLookup.visible ? clearLookup.width : Theme.spaceS
                            selectByMouse: true
                            selectionColor: Theme.primaryContainer
                            selectedTextColor: Theme.onPrimaryContainer
                            background: Rectangle {
                                color: Theme.surfaceContainer
                                radius: Theme.radiusFull
                                border.width: lookup.activeFocus ? Theme.focusStrokeWidth : 1
                                border.color: lookup.activeFocus ? Theme.focusRingColor : Theme.outline
                            }
                            ContextMenu.menu: TextPasteMenu {
                                editor: lookup
                                policy: lookupPaste
                            }
                            Keys.onEscapePressed: event => {
                                event.accepted = !inputMethodComposing && text.length > 0;
                                if (event.accepted)
                                    clear();
                            }
                            onVisibleChanged: if (!visible && lookupPaste)
                                                  lookupPaste.invalidateScope()
                            Keys.onDownPressed: event => {
                                event.accepted = !inputMethodComposing && shortcuts.count > 0;
                                if (event.accepted) {
                                    shortcuts.currentIndex = 0;
                                    shortcuts.forceActiveFocus(Qt.TabFocusReason);
                                }
                            }
                            onAccepted: {
                                if (text.trim() && !inputMethodComposing && shortcuts.count === 1)
                                    shortcuts.visit(shortcuts.model[0]);
                            }
                            ToolbarButton {
                                id: clearLookup
                                anchors.right: parent.right
                                anchors.verticalCenter: parent.verticalCenter
                                visible: lookup.text.length > 0
                                enabled: !lookup.inputMethodComposing
                                text: qsTranslate("FilterBar", "Clear filter")
                                symbol: "close"
                                compact: true
                                onClicked: {
                                    lookup.clear();
                                    lookup.forceActiveFocus();
                                }
                            }
                        }
                        TextPasteStatus {
                            policy: lookupPaste
                        }
                        Label {
                            objectName: dialog.controlPrefix + "PlaceEmpty"
                            Layout.fillWidth: true
                            visible: !places.busy && shortcuts.count === 0 && !!shortcuts.query
                            text: qsTranslate("CompareFolders", "No matches")
                            color: Theme.onSurfaceVariant
                            wrapMode: Text.Wrap
                        }
                        ListView {
                            id: shortcuts
                            objectName: dialog.controlPrefix + "Places"
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            Layout.minimumHeight: 0
                            clip: true
                            spacing: Theme.rowGap
                            ScrollBar.vertical: ScrollBar {}
                            readonly property var locations: JSON.parse(places.entries || "[]")
                                .filter(row => row.available && row.uri.startsWith("file:///") && !row.volumeBound)
                                .map(row => ({
                                    uri: row.uri,
                                    label: row.id === "home" ? qsTranslate("PlacesSidebar", "Home")
                                         : row.id === "root" ? qsTranslate("PlacesSidebar", "File system") : row.label,
                                    category: row.bookmarkId ? row.section || qsTranslate("PlacesSidebar", "Bookmarks")
                                                            : qsTranslate("PlacesSidebar", "Locations"),
                                    icon: row.bookmarkId ? "bookmark" : row.icon,
                                    path: Format.displayPath(row.uri)
                                }))
                            readonly property string query: lookup.text.trim().toLocaleLowerCase()
                            model: !query ? locations : locations.filter(row =>
                                [row.label, row.category, row.path.replace(/[\u2066-\u2069]/g, "")].some(
                                    value => value.toLocaleLowerCase().includes(query)))
                            highlightMoveDuration: 0
                            highlightResizeDuration: 0
                            highlight: Rectangle {
                                visible: shortcuts.activeFocus
                                color: "transparent"
                                radius: Theme.radiusMedium
                                border.color: Theme.focusRingColor
                                border.width: Theme.focusStrokeWidth
                                z: 2
                            }
                            Keys.onReturnPressed: event => activateMatch(event)
                            Keys.onEnterPressed: event => activateMatch(event)
                            Keys.onUpPressed: event => {
                                event.accepted = currentIndex === 0;
                                if (event.accepted)
                                    lookup.forceActiveFocus(Qt.BacktabFocusReason);
                            }
                            function activateMatch(event) {
                                event.accepted = currentIndex >= 0 && currentIndex < count;
                                if (event.accepted)
                                    visit(model[currentIndex]);
                            }
                            function visit(row) {
                                if (!dialog.settled || places.busy || lookupPaste.confirmationBlocked)
                                    return;
                                dialog.navigate(row.uri);
                                lookupPaste.invalidateScope();
                                lookup.clear();
                                if (!dialog.wide)
                                    dialog.showPlaces = false;
                                moveFolderList.forceActiveFocus();
                            }
                            section.property: "category"
                            section.delegate: Label {
                                required property string section
                                objectName: "pickerPlaceHeading"
                                width: shortcuts.width
                                text: section
                                textFormat: Text.PlainText
                                elide: Text.ElideRight
                                color: Theme.onSurface
                                font.bold: true
                                padding: Theme.spaceS
                            }
                            delegate: ToolbarButton {
                                required property var modelData
                                onClicked: shortcuts.visit(modelData)
                                width: shortcuts.width
                                textAlignment: Text.AlignLeft
                                text: modelData.label
                                toolTipText: modelData.path
                                symbol: modelData.icon
                                checked: dialog.currentUri === modelData.uri
                                enabled: dialog.settled && !places.busy && !lookupPaste.confirmationBlocked
                            }
                        }
                    }
                }
            }
            ScrollView {
                visible: !dialog.placesVisible || dialog.wide
                Layout.minimumWidth: 0
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                ScrollBar.vertical.policy: ScrollBar.AsNeeded
                ListView {
                    id: moveFolderList
                    readonly property bool table: dialog.details && !dialog.network && width >= Theme.scaled(320)
                    readonly property bool showSize: table && !dialog.foldersOnly && width >= Theme.scaled(460)
                    header: RowLayout {
                        visible: moveFolderList.table
                        width: moveFolderList.width
                        height: visible ? implicitHeight : 0
                        spacing: Theme.spaceS
                        Label {
                            Layout.fillWidth: true
                            Layout.leftMargin: Theme.spaceM
                            topPadding: Theme.spaceS
                            bottomPadding: Theme.spaceS
                            text: qsTranslate("HicsFileManager", "Name")
                            color: Theme.mOnSurfaceVariant
                            elide: Text.ElideRight
                        }
                        Label {
                            visible: moveFolderList.showSize
                            Layout.preferredWidth: moveFolderList.width * 0.19
                            text: qsTranslate("HicsFileManager", "Size")
                            color: Theme.mOnSurfaceVariant
                            elide: Text.ElideRight
                        }
                        Label {
                            Layout.preferredWidth: moveFolderList.width * 0.34
                            Layout.rightMargin: Theme.spaceM
                            text: qsTranslate("HicsFileManager", "Modified")
                            color: Theme.mOnSurfaceVariant
                            elide: Text.ElideRight
                        }
                    }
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
                    model: dialog.network ? (dialog.currentUri ? dialog.listing.items : []) : (dialog.filteredRows ?? picker)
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
                                                         ((dialog.pickDirectories && isDirectory) || (
                                                         !dialog.localOnly && !isDirectory && enabled
                                                         && picker.archiveCandidate(model.entryUri)))
                        readonly property bool isDirectory: dialog.network ? model.modelData.folder :
                                                                             model.isDirectory
                        readonly property bool isSelected: dialog.network ? dialog.remoteRows.includes(
                                                                                index) : model.isSelected
                        function sourceIndex(): int {
                            const proxy = dialog.filteredRows;
                            return proxy ? proxy.mapToSource(proxy.index(index, 0)).row : index;
                        }
                        function enterArchive() {
                            if (!canEnter)
                                return;
                            moveFolderList.forceActiveFocus();
                            if (dialog.pickDirectories)
                                dialog.activate(index, false);
                            else
                                dialog.navigate(model.entryUri, true);
                        }
                        function activateRow(toggle) {
                            if (!visible || !enabled)
                                return;
                            if (dialog.foldersOnly && canEnter && !dialog.pickDirectories)
                                enterArchive();
                            else
                                dialog.activate(sourceIndex(), toggle);
                        }
                        Accessible.onPressAction: folderRow.activateRow(true)
                        objectName: dialog.controlPrefix + "Row" + index
                        visible: folderRow.isDirectory || !dialog.foldersOnly || canEnter
                        enabled: !!dialog && dialog.settled && (dialog.network ? !!dialog.currentUri : (
                                                                                     folderRow.isDirectory
                                                                                     || picker.isFileRow(
                                                                                         sourceIndex())))
                        Accessible.selected: isSelected
                        height: visible ? Math.max(Theme.touchTargetSize, Theme.scaled(40)) : 0
                        width: moveFolderList.width
                        radius: Theme.radiusSmall
                        color: isSelected ? Theme.primaryContainer : folderHover.hovered
                                            ? Theme.surfaceContainer : "transparent"
                        Accessible.role: Accessible.ListItem
                        Accessible.name: rowLabel.text
                        HoverHandler {
                            id: folderHover
                        }
                        Item {
                            anchors.fill: parent
                            TapHandler {
                                onTapped: {
                                    moveFolderList.currentIndex = folderRow.index;
                                    moveFolderList.forceActiveFocus();
                                    folderRow.activateRow(true);
                                }
                            }
                        }
                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: Theme.spaceM
                            anchors.rightMargin: Theme.spaceM
                            spacing: Theme.spaceS
                            MaterialIcon {
                                objectName: dialog.controlPrefix + "Mark" + folderRow.index
                                symbol: folderRow.isDirectory && !dialog.pickDirectories ? "folder" : !dialog.multiple ? (dialog.network ? "description" : folderRow.model.iconSymbol) :
                                        folderRow.isSelected ? "check_box" : "check_box_outline_blank"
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
                                toolTipText: dialog.pickDirectories ? qsTr("Open folder") : qsTr("Browse archive")
                                Accessible.name: toolTipText
                                contentColor: folderRow.isSelected ? Theme.onPrimaryContainer :
                                                                     Theme.mOnSurface
                            }
                            Label {
                                visible: moveFolderList.showSize
                                Layout.preferredWidth: moveFolderList.width * 0.19
                                text: visible && !folderRow.isDirectory ? Format.dataSizeText(folderRow.model.sizeBytes) : "—"
                                elide: Text.ElideRight
                                color: folderRow.isSelected ? Theme.onPrimaryContainer : Theme.mOnSurfaceVariant
                            }
                            Label {
                                objectName: dialog.controlPrefix + "Modified" + folderRow.index
                                visible: moveFolderList.table
                                Layout.preferredWidth: moveFolderList.width * 0.34
                                text: visible && folderRow.model.modifiedAvailable
                                      ? Format.relativeTimeText(folderRow.model.modifiedText, Format.clockSeconds) : "—"
                                textFormat: Text.PlainText
                                elide: Text.ElideRight
                                color: folderRow.isSelected ? Theme.onPrimaryContainer : Theme.mOnSurfaceVariant
                            }
                        }
                    }
                }
            }
        }
    }
    footer: Item {
        implicitHeight: Theme.scaled(80) + caller.height
        Label {
            id: caller
            objectName: dialog.controlPrefix + "Caller"
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.margins: Theme.space2XL
            height: text.length ? Math.ceil(Theme.fontBodyMedium * 1.6) : 0
            visible: text.length > 0
            text: dialog.requestingApplication
            textFormat: Text.PlainText
            font.pixelSize: Theme.fontBodyMedium
            horizontalAlignment: Text.AlignRight
            elide: Text.ElideMiddle
            color: Theme.primary
        }
        RowLayout {
            anchors.fill: parent
            anchors.margins: Theme.space2XL
            anchors.topMargin: caller.height + Theme.spaceM
            spacing: Theme.spaceS
            ToolbarButton {
                objectName: dialog.controlPrefix + "ClearSelection"
                visible: dialog.multiple
                enabled: dialog.settled && dialog.selectionCount > 0
                text: qsTr("Clear all")
                symbol: "deselect"
                compact: dialog.width < 510
                onClicked: dialog.clearPicked()
            }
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
                contentColor: enabled ? Theme.onPrimary : Theme.mOnSurfaceVariant
                background: Rectangle {
                    radius: Theme.radiusMedium
                    color: confirmButton.enabled ? Theme.primary : Theme.surfaceContainer
                    border.width: confirmButton.activeFocus ? Theme.focusStrokeWidth : 0
                    border.color: Theme.focusRingColor
                }
                onClicked: dialog.submit()
                objectName: dialog.controlPrefix + "Confirm"
                //: %1 is the confirmation action, %2 is the number of selected files.
                text: dialog.multiple ? qsTr("%1 (%2)").arg(dialog.confirmText).arg(
                                            dialog.selectionCount) : dialog.confirmText
                enabled: !dialog.placesOnly && dialog.confirmationAllowed && !dialog.rechecking && dialog.settled && (dialog.network ?
                                                                              !dialog.remoteModel.failure :
                                                                              !picker.error.length)
                         && !dialog.pathEdited && !findBar.draftPending && !destinationPaste.confirmationBlocked &&
                         !destinationInput.inputMethodComposing && dialog.currentUri.length > 0 && (
                             (dialog.foldersOnly && !dialog.pickDirectories) || (dialog.mode === FilePicker.OpenFile
                                                    && dialog.selectionCount === 1) || (dialog.multiple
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
            dialog.checkListing();
            if (dialog.pendingStart)
                Qt.callLater(dialog.advanceStart);
        }
        function onRemoteChanged() {
            dialog.checkListing();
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
