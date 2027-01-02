pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtMultimedia
import Hics.Files 1.0
import Hics.Motion 1.0 as HM

/// Same-window preview. The helper receives a pinned file descriptor, never this URI.
Dialog {
    id: quickView
    required property HM.MotionHost motionStage
    readonly property HM.MotionMorph flight: HM.MotionMorph {
        host: quickView.motionStage
        fallback: HM.MotionMorph.Instant
        // Keep the geometry transaction stable while the preview model changes.
        // The row and preview content themselves always follow the current URI.
        motionKey: running && expanded ? quickView.openingUri : quickView.entryUri
        surfaceColor: Theme.surfaceContainerHigh
        sourceVisual: quickView.flightRow && quickView.flightRow.entryUri === quickView.entryUri
                      ? quickView.flightRow : null
        targetVisual: quickView.background?.parent ?? null
        onRunningChanged: if (!running && !expanded) quickView.flightRow = null
        targetRect: Qt.rect((host.width - quickView.width) / 2, (host.height - quickView.height) / 2,
                            quickView.width, quickView.height)
        cornerProfile: Qt.point(0, Theme.blobLargeRadius)
    }
    property Item flightRow: null
    property string openingUri: ""
    function updateFlightSource() {
        const view = sourceView;
        const row = view && !view.treeActive && previewIdentity
                ? sourceModel.rowForIdentity(previewIdentity) : -1;
        const item = view && row >= 0 && !view.treeActive && sourceModel.rowUri(row) === entryUri
                && sourceModel.rowIdentity(row) === previewIdentity ? (view.returnViewport()?.itemAtIndex(row) ?? view.currentItem) : null;
        flightRow = item && item.visible && item.opacity > 0 && item.entryUri === entryUri ? item : null;
        flight.sourceRect = flightRow
                ? item.mapToItem(null, Qt.rect(0, 0, item.width, item.height)) : Qt.rect(0, 0, 0, 0);
    }
    popupType: Popup.Item
    Connections {
        target: quickView.flight.running ? quickView.motionStage : null
        function onBeforeMotionSample(): void {
            if (!quickView.flightRow || quickView.flightRow.entryUri !== quickView.entryUri)
                quickView.updateFlightSource();
            const row = quickView.flightRow;
            if (!quickView.flight.running || quickView.flight.fading) return;
            if (!row || !row.visible || row.entryUri !== quickView.entryUri) {
                quickView.flight.reset();
                return;
            }
            const rect = row.mapToItem(null, Qt.rect(0, 0, row.width, row.height));
            if (rect !== quickView.flight.sourceRect)
                quickView.flight.sourceRect = rect;
        }
    }
    onAboutToShow: {
        openingUri = entryUri;
        updateFlightSource();
        flight.expanded = true;
    }
    property string entryName: ""
    property string entryUri: ""
    property bool directory: false
    readonly property var host: parent ? parent.Window.window : null
    readonly property bool canBrowse: !!returnFocusItem &&
                                      !returnFocusItem.activeDirectoryModel.busy && (
                                          returnFocusItem.treeActive ? !
                                                                       !returnFocusItem.readyTreeItem
                                                                       && returnFocusItem.readyTreeItem.rows.length
                                                                       > 1 : returnFocusItem.activeDirectoryModel.count
                                                                       > 1)
    property Item sourceView: null
    readonly property var sourceModel: sourceView ? sourceView.activeDirectoryModel : null
    readonly property bool completeListing: !!sourceModel && !sourceModel.busy &&
        !sourceModel.listingActive && !sourceModel.sorting && !sourceModel.refreshing &&
        !sourceModel.listingFailure && !sourceModel.archiveTruncated &&
        (!sourceView.treeActive || (!!sourceView.readyTreeItem &&
            !sourceView.readyTreeItem.rows.some(row => row.loading || row.failed)))
    readonly property int browseCount: !completeListing ? 0 : selectionView ? selectedRows.length :
        sourceView.treeActive ? sourceView.readyTreeItem.rows.length : sourceModel.count
    readonly property int browsePosition: {
        if (!completeListing)
            return -1;
        if (selectionView)
            return previewPosition;
        if (sourceView.treeActive)
            return sourceView.readyTreeItem.indexOfUri(entryUri);
        sourceModel.count;
        sourceModel.sortField;
        sourceModel.sortDescending;
        sourceView.currentIndex;
        const row = sourceModel.rowForIdentity(previewIdentity);
        return row >= 0 && sourceModel.rowUri(row) === entryUri ? row : -1;
    }
    function checkCurrentEntry() {
        if (opened && completeListing && !selectionView && browsePosition < 0)
            close();
    }
    onBrowsePositionChanged: Qt.callLater(checkCurrentEntry)
    onCompleteListingChanged: Qt.callLater(checkCurrentEntry)
    property var selectionView: null
    property string previewIdentity: ""
    property int lastPosition: 0
    readonly property var selectedRows: {
        if (!selectionView)
            return [];
        const model = selectionView.activeDirectoryModel;
        model.selectionRevision;
        model.count;
        model.sorting;
        model.refreshing;
        if (!selectionView.treeActive)
            return JSON.parse(model.selectedPreviewRowsJson());
        const tree = selectionView.readyTreeItem;
        if (!tree)
            return [];
        const selected = new Set(tree.selectedUris);
        return tree.rows.filter(item => selected.has(item.uri));
    }
    readonly property int previewPosition: {
        if (!selectionView)
            return -1;
        if (selectionView.treeActive)
            return selectedRows.findIndex(item => item.uri === entryUri);
        return selectedRows.indexOf(selectionView.activeDirectoryModel.rowForIdentity(previewIdentity));
    }
    onSelectedRowsChanged: Qt.callLater(reconcilePreview)
    property bool playing: false
    property bool photosOnly: false
    property int slideSeconds: 4
    property int remainingSlides: 0
    property int scanOffset: 0
    readonly property bool waitingForFrame: !directory && (cachedPreview.busy ||
        fullPreviewDelay.running || preview.busy || image.status === Image.Loading)
    readonly property bool skipFrame: !directory && (imageFailed || preview.kind === "error" ||
        preview.errorCode.length > 0 || (photosOnly && preview.kind !== "image"))
    // A changed model can precede the text node's first rendered frame.
    // Refresh once after presentation, before freezing the return texture.
    property bool capturePending: false
    onWaitingForFrameChanged: if (!waitingForFrame && visible) capturePending = true
    onBodyTextChanged: if (visible) capturePending = true
    Connections {
        target: quickView.capturePending && quickView.visible
                ? quickView.motionStage.Window.window : null
        function onFrameSwapped(): void {
            quickView.capturePending = false;
            quickView.flight.refreshTarget();
        }
    }
    onPlayingChanged: {
        scanOffset = 0;
        remainingSlides = playing ? Math.max(0, browseCount - 1) : 0;
    }
    function slideDuration(seconds) {
        //: %1 is the slideshow interval in seconds.
        return qsTr("%1 s").arg(Format.number(seconds));
    }
    component SlideInterval: HicsMenuItem {
        required property int seconds
        objectName: "quickSeconds-" + seconds
        text: quickView.slideDuration(seconds)
        checked: quickView.slideSeconds === seconds
        Accessible.checkable: true
        onTriggered: quickView.slideSeconds = seconds
    }
    function nextSlide() {
        if (!playing || !host.active || browseCount < 2 || browsePosition < 0) {
            playing = false;
            return;
        }
        // Only a successfully displayed frame earns another traversal.
        if (!scanOffset && !skipFrame && !(photosOnly && directory))
            remainingSlides = browseCount - 1;
        const tree = sourceView.readyTreeItem;
        for (let scanned = 0; scanned < 64 && remainingSlides > 0; ++scanned) {
            --remainingSlides;
            const index = (browsePosition + ++scanOffset) % browseCount;
            const candidate = selectionView ? selectedRows[index] : tree ? tree.rows[index] : index;
            if (photosOnly) {
                if (tree ? candidate.directory : sourceModel.isDirectoryRow(candidate))
                    continue;
                const name = tree ? candidate.name : sourceModel.rowName(candidate);
                if (!/\.(?:jpe?g|jfif|png|gif|webp|bmp|avif|svg)$/i.test(name))
                    continue;
            }
            const delta = scanOffset;
            scanOffset = 0;
            if (!advance(delta, true))
                playing = false;
            return;
        }
        if (!remainingSlides)
            playing = false;
    }
    /// The name a screen reader hears: the dialog kind and the file being previewed.
    //: %1 is a displayed file or folder name.
    readonly property string accessibleName: entryName.length ? qsTr("Quick view: %1").arg(
                                                                    Format.displayName(entryName)) :
                                                                qsTr("Quick view")
    property bool imageFailed: false
    property bool mediaFailed: false
    property Item returnFocusItem
    readonly property bool cachedAvailable: cachedPreview.kind === "image"
                                            && cachedPreview.imageSource.length > 0
    readonly property bool cachedImageReady: cachedAvailable && image.source
                                             === cachedPreview.imageSource && image.status
                                             === Image.Ready
    readonly property bool mediaPreview: !directory && !preview.busy && (preview.kind === "video"
                                                                         || preview.kind
                                                                         === "audio")
    readonly property MediaPlayer mediaPlayer: mediaLoader.item
    readonly property bool mediaLoading: mediaPreview && !mediaFailed && mediaPlayer !== null
                                         && mediaPlayer.mediaStatus !== MediaPlayer.LoadedMedia
                                         && mediaPlayer.mediaStatus !== MediaPlayer.BufferingMedia
                                         && mediaPlayer.mediaStatus !== MediaPlayer.BufferedMedia
                                         && mediaPlayer.mediaStatus !== MediaPlayer.StalledMedia
                                         && mediaPlayer.mediaStatus !== MediaPlayer.EndOfMedia
    // A folder preview owns its selection and never joins either pane's context.
    property FolderModel folderPreview: null
    function releaseFolder() {
        if (folderPreview) {
            folderPreview.stopWatching();
            folderPreview.destroy();
            folderPreview = null;
        }
    }
    function folderMessage() {
        if (!folderPreview)
            return qsTr("A folder. Open it to see what is inside.");
        if (folderPreview.error.length)
            return folderPreview.error;
        if (folderPreview.busy)
            return qsTr("Preparing preview…");
        return folderPreview.count ? "" : qsTranslate("FolderPlaceholder", "Empty folder");
    }
    readonly property string bodyText: directory ? folderMessage() : progress.cancelling ? "" :
                                                                                           progress.pending
                                                                                           ? qsTr("Preparing preview…") :
                                                                                             preview.kind
                                                                                             === "text"
                                                                                             ? preview.text :
                                                                                               preview.kind
                                                                                               === "image"
                                                                                               ? (imageFailed
                                                                                                  ? qsTr("The image could not be decoded.") :
                                                                                                    qsTr("Image preview")) :
                                                                                                 (preview.kind
                                                                                                  === "audio"
                                                                                                  || preview.kind
                                                                                                  === "video")
                                                                                                 ? entryName :
                                                                                                   errorText(
                                                                                                       preview.errorCode)
    signal openRequested(string uri, string name)
    /// Reported once the dialog is open: whether the keyboard focus really moved inside
    /// it. The probe and the accessibility bridge use this instead of reading focus
    /// themselves (REQ-A11Y-016).
    signal a11yOpened(bool focusInside)
    function showFromView(view, name, uri, directory, requestedRow = view.currentIndex) {
        sourceView = view;
        selectionView = view.selectionCount > 1 ? view : null;
        if (!selectionView) {
            previewIdentity = view.treeActive ? "" : view.activeDirectoryModel.rowIdentity(requestedRow);
            showFor(name, uri, directory);
            return;
        }
        const index = view.treeActive ? selectedRows.findIndex(item => item.uri === uri) :
                                       selectedRows.indexOf(requestedRow);
        if (!showSelected(Math.max(0, index)))
            selectionView = null;
    }
    function showSelected(position) {
        const item = selectedRows[position];
        if (item === undefined)
            return false;
        const model = selectionView.activeDirectoryModel;
        if (selectionView.treeActive) {
            if (!model.treeIsSelected(item.uri))
                return false;
            showFor(item.name, item.uri, item.directory);
        } else {
            const uri = model.rowUri(item);
            if (!uri.length || !model.isRowSelected(item))
                return false;
            previewIdentity = model.rowIdentity(item);
            showFor(model.rowName(item), uri, model.isDirectoryRow(item));
        }
        lastPosition = position;
        return true;
    }
    function reconcilePreview() {
        if (!selectionView || !opened)
            return;
        const model = selectionView.activeDirectoryModel;
        if (model.busy || model.refreshing || model.sorting)
            return;
        if (previewPosition >= 0)
            lastPosition = previewPosition;
        else if (!showSelected(Math.min(lastPosition, selectedRows.length - 1)))
            close();
    }
    function browseTarget(delta, wrap) {
        if (selectionView) {
            const count = selectedRows.length;
            const model = selectionView.activeDirectoryModel;
            if (!opened || model.busy || model.refreshing || model.sorting ||
                    count < 2 || previewPosition < 0)
                return -1;
            const next = previewPosition + delta;
            return wrap ? (next + count) % count : next >= 0 && next < count ? next : -1;
        }
        const view = returnFocusItem;
        if (!view || !opened || !canBrowse)
            return -1;
        const model = view.activeDirectoryModel;
        const tree = view.readyTreeItem;
        const count = tree ? tree.rows.length : model.count;
        const row = sourceView ? browsePosition : tree ? tree.indexOfUri(entryUri) : view.currentIndex;
        if (row < 0 || row >= count || (!tree && model.rowUri(row) !== entryUri))
            return -1;
        const next = wrap ? (row + delta + count) % count : row + delta;
        return next >= 0 && next < count ? next : -1;
    }
    function advance(delta, wrap) {
        if (!wrap)
            playing = false;
        const next = browseTarget(delta, wrap);
        if (next < 0)
            return false;
        if (selectionView)
            return showSelected(next);
        const view = returnFocusItem;
        const model = view.activeDirectoryModel;
        const tree = view.readyTreeItem;
        if (tree) {
            const item = tree.rows[next];
            if (!item || !item.uri)
                return false;
            tree.currentIndex = next;
            tree.currentUri = item.uri;
            tree.directoryModel.treeSelectUri(item.uri, 0);
            tree.positionViewAtIndex(next, ListView.Contain);
            showFor(item.name, item.uri, item.directory);
            return true;
        }
        const uri = model.rowUri(next);
        if (!uri.length)
            return false;
        model.selectRow(next, 0);
        view.currentIndex = next;
        previewIdentity = model.rowIdentity(next);
        showFor(model.rowName(next), uri, model.isDirectoryRow(next));
        return true;
    }
    function openExternal() {
        const uri = entryUri;
        const name = entryName;
        close();
        openRequested(uri, name);
    }
    function errorText(code) {
        switch (code) {
        case "":
            return qsTr("No preview is available for this type. Open the file to view it.");
        case "unsupported":
            return qsTr("No preview is available for this type. Open the file to view it.");
        case "encoding_unsupported":
            return qsTr("This text encoding is not supported by quick preview.");
        case "image_too_large":
            return qsTr("The image is too large for quick preview.");
        case "source_changed":
            return qsTr("The file changed while the preview was being prepared. Try again.");
        case "not_regular":
            return qsTr(
                        "Quick preview supports regular files. Symbolic links and special files are not followed.");
        case "invalid_media":
            return qsTr("This media file is damaged or unsupported.");
        case "timeout":
            return qsTr("Preparing the preview took too long. Try again.");
        case "helper_unavailable":
            return qsTr("The preview helper is not installed or could not be started.");
        case "read_failed":
            return qsTr("The file could not be read for preview.");
        case "decode_failed":
            return qsTr("The image could not be decoded.");
        default:
            return qsTr("The preview could not be prepared.");
        }
    }
    function stopMedia() {
        if (mediaPlayer) {
            mediaPlayer.stop();
            mediaPlayer.source = "";
        }
        mediaFailed = false;
    }
    function reportMediaFailure() {
        if (preview.mediaSource.length > 0) {
            mediaFailed = true;
            preview.mediaFailed(preview.mediaSource);
        }
    }
    function isMediaUri(uri) {
        const mediaPattern = new RegExp("[.](mp4|m4v|mov|mkv|avi|webm|mp3|ogg|oga|"
                                        + "flac|wav|m4a|m4b|m4p|aac|f4a|f4b|3gp|3g2)$", "i");
        return mediaPattern.test(uri);
    }
    function showFor(name, uri, isDirectory) {
        // Stop rendering the old source before either of the new identifying fields changes.
        stopMedia();
        fullPreviewDelay.stop();
        preview.cancel();
        cachedPreview.cancel();
        imageFailed = false;
        releaseFolder();
        canvas.reset();
        entryName = name;
        entryUri = uri;
        if (flight.running && flight.expanded) updateFlightSource();
        directory = isDirectory;
        if (directory) {
            folderPreview = folderFactory.createObject(quickView);
            if (folderPreview) {
                const local = folderPreview.localDestination(uri);
                if (local.startsWith(folderPreview.rootLocation()))
                    folderPreview.loadProjection(local);
                else
                    releaseFolder();
            }
        } else {
            if (isMediaUri(uri)) {
                // Audio/video must reach QtMultimedia immediately; there is no
                // thumbnail-first path for the MediaPlayer route (THM-073).
                mediaLoader.active = true;
                preview.inspectPlayback(uri);
            } else {
                // Publish a cached TMS/L2 thumbnail first; the full decoder starts
                // only after the cached frame can be presented (THM-071). A cache
                // miss starts the full preview immediately from the handler below.
                cachedPreview.inspectCached(uri);
            }
        }
        if (!visible)
            open();
    }
    /// What a screen reader hears for this modal (REQ-A11Y-008/016). Qt publishes a Popup
    /// as a nameless `Dialog` for its popup item, and that item cannot be reached from QML
    /// to carry an attached name. The dialog therefore publishes its *content* as the
    /// named object: the column below is the dialog body, and the title names the entry.
    /// The header is where the visible dialog title lives, so both say the same thing.
    onOpened: {
        forceActiveFocus();
        // `Qt.callLater` waits for the content to be laid out, then reports the focus.
        Qt.callLater(() => quickView.a11yOpened(quickView.activeFocus || (quickView.contentItem
                                                                          && quickView.contentItem.activeFocus)));
    }
    onAboutToHide: {
        capturePending = false;
        updateFlightSource();
        flight.expanded = false;
        // Do not flash an unsupported-file message while the cancelled request fades out.
        progress.cancelling = progress.pending;
        fullPreviewDelay.stop();
        if (cachedPreview.busy)
            cachedPreview.cancel();
        if (preview.busy)
            preview.cancel();
        playing = false;
        stopMedia();
    }
    onClosed: {
        sourceView = null;
        selectionView = null;
        previewIdentity = "";
        releaseFolder();
        fullPreviewDelay.stop();
        stopMedia();
        preview.cancel();
        cachedPreview.cancel();
        progress.cancelling = false;
        if (returnFocusItem)
            returnFocusItem.forceActiveFocus();
    }
    Component {
        id: folderFactory
        FolderModel {
            id: listing
            function selectContents() {
                if (quickView.folderPreview === listing && !busy && !error.length && count)
                    selectAll();
            }
            onBusyChanged: if (!busy)
                               Qt.callLater(selectContents)
        }
    }
    objectName: "quickView"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(800, parent ? parent.width - 32 : 800)
    height: Math.min(600, parent ? parent.height - 32 : 600)
    padding: Theme.space2XL
    modal: true
    closePolicy: Popup.CloseOnPressOutside | Popup.CloseOnEscape
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.blobLargeRadius
        border.width: 1
        border.color: Theme.outline
    }
    header: ColumnLayout {
        spacing: Theme.spaceXS
        ScrollView {
            id: nameScroll
            Layout.fillWidth: true
            Layout.topMargin: Theme.space2XL
            Layout.leftMargin: Theme.space2XL
            Layout.rightMargin: Theme.space2XL
            Layout.preferredHeight: Math.min(headerName.implicitHeight, quickView.height / 4)
            contentWidth: availableWidth
            contentHeight: headerName.implicitHeight
            clip: true
            ScrollBar.horizontal.policy: ScrollBar.AlwaysOff
            Label {
                id: headerName
                objectName: "quickViewHeader"
                width: nameScroll.availableWidth
                text: quickView.entryName
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
                font.pixelSize: Theme.fontLarge
                font.family: Theme.fontFamily
                color: Theme.mOnSurface
                Accessible.name: text
                // Keep the extension in view even with a very large font.
                onTextChanged: Qt.callLater(revealEnd)
                onImplicitHeightChanged: Qt.callLater(revealEnd)
                function revealEnd() {
                    nameScroll.contentItem.contentY = Math.max(0, implicitHeight - nameScroll.availableHeight);
                }
            }
        }
        Label {
            objectName: "quickViewPosition"
            visible: quickView.browsePosition >= 0 && quickView.browsePosition < quickView.browseCount
            Layout.leftMargin: Theme.space2XL
            Layout.rightMargin: Theme.space2XL
            Layout.bottomMargin: Theme.spaceM
            Layout.fillWidth: true
            text: !visible ? "" : quickView.selectionView ?
                  //: %1 is the current position and %2 the number of selected entries.
                  qsTr("Selected · %1 of %2").arg(Format.number(quickView.browsePosition + 1)).arg(
                      Format.number(quickView.browseCount)) :
                  qsTranslate("GalleryView", "%1 of %Ln", "", quickView.browseCount).arg(
                      Format.number(quickView.browsePosition + 1))
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
            color: Theme.mOnSurfaceVariant
            font.pixelSize: Theme.fontSmall
            Accessible.name: text
        }
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceM
        BusyIndicator {
            id: progress
            property bool cancelling: false
            readonly property bool pending: cachedPreview.busy || fullPreviewDelay.running
                                            || preview.busy || image.status === Image.Loading
                                            || quickView.mediaLoading
            objectName: "quickViewProgress"
            Layout.alignment: Qt.AlignHCenter
            running: pending && !Motion.reduced
            visible: pending
            Accessible.name: qsTr("Preparing preview")
        }
        Item {
            Layout.fillWidth: true
            Layout.fillHeight: true
            Flickable {
                id: canvas
                objectName: "quickImageCanvas"
                anchors.fill: parent
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                visible: !quickView.directory && !quickView.imageFailed &&
                         ((preview.kind === "image" && preview.imageSource.length > 0) ||
                          quickView.cachedAvailable)
                readonly property bool ready: visible && copyPreview.visible
                readonly property real fit: Math.min(width / Math.max(1, image.implicitWidth),
                                                      height / Math.max(1, image.implicitHeight))
                // Qt Quick reports the texture in logical units (pixels divided by DPR).
                // Preserve that size for one physical pixel per decoded preview pixel.
                property bool actual: false
                property real zoom: 1
                readonly property real factor: actual ? 1 : fit * zoom
                contentWidth: Math.max(width, image.width)
                contentHeight: Math.max(height, image.height)
                interactive: ready && (contentWidth > width || contentHeight > height)

                function panBy(dx, dy) {
                    const step = Math.max(1, Math.min(width, height) * 0.1);
                    contentX = Math.max(0, Math.min(contentWidth - width, contentX + dx * step));
                    contentY = Math.max(0, Math.min(contentHeight - height, contentY + dy * step));
                }
                function reset() {
                    cancelFlick();
                    actual = false;
                    zoom = 1;
                    contentX = 0;
                    contentY = 0;
                }
                function resizeAt(x, y, pixels, level) {
                    if (!ready || !image.width || !image.height)
                        return;
                    cancelFlick();
                    const u = (contentX + x - image.x) / image.width;
                    const v = (contentY + y - image.y) / image.height;
                    actual = pixels;
                    zoom = Math.max(1, Math.min(8, level));
                    contentX = Math.max(0, Math.min(contentWidth - width, u * image.width - x));
                    contentY = Math.max(0, Math.min(contentHeight - height, v * image.height - y));
                }
                function changeZoom(step, x, y) {
                    resizeAt(x, y, false, factor / fit * step);
                }
                Image {
                    id: image
                    objectName: "quickViewImage"
                    onStatusChanged: if (status === Image.Error)
                                         quickView.imageFailed = true;
                    onSourceChanged: canvas.reset()
                    x: (canvas.contentWidth - width) / 2
                    y: (canvas.contentHeight - height) / 2
                    width: implicitWidth * canvas.factor
                    height: implicitHeight * canvas.factor
                    source: preview.kind === "image" && preview.imageSource.length > 0 ?
                                preview.imageSource : cachedPreview.imageSource
                    asynchronous: true
                    cache: false
                    fillMode: Image.PreserveAspectFit
                    smooth: !canvas.actual
                    sourceSize.width: 1600
                    sourceSize.height: 1200
                    Accessible.role: Accessible.Graphic
                    Accessible.name: quickView.entryName
                    TapHandler {
                        enabled: canvas.ready
                        onDoubleTapped: (eventPoint, button) => {
                            const pos = image.mapToItem(canvas, eventPoint.position);
                            canvas.resizeAt(pos.x, pos.y, !canvas.actual, 1);
                        }
                    }
                    WheelHandler {
                        enabled: canvas.ready
                        onWheel: event => {
                            const pos = image.mapToItem(canvas, event.x, event.y);
                            canvas.changeZoom(event.angleDelta.y > 0 ? 1.25 : 0.8, pos.x, pos.y);
                            event.accepted = true;
                        }
                    }
                }
            }
            DocumentScroll {
                id: quickTextScroll
                anchors.fill: parent
                visible: !quickView.directory && !preview.busy && preview.kind === "text"
                clip: true
                TextArea {
                    id: quickText
                    objectName: "quickViewText"
                    text: preview.text
                    ContextMenu.menu: ReadOnlyTextMenu { editor: quickText }
                    onTextChanged: {
                        cursorPosition = 0;
                        quickTextScroll.rewind();
                    }
                    readOnly: true
                    selectByMouse: true
                    persistentSelection: true
                    implicitHeight: Math.min(Math.max(Theme.touchTargetSize, contentHeight
                                                      + topPadding + bottomPadding), Math.max(
                                                 Theme.touchTargetSize, 40 * quickMetrics.height
                                                 + topPadding + bottomPadding))
                    height: implicitHeight
                    font.pixelSize: Theme.fontNormal
                    wrapMode: TextEdit.Wrap
                    textFormat: TextEdit.PlainText
                    color: Theme.mOnSurface
                    selectionColor: Theme.primaryContainer
                    selectedTextColor: Theme.mOnPrimaryContainer
                    font.family: Theme.fontFamily
                    Accessible.name: qsTr("File text preview")
                    background: Rectangle {
                        color: Theme.surfaceContainer
                        radius: Theme.radiusSmall
                        border.width: parent.activeFocus ? Theme.focusStrokeWidth : 0
                        border.color: Theme.focusRingColor
                    }
                    FontMetrics {
                        id: quickMetrics
                        font: quickText.font
                    }
                }
            }
            Loader {
                id: videoSurface
                objectName: "quickViewVideoSurface"
                anchors.fill: parent
                active: !quickView.directory && !preview.busy && preview.kind === "video" &&
                        !quickView.mediaFailed
                sourceComponent: Component {
                    VideoOutput {
                        objectName: "quickViewVideo"
                        anchors.fill: parent
                        fillMode: VideoOutput.PreserveAspectFit
                    }
                }
            }
            ColumnLayout {
                objectName: "quickViewAudio"
                anchors.centerIn: parent
                width: Math.min(parent.width, Theme.scaled(480))
                visible: !quickView.directory && !preview.busy && preview.kind === "audio" &&
                         !quickView.mediaFailed
                spacing: Theme.spaceM
                MaterialIcon {
                    Layout.alignment: Qt.AlignHCenter
                    symbol: "audiotrack"
                    color: Theme.primary
                    font.pixelSize: Theme.iconHero
                }
                Label {
                    Layout.fillWidth: true
                    text: quickView.entryName
                    color: Theme.mOnSurface
                    font.family: Theme.fontFamily
                    font.pixelSize: Theme.fontLarge
                    elide: Text.ElideMiddle
                    horizontalAlignment: Text.AlignHCenter
                    textFormat: Text.PlainText
                }
            }
            ListView {
                id: contents
                objectName: "quickViewContents"
                anchors.fill: parent
                clip: true
                model: quickView.folderPreview
                visible: quickView.directory && !quickView.bodyText.length
                Accessible.role: Accessible.List
                Accessible.name: quickView.accessibleName
                ScrollBar.vertical: ScrollBar {}
                delegate: Rectangle {
                    id: child
                    required property string name
                    required property bool isSelected
                    width: contents.width
                    height: Math.max(Theme.scaled(40), childName.implicitHeight + 2 * Theme.spaceS)
                    color: isSelected ? Theme.primaryContainer : Theme.surfaceContainerHigh
                    Accessible.role: Accessible.ListItem
                    Accessible.name: name
                    Accessible.selectable: true
                    Accessible.selected: isSelected
                    Label {
                        id: childName
                        anchors.fill: parent
                        anchors.margins: Theme.spaceS
                        text: child.name
                        textFormat: Text.PlainText
                        elide: Text.ElideMiddle
                        color: child.isSelected ? Theme.mOnPrimaryContainer : Theme.mOnSurface
                        verticalAlignment: Text.AlignVCenter
                        Accessible.ignored: true
                    }
                }
            }
            Label {
                objectName: "quickViewBody"
                anchors.fill: parent
                visible: quickView.directory ? !contents.visible : progress.pending
                                               || quickView.imageFailed || (preview.kind
                                                                            !== "image"
                                                                            && preview.kind
                                                                            !== "text"
                                                                            && preview.kind
                                                                            !== "audio"
                                                                            && preview.kind
                                                                            !== "video")
                text: quickView.bodyText
                color: Theme.mOnSurfaceVariant
                wrapMode: Text.Wrap
                verticalAlignment: Text.AlignTop
                font.family: Theme.fontFamily
                textFormat: Text.PlainText
            }
        }
        Label {
            Layout.fillWidth: true
            visible: !quickView.directory && !preview.busy && preview.truncated &&
                     !quickView.imageFailed

            objectName: "quickViewLimitNotice"
            text: preview.kind === "image" ? qsTr(
                                                 "Image too large. Showing an enlarged thumbnail.") :
                                             qsTr("Only the first 64 KiB or 40 lines are shown.")
            Accessible.role: Accessible.StaticText
            Accessible.name: text
            font.pixelSize: Theme.fontSmall
            color: Theme.mOnSurfaceVariant
            wrapMode: Text.Wrap
        }
        Item {
            id: timeline
            readonly property int durationMs: quickView.mediaPlayer?.duration ?? 0
            readonly property int positionMs: quickView.mediaPlayer?.position ?? 0
            readonly property int fraction: Math.min(10000, Math.max(0,
                     Math.round(10000 * hover.point.position.x / Math.max(1, width))))
            readonly property bool observing: visible && hover.hovered && durationMs > 0
            readonly property string sourceUri: quickView.entryUri
            function stamp(ms: real): string {
                const seconds = Math.floor(ms / 1000);
                const hours = Math.floor(seconds / 3600);
                const minutes = Math.floor(seconds / 60) % 60;
                return (hours ? hours + ":" : "") + String(minutes).padStart(2, "0")
                       + ":" + String(seconds % 60).padStart(2, "0");
            }
            function refresh(): void {
                request.stop();
                still.cancel();
                if (observing)
                    request.restart();
            }
            onObservingChanged: refresh()
            onFractionChanged: refresh()
            onSourceUriChanged: refresh()
            objectName: "videoTimeline"
            Layout.fillWidth: true
            Layout.preferredHeight: Theme.touchTargetSize
            visible: quickView.opened && videoSurface.active && durationMs > 0 &&
                     preview.requestedUri === sourceUri
            Accessible.role: Accessible.ProgressBar
            Accessible.name: clock.text
            Rectangle {
                width: parent.width
                height: Theme.scaled(5)
                radius: height / 2
                color: Theme.surfaceContainerHighest
                Rectangle {
                    width: parent.width * Math.min(1, timeline.positionMs / Math.max(1, timeline.durationMs))
                    height: parent.height
                    radius: parent.radius
                    color: Theme.primary
                }
                Rectangle {
                    visible: timeline.observing
                    width: Theme.scaled(12)
                    height: width
                    radius: width / 2
                    anchors.verticalCenter: parent.verticalCenter
                    x: (parent.width - width) * timeline.fraction / 10000
                    color: Theme.primary
                }
            }
            Label {
                id: clock
                objectName: "videoClock"
                anchors.centerIn: parent
                text: timeline.stamp(timeline.observing ? timeline.durationMs * timeline.fraction / 10000
                                                       : timeline.positionMs) + " / " + timeline.stamp(timeline.durationMs)
                color: Theme.onSurface
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontBodyLarge
            }
            HoverHandler {
                id: hover
            }
            Timer {
                id: request
                onTriggered: {
                    if (timeline.observing)
                        still.inspectVideoPosition(timeline.sourceUri, timeline.fraction);
                }
                interval: 100
            }
            PreviewModel {
                id: still
                objectName: "videoStillModel"
            }
            Rectangle {
                visible: timeline.observing && still.kind === "image" &&
                         still.requestedUri === timeline.sourceUri && picture.status === Image.Ready
                width: Math.min(timeline.width, Theme.scaled(260))
                height: Math.min(width * 9 / 16, videoSurface.height)
                anchors.bottom: parent.top
                anchors.bottomMargin: Theme.spaceS
                x: Math.max(0, Math.min(timeline.width - width, hover.point.position.x - width / 2))
                radius: Theme.radiusDialog
                color: Theme.surfaceContainerHigh
                border.color: Theme.outline
                Image {
                    id: picture
                    objectName: "videoStill"
                    anchors.fill: parent
                    anchors.margins: Theme.spaceS
                    fillMode: Image.PreserveAspectFit
                    cache: false
                    source: still.imageSource
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            Label {
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                text: copyPreview.failed ? qsTr("Could not copy preview") : Format.displayLocation(quickView.entryUri)
                color: copyPreview.failed ? Theme.error : Theme.mOnSurfaceVariant
                elide: Text.ElideMiddle
                font.pixelSize: Theme.fontSmall
                textFormat: Text.PlainText
            }
            ToolbarButton {
                id: zoomOut
                objectName: "quickZoomOut"
                visible: canvas.ready
                enabled: canvas.factor > canvas.fit
                onClicked: canvas.changeZoom(0.8, canvas.width / 2, canvas.height / 2)
                text: qsTranslate("GalleryView", "Zoom out")
                symbol: "remove"
                compact: true
            }
            ToolbarButton {
                id: zoomIn
                objectName: "quickZoomIn"
                visible: canvas.ready
                enabled: canvas.factor < canvas.fit * 8
                onClicked: canvas.changeZoom(1.25, canvas.width / 2, canvas.height / 2)
                text: qsTranslate("GalleryView", "Zoom in")
                symbol: "add"
                compact: true
            }
            ToolbarButton {
                id: actualSize
                objectName: "quickActualSize"
                visible: canvas.ready
                checked: canvas.actual
                onClicked: canvas.resizeAt(canvas.width / 2, canvas.height / 2, true, 1)
                text: "1:1"
                toolTipText: qsTr("Preview at one screen pixel per preview pixel")
                Accessible.name: toolTipText
            }
            ToolbarButton {
                id: fitImage
                objectName: "quickFit"
                visible: canvas.ready
                onClicked: canvas.reset()
                text: qsTranslate("GalleryView", "Fit")
                symbol: "fit_screen"
                compact: true
            }
            ToolbarButton {
                id: copyPreview
                property bool failed: false
                readonly property string frame: preview.imageSource
                onFrameChanged: failed = false
                onClicked: failed = !cutLifecycle.copyPreview(frame)
                objectName: "copyPreviewImage"
                visible: preview.kind === "image" && !preview.busy && !quickView.directory
                         && image.status === Image.Ready && image.source.toString() === frame
                         && preview.requestedUri === quickView.entryUri && frame.startsWith(
                             "image://hics/")
                text: qsTr("Copy preview image")
                symbol: "content_copy"
                compact: true
            }
        }
    }
    footer: Item {
        objectName: "quickViewFooter"
        implicitHeight: Theme.scaled(64)
        RowLayout {
            anchors.fill: parent
            anchors.margins: Theme.space2XL
            anchors.topMargin: Theme.spaceM
            ToolbarButton {
                id: previousButton
                onClicked: quickView.advance(-1, false)
                objectName: "quickViewPrevious"
                compact: true
                symbol: "chevron_left"
                text: qsTranslate("GalleryView", "Previous")
                enabled: quickView.browseTarget(-1, false) >= 0
            }
            ToolbarButton {
                id: slideButton
                onClicked: quickView.playing = !quickView.playing
                objectName: "quickSlide"
                symbol: quickView.playing ? "pause" : "play_arrow"
                text: quickView.playing ? qsTr("Stop slideshow") : qsTr("Slideshow")
                compact: externalAction.visible || quickView.width < Theme.scaled(740)
                checked: quickView.playing
                enabled: quickView.selectionView ? quickView.selectedRows.length > 1 : quickView.canBrowse
            }
            ToolbarButton {
                id: nextButton
                onClicked: quickView.advance(1, false)
                objectName: "quickViewNext"
                compact: true
                symbol: "chevron_right"
                text: qsTranslate("GalleryView", "Next")
                enabled: quickView.browseTarget(1, false) >= 0
            }
            ToolbarButton {
                id: slideOptions
                objectName: "quickSlideOptions"
                onClicked: {
                    quickView.playing = false;
                    slideMenu.popup(slideOptions, 0, -slideMenu.implicitHeight);
                }
                text: quickView.slideDuration(quickView.slideSeconds)
                symbol: "timer"
                toolTipText: qsTr("Slideshow settings")
                Accessible.description: toolTipText
                visible: slideButton.enabled
                HicsMenu {
                    id: slideMenu
                    objectName: "quickSlideMenu"
                    HicsMenuItem {
                        objectName: "quickSlideScope"
                        text: quickView.selectionView ? qsTr("Selected items") : qsTr("All items")
                        checked: !quickView.photosOnly
                        Accessible.checkable: true
                        onTriggered: quickView.photosOnly = false
                    }
                    HicsMenuItem {
                        objectName: "quickSlidePhotos"
                        text: qsTr("Images only")
                        checked: quickView.photosOnly
                        Accessible.checkable: true
                        onTriggered: quickView.photosOnly = true
                    }
                    MenuSeparator {}
                    SlideInterval { seconds: 1 }
                    SlideInterval { seconds: 2 }
                    SlideInterval { seconds: 4 }
                    SlideInterval { seconds: 8 }
                }
            }
            Item {
                Layout.fillWidth: true
            }
            ToolbarButton {
                id: externalAction
                onClicked: quickView.openExternal()
                objectName: "quickViewExternal"
                compact: externalMetrics.advanceWidth(text) + Theme.scaled(360) > quickView.width
                symbol: compact ? "open_in_new" : ""
                text: qsTr("Open externally")
                visible: !quickView.directory && !preview.busy && (quickView.imageFailed || preview.errorCode === "timeout"
                                                                   || preview.errorCode
                                                                   === "invalid_media")
            }
            ToolbarButton {
                id: retryButton
                onClicked: {
                    quickView.imageFailed = false;
                    quickView.stopMedia();
                    preview.inspectPlayback(quickView.entryUri);
                }
                objectName: "quickViewRetry"
                compact: externalAction.visible
                symbol: compact ? "refresh" : ""
                text: qsTr("Retry")
                visible: !quickView.directory && !preview.busy && (preview.kind === "error"
                                                                   || quickView.imageFailed)
            }
            ToolbarButton {
                id: closeButton
                onClicked: quickView.close()
                objectName: "quickViewClose"
                compact: externalAction.visible
                symbol: compact ? "close" : ""
                text: qsTr("Close")
            }
        }
    }
    Connections {
        function onActiveChanged() {
            if (!quickView.host.active)
                quickView.playing = false;
        }
        target: quickView.host
    }
    Timer {
        onTriggered: quickView.nextSlide()
        interval: quickView.scanOffset || quickView.skipFrame ||
                  (quickView.photosOnly && quickView.directory) ? 16 : quickView.slideSeconds * 1000
        repeat: true
        running: quickView.opened && quickView.playing && !quickView.waitingForFrame
    }
    Shortcut {
        sequences: ["Ctrl++", "Ctrl+="]
        enabled: quickView.activeFocus && canvas.ready && zoomIn.enabled
        onActivated: zoomIn.click()
    }
    Shortcut {
        sequences: ["Ctrl+-"]
        enabled: quickView.activeFocus && canvas.ready && zoomOut.enabled
        onActivated: zoomOut.click()
    }
    Shortcut {
        sequences: ["Ctrl+0"]
        enabled: quickView.activeFocus && canvas.ready && fitImage.enabled
        onActivated: fitImage.click()
    }
    Shortcut {
        sequences: ["Ctrl+1"]
        enabled: quickView.activeFocus && canvas.ready && actualSize.enabled
        onActivated: actualSize.click()
    }
    Shortcut {
        sequence: "Home"
        enabled: quickView.activeFocus && contents.visible
        onActivated: contents.positionViewAtBeginning()
    }
    Shortcut {
        sequence: "End"
        enabled: quickView.activeFocus && contents.visible
        onActivated: contents.positionViewAtEnd()
    }
    Shortcut {
        sequence: "PgDown"
        enabled: quickView.opened && contents.visible
        onActivated: contents.contentY = Math.min(Math.max(0, contents.contentHeight - contents.height),
                                                  contents.contentY + contents.height)
    }
    Shortcut {
        sequence: "PgUp"
        enabled: quickView.opened && contents.visible
        onActivated: contents.contentY = Math.max(0, contents.contentY - contents.height)
    }
    Shortcut {
        onActivated: quickView.close()
        sequence: "Space"
        autoRepeat: false
        // Tab puts Space under the focused button's control, including Copy image.
        enabled: quickView.visible && !slideMenu.visible && !slideOptions.visualFocus && !zoomIn.visualFocus && !zoomOut.visualFocus
                 && !actualSize.visualFocus && !fitImage.visualFocus && !copyPreview.visualFocus && !previousButton.visualFocus
                 && !slideButton.visualFocus && !nextButton.visualFocus && !externalAction.visualFocus
                 && !retryButton.visualFocus && !closeButton.visualFocus
    }
    Shortcut {
        sequence: "Shift+Left"
        enabled: quickView.opened && canvas.interactive
        onActivated: canvas.panBy(-1, 0)
    }
    Shortcut {
        sequence: "Shift+Right"
        enabled: quickView.opened && canvas.interactive
        onActivated: canvas.panBy(1, 0)
    }
    Shortcut {
        sequence: "Shift+Up"
        enabled: quickView.opened && canvas.interactive
        onActivated: canvas.panBy(0, -1)
    }
    Shortcut {
        sequence: "Shift+Down"
        enabled: quickView.opened && canvas.interactive
        onActivated: canvas.panBy(0, 1)
    }
    Shortcut {
        onActivated: quickView.advance(-1, false)
        sequences: ["Left", "Up"]
        enabled: quickView.opened && !quickText.activeFocus
    }
    Shortcut {
        onActivated: quickView.advance(1, false)
        sequences: ["Right", "Down"]
        enabled: quickView.opened && !quickText.activeFocus
    }
    Shortcut {
        onActivated: quickView.openExternal()
        sequences: ["Return", "Enter"]
        enabled: quickView.opened && !quickView.directory
    }
    PreviewModel {
        id: preview
        objectName: "previewModel"
    }
    PreviewModel {
        id: cachedPreview
        objectName: "quickViewCachedPreview"
    }
    Timer {
        id: fullPreviewDelay
        onTriggered: {
            if (quickView.visible && !quickView.directory && quickView.entryUri.length > 0)
                preview.inspectPlayback(quickView.entryUri);
        }
        interval: 250
        repeat: false
    }
    Connections {
        function onImageSourceChanged() {
            if (cachedPreview.imageSource.length > 0)
                fullPreviewDelay.restart();
        }
        function onErrorCodeChanged() {
            if (cachedPreview.errorCode.length > 0) {
                fullPreviewDelay.stop();
                if (quickView.visible && !quickView.directory && quickView.entryUri.length > 0)
                    preview.inspectPlayback(quickView.entryUri);
            }
        }
        target: cachedPreview
    }
    // QtMultimedia can initialize GPU and audio devices at construction.
    // Keep the first player for subsequent media, clearing its source on close.
    Loader {
        id: mediaLoader
        objectName: "quickViewMediaLoader"
        visible: false
        active: false
        sourceComponent: Component {
            MediaPlayer {
                onMediaStatusChanged: status => {
                    if (status === MediaPlayer.InvalidMedia)
                        quickView.reportMediaFailure();
                }
                onErrorOccurred: (error, errorString) => {
                    if (error !== MediaPlayer.NoError)
                        quickView.reportMediaFailure();
                }
                objectName: "quickViewMedia"
                audioOutput: AudioOutput {
                    objectName: "quickViewAudioOutput"
                }
                videoOutput: videoSurface.item
                autoPlay: true
            }
        }
    }
    Connections {
        function onMediaSourceChanged() {
            if (preview.mediaSource.length > 0) {
                quickView.mediaFailed = false;
                mediaLoader.active = true;
            }
            const player = quickView.mediaPlayer;
            if (player) {
                player.stop();
                player.source = preview.mediaSource;
            } else if (preview.mediaSource.length > 0) {
                quickView.reportMediaFailure();
            }
        }
        target: preview
    }
    FontMetrics {
        id: externalMetrics
        font: externalAction.font
    }
}
