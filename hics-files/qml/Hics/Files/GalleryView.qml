pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

// One current-entry decoder and a bounded set of visible thumbnail consumers.
// Offscreen or pooled delegates cancel work; the shared helper pool remains bounded.
FocusScope {
    id: gallery
    required property var directoryModel
    property string renameEditingUri: ""
    property bool interactionEnabled: true
    readonly property real cardWidth: Math.max(Theme.touchTargetSize, Theme.scaled(104))
    readonly property real cardHeight: Math.max(Theme.touchTargetSize, Theme.scaled(84))
    readonly property real cardStride: cardWidth + Theme.spaceS
    readonly property Item renameViewport: ribbon
    readonly property Item renameActionSlot: renameActions
    property real renameActionHeight: 0
    property bool renameActionsActive: false
    property bool renameActionsCoverEntry: false
    readonly property bool entryCutPending: {
        const revision = cutLifecycle.revision;
        return cutLifecycle.isCut(entryUri);
    }
    property bool pasteReadPending: false
    property int currentIndex: -1
    property int publicationEpoch: 0
    property int thumbnailRevision: 0
    property bool publishing: false
    property string currentSourceSnapshot: ""
    property string pendingCursorSnapshot: ""
    property int pendingEpoch: -1
    property bool restoringCursor: false
    readonly property string currentUri: entryUri
    readonly property real contentX: ribbon.contentX
    readonly property real contentY: 0
    property string entryUri: ""
    property string entryName: ""
    property bool directory: false
    property bool imageFailed: false
    readonly property var metadataCard: !publishing && entryUri.length && ribbon.currentItem
                                        && ribbon.currentItem.entryUri === entryUri
                                        ? ribbon.currentItem : null
    readonly property bool metadataBesidePreview: galleryScroll.availableWidth
                                                  >= Theme.galleryMetadataBreakpoint
    property bool panMode: false
    property real zoom: 1
    readonly property bool imageReady: preview.kind === "image" && picture.status === Image.Ready &&
                                       !imageFailed
    readonly property bool multiple: directoryModel.selectedCount > 1
    readonly property var selectionInfo: multiple && directoryModel.selectionFacts ? JSON.parse(
                                                                                         directoryModel.selectionFacts) :
                                                                                     ({})
    readonly property string factsTarget: !multiple && metadataCard && metadataCard.isSelected &&
                                          !directory ? entryUri : ""
    readonly property var facts: factsTarget && detail.requestedUri === factsTarget && detail.text
                                 ? JSON.parse(detail.text) : ({})
    signal refreshVisibleThumbnails
    signal stageImage
    signal interacted
    signal activationRequested(int row)
    signal newTabUriRequested(string uri, bool directory)
    signal quickViewRequested(int row)
    signal propertiesRequested(int row)
    signal contextMenuRequested(int row, real sceneX, real sceneY)
    function forceLayout() {
        ribbon.forceLayout();
    }
    function positionViewAtIndex(index, mode) {
        ensureItemVisible(ribbon);
        ribbon.positionViewAtIndex(index, mode);
    }
    function beginPublication(preservePreview) {
        // Filtering publishes its row map before reset; only the last valid
        // preview snapshot can identify the source across every publication.
        if (!publishing)
            pendingCursorSnapshot = currentSourceSnapshot;
        pendingEpoch = ++publicationEpoch;
        publishing = true;
        if (!preservePreview || directoryModel.busy || directoryModel.refreshing) {
            preview.cancel();
            picture.source = "";
            entryUri = "";
            entryName = "";
        }
    }
    function finishPublication() {
        if (!publishing || pendingEpoch !== publicationEpoch)
            return;
        if (directoryModel.busy || directoryModel.refreshing)
            return;
        const cursor = pendingCursorSnapshot.length ? directoryModel.rowForSourceSnapshot(
                                                          pendingCursorSnapshot) : -2;
        if (cursor === -1)
            return;
        const keepPreview = cursor >= 0 && entryUri.length > 0 && currentSourceSnapshot
              === pendingCursorSnapshot;
        const previousIndex = currentIndex;
        restoringCursor = true;
        // REQ-A11Y-017: if the focused card was removed, the cursor moves to its
        // neighbour in the current projection instead of disappearing.
        currentIndex = cursor >= 0 ? cursor : pendingCursorSnapshot.length && directoryModel.count > 0
                                     ? Math.max(0, Math.min(previousIndex, directoryModel.count
                                                            - 1)) : -1;
        restoringCursor = false;
        pendingCursorSnapshot = "";
        pendingEpoch = -1;
        if (!keepPreview)
            ++thumbnailRevision;
        publishing = false;
        // Reload pixels after publication, but keep the viewport when the
        // previously captured item still resolves to the same source.
        if (!keepPreview)
            syncPreview(cursor >= 0 && currentSourceSnapshot === directoryModel.rowSourceSnapshot(
                            cursor));
    }
    function completeEntryEdit(owner, row) {
        if (!owner || owner !== directoryModel)
            return;
        const snapshot = owner.rowSourceSnapshot(row);
        if (!snapshot.length)
            return;
        // Replace the pre-publication cursor with the trusted mutation result.
        // The existing publication lifecycle resolves it after refresh settles.
        if (!publishing)
            beginPublication();
        pendingCursorSnapshot = snapshot;
        pendingEpoch = publicationEpoch;
        finishPublication();
        ensureItemVisible(ribbon);
    }

    function syncPreview(keepPosition, explicit = false) {
        imageSearch.stop();
        imageSearch.exhausted = false;
        // Clear pixels before updating identifying fields. PreviewModel also rejects
        // cancelled generations; a late reply cannot relabel the previous picture.
        preview.cancel();
        picture.source = "";
        imageFailed = false;
        if (!keepPosition) {
            zoom = 1;
            panMode = false;
            canvas.contentX = 0;
            canvas.contentY = 0;
        }
        const valid = !publishing && !directoryModel.busy && !directoryModel.refreshing
              && currentIndex >= 0 && currentIndex < directoryModel.count;
        currentSourceSnapshot = valid ? directoryModel.rowSourceSnapshot(currentIndex) : "";
        entryUri = valid ? directoryModel.rowUri(currentIndex) : "";
        entryName = valid ? directoryModel.rowName(currentIndex) : "";
        directory = valid && directoryModel.isDirectoryRow(currentIndex);
        if (valid && !directory) {
            if (explicit)
                preview.inspect(entryUri);
            else
                preview.inspectPassive(entryUri);
        }
        if (valid)
            ribbon.positionViewAtIndex(currentIndex, ListView.Contain);
    }
    function choose(index, modifiers) {
        if (!interactionEnabled)
            return;
        interacted();
        if (publishing || directoryModel.busy || directoryModel.refreshing || directoryModel.count
                < 1)
            return;
        const row = Math.max(0, Math.min(directoryModel.count - 1, index));
        directoryModel.selectRow(row, modifiers || 0);
        currentIndex = row;
        keyboardTarget.forceActiveFocus();
    }
    function moveCursor(index, modifiers) {
        interacted();
        if (publishing || directoryModel.busy || directoryModel.refreshing || directoryModel.count
                < 1)
            return;
        if (modifiers & 2)
            directoryModel.anchorRange(Math.max(0, currentIndex));
        const row = Math.max(0, Math.min(directoryModel.count - 1, index));
        if (!(modifiers & 1) || (modifiers & 2))
            directoryModel.selectRow(row, modifiers);
        else
            directoryModel.moveSelectionCursor(row);
        currentIndex = row;
        keyboardTarget.forceActiveFocus();
        Qt.callLater(ensureItemVisible, ribbon);
    }
    function changeZoom(factor) {
        if (!imageReady)
            return;
        panMode = true;
        zoom = Math.max(1, Math.min(8, zoom * factor));
    }
    function resetZoomAndPan() {
        panMode = false;
        zoom = 1;
        canvas.contentX = 0;
        canvas.contentY = 0;
    }
    function panBy(dx, dy) {
        if (!panMode || zoom <= 1)
            return;
        const maxX = Math.max(0, canvas.contentWidth - canvas.width);
        const maxY = Math.max(0, canvas.contentHeight - canvas.height);
        canvas.contentX = Math.max(0, Math.min(maxX, canvas.contentX + dx));
        canvas.contentY = Math.max(0, Math.min(maxY, canvas.contentY + dy));
    }
    function handleKey(event) {
        if (!interactionEnabled)
            return false;
        if (arrowRepeat.consume(event))
            return true;
        const row = currentIndex < 0 ? 0 : currentIndex;
        const modifiers = (event.modifiers & Qt.ControlModifier ? 1 : 0) | (event.modifiers
                                                                            & Qt.ShiftModifier ? 2 :
                                                                                                 0);
        if (panMode && zoom > 1) {
            // REQ-A11Y-001: a zoomed preview consumes plain arrow keys for panning;
            // modified arrows still reach the existing selection navigation below.
            const step = Math.max(1, Math.min(canvas.width, canvas.height) * 0.1);
            if (!(event.modifiers & (Qt.ControlModifier | Qt.ShiftModifier | Qt.AltModifier
                                     | Qt.MetaModifier))) {
                switch (event.key) {
                case Qt.Key_Left:
                    panBy(-step, 0);
                    return true;
                case Qt.Key_Right:
                    panBy(step, 0);
                    return true;
                case Qt.Key_Up:
                    panBy(0, -step);
                    return true;
                case Qt.Key_Down:
                    panBy(0, step);
                    return true;
                }
            }
        }
        switch (event.key) {
        case Qt.Key_Left:
            moveCursor(row - 1, modifiers);
            return true;
        case Qt.Key_Down:
            if (!(modifiers & 2))
                return false;
            moveCursor(row + 1, modifiers);
            return true;
        case Qt.Key_Right:
            moveCursor(row + 1, modifiers);
            return true;
        case Qt.Key_Home:
            moveCursor(0, modifiers);
            return true;
        case Qt.Key_End:
            moveCursor(directoryModel.count - 1, modifiers);
            return true;
        case Qt.Key_PageUp:
            moveCursor(row - 10, modifiers);
            return true;
        case Qt.Key_PageDown:
            moveCursor(row + 10, modifiers);
            return true;
        case Qt.Key_Space:
            if (event.modifiers & (Qt.ControlModifier | Qt.ShiftModifier | Qt.AltModifier
                                   | Qt.MetaModifier))

                return false;
            if (entryUri)
                quickViewRequested(currentIndex);
            return true;
        case Qt.Key_Return:
        case Qt.Key_Enter:
            if (!event.isAutoRepeat && entryUri) {
                if (event.modifiers & Qt.AltModifier)
                    propertiesRequested(currentIndex);
                else
                    activationRequested(currentIndex);
            }
            return true;
        case Qt.Key_Menu:
            if (entryUri) {
                const p = mapToItem(null, width / 2, height / 2);
                contextMenuRequested(currentIndex, p.x, p.y);
            }
            return true;
        case Qt.Key_Plus:
        case Qt.Key_Equal:
            changeZoom(1.25);
            return true;
        case Qt.Key_Minus:
            changeZoom(0.8);
            return true;
        case Qt.Key_0:
            zoom = 1;
            canvas.contentX = 0;
            canvas.contentY = 0;
            return true;
        case Qt.Key_Escape:
            if (pasteReadPending)
                return false;
            if (panMode) {
                resetZoomAndPan();
                return true;
            }
            return false;
        default:
            return false;
        }
    }
    function errorText() {
        if (!entryUri)
            return qsTr("Choose a file to preview.");
        if (directory)
            return qsTr("A folder. Open it to see what is inside.");
        if (preview.busy || picture.status === Image.Loading)
            return qsTr("Preparing preview…");
        if (imageFailed)
            return qsTr("The image could not be decoded.");
        switch (preview.errorCode) {
        case "cloud":
            const size = Format.dataSizeText(metadataCard ? metadataCard.sizeBytes : "");
            //: %1 is the file size reported by the directory listing, before any download.
            return size ? qsTr("Cloud file · %1. Load preview to view contents.").arg(size)
                        : qsTr("Cloud file. Load the preview to view its contents.");
        case "source_changed":
            return qsTr("The file changed while the preview was being prepared. Try again.");
        case "encoding_unsupported":
            return qsTr("This text encoding is not supported by quick preview.");
        case "image_too_large":
            return qsTr("The image is too large for quick preview.");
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
        case "":
        case "unsupported":
            return qsTr("No preview is available for this type. Open the file to view it.");
        default:
            return qsTr("The preview could not be prepared.");
        }
    }
    function dateLabel(seconds) {
        return seconds === undefined ? "—" : new Date(Number(seconds) * 1000).toLocaleDateString(Qt.locale(
                                                                                                     ), Locale.ShortFormat);
    }
    // Shell chrome can occupy several rows at narrow widths. Keep the preview
    // useful rather than letting fixed toolbars/ribbon squeeze it to a few pixels;
    // all secondary controls remain reachable through the ordinary vertical scrollbar.
    function ensureItemVisible(item) {
        if (!item || !galleryScroll.contentItem)
            return;
        const position = item.mapToItem(contentColumn, 0, 0);
        const viewport = galleryScroll.contentItem;
        if (position.y < viewport.contentY)
            viewport.contentY = position.y;
        else if (position.y + item.height > viewport.contentY + galleryScroll.availableHeight)
            viewport.contentY = Math.max(0, position.y + item.height
                                         - galleryScroll.availableHeight);
    }
    onCurrentIndexChanged: {
        if (restoringCursor)
            return;
        // During publication only the captured source snapshot identifies the cursor.
        // No numeric transient index can select or inspect a different entry.
        if (!publishing)
            syncPreview();
    }
    Component.onCompleted: syncPreview()
    Component.onDestruction: preview.cancel()
    Keys.onPressed: event => {
        event.accepted = handleKey(event);
    }
    onFactsTargetChanged: {
        if (factsTarget)
            detail.inspectFacts(factsTarget);
        else
            detail.cancel();
    }
    objectName: "galleryView"
    Timer {
        id: imageSearch
        property int offset: 0
        property bool exhausted: false
        onTriggered: {
            const model = gallery.directoryModel;
            if (!gallery.visible || !gallery.directory || gallery.publishing || !gallery.interactionEnabled
                    || model.busy || model.refreshing || model.sorting)
                return;
            const candidate = model.imageCandidate(offset);
            if (candidate >= 0) {
                gallery.choose(candidate, 0);
                return;
            }
            offset += 128;
            if (offset >= model.count)
                exhausted = true;
            else
                restart();
        }
        interval: 1
    }
    ArrowRepeat {
        id: arrowRepeat
    }
    // FocusScope.forceActiveFocus restores its last focused child, which may be a
    // toolbar button consuming Space. Navigation returns to this dedicated leaf;
    // Tab remains free to reach every toolbar action.
    Item {
        id: keyboardTarget
        Keys.onPressed: event => {
            event.accepted = gallery.handleKey(event);
        }
        objectName: "galleryKeyboardTarget"
        focus: true
    }
    PreviewModel {
        id: detail
        objectName: "galleryInspector"
    }
    PreviewModel {
        id: preview
        objectName: "galleryPreviewModel"
    }
    Connections {
        function onRefreshAboutToApply() {
            gallery.beginPublication();
        }
        function onSortAboutToApply() {
            gallery.beginPublication();
        }
        function onRefreshApplied() {
            gallery.finishPublication();
        }
        function onSortApplied() {
            gallery.finishPublication();
        }
        function onFilterStateChanged() {
            if (!gallery.publishing)
                gallery.beginPublication(true);
            gallery.finishPublication();
        }
        function onBusyChanged() {
            gallery.finishPublication();
        }
        function onRefreshingChanged() {
            gallery.finishPublication();
        }
        function onSortingChanged() {
            gallery.finishPublication();
        }
        function onLocationChanged() {
            ++gallery.publicationEpoch;
            gallery.pendingEpoch = -1;
            gallery.pendingCursorSnapshot = "";
            gallery.publishing = false;
            ++gallery.thumbnailRevision;
            gallery.currentIndex = -1;
            gallery.syncPreview();
        }
        target: gallery.directoryModel
    }
    ScrollView {
        id: galleryScroll
        objectName: "galleryScroll"
        anchors.fill: parent
        clip: true
        contentWidth: availableWidth
        ScrollBar.horizontal.policy: ScrollBar.AlwaysOff
        ColumnLayout {
            id: contentColumn
            width: galleryScroll.availableWidth
            height: Math.max(galleryScroll.availableHeight, implicitHeight)
            spacing: Theme.spaceS
            RowLayout {
                Layout.fillWidth: true
                spacing: Theme.spaceXS
                ToolbarButton {
                    onClicked: gallery.choose(gallery.currentIndex - 1, 0)
                    objectName: "galleryPrevious"
                    text: qsTr("Previous")
                    symbol: "chevron_left"
                    compact: gallery.width < 700
                    enabled: gallery.interactionEnabled && gallery.currentIndex > 0
                }
                ToolbarButton {
                    onClicked: gallery.choose(gallery.currentIndex + 1, 0)
                    objectName: "galleryNext"
                    text: qsTr("Next")
                    symbol: "chevron_right"
                    compact: gallery.width < 700
                    enabled: gallery.interactionEnabled && gallery.currentIndex >= 0
                             && gallery.currentIndex + 1 < gallery.directoryModel.count
                }
                Item {
                    Layout.fillWidth: true
                }
                ToolbarButton {
                    onClicked: {
                        gallery.panMode = checked;
                        if (!checked)
                            gallery.zoom = 1;
                    }
                    text: qsTr("Zoom and pan")
                    symbol: "zoom_in"
                    compact: true
                    checkable: true
                    checked: gallery.panMode
                    enabled: gallery.imageReady
                }
                ToolbarButton {
                    onClicked: gallery.changeZoom(0.8)
                    text: qsTr("Zoom out")
                    symbol: "remove"
                    compact: true
                    enabled: gallery.imageReady && gallery.zoom > 1
                }
                ToolbarButton {
                    onClicked: gallery.changeZoom(1.25)
                    objectName: "galleryZoomIn"
                    text: qsTr("Zoom in")
                    symbol: "add"
                    compact: true
                    enabled: gallery.imageReady && gallery.zoom < 8
                }
                ToolbarButton {
                    onClicked: {
                        gallery.zoom = 1;
                        canvas.contentX = 0;
                        canvas.contentY = 0;
                    }
                    text: qsTr("Fit")
                    enabled: gallery.imageReady
                }
            }
            GridLayout {
                id: previewComposition
                objectName: "galleryPreviewComposition"
                Layout.fillWidth: true
                Layout.fillHeight: true
                columns: gallery.metadataBesidePreview ? 2 : 1
                columnSpacing: Theme.spaceM
                rowSpacing: Theme.spaceM
                Rectangle {
                    id: previewSurface
                    objectName: "galleryPreviewSurface"
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    Layout.minimumHeight: Theme.scaled(180)
                    Layout.preferredHeight: Math.max(Theme.scaled(180), gallery.height
                                                     - Theme.scaled(250))
                    color: Theme.surfaceContainer
                    radius: Theme.radiusMedium
                    clip: true
                    Flickable {
                        id: canvas
                        objectName: "galleryCanvas"
                        anchors.fill: parent
                        contentWidth: width * gallery.zoom
                        contentHeight: height * gallery.zoom
                        interactive: gallery.panMode && gallery.zoom > 1 && gallery.imageReady
                        boundsBehavior: Flickable.StopAtBounds
                        Image {
                            id: picture
                            onStatusChanged: if (status === Image.Error) {
                                                 gallery.imageFailed = true;
                                                 source = "";
                                             }
                            objectName: "galleryImage"
                            width: canvas.contentWidth
                            height: canvas.contentHeight
                            visible: gallery.imageReady
                            fillMode: Image.PreserveAspectFit
                            asynchronous: true
                            cache: false
                            sourceSize.width: 1600
                            sourceSize.height: 1200
                            Accessible.role: Accessible.Graphic
                            Accessible.name: gallery.entryName
                        }
                        WheelHandler {
                            onWheel: event => {
                                gallery.changeZoom(event.angleDelta.y > 0 ? 1.25 : 0.8);
                                event.accepted = true;
                            }
                            enabled: gallery.panMode && gallery.imageReady
                        }
                    }
                    DocumentScroll {
                        id: galleryTextScroll
                        anchors.fill: parent
                        visible: !preview.busy && preview.kind === "text"
                        clip: true
                        TextArea {
                            id: galleryText
                            objectName: "galleryText"
                            text: preview.text
                            persistentSelection: true
                            ContextMenu.menu: ReadOnlyTextMenu { editor: galleryText }
                            onTextChanged: {
                                cursorPosition = 0;
                                galleryTextScroll.rewind();
                            }
                            readOnly: true
                            selectByMouse: true
                            implicitHeight: Math.min(Math.max(Theme.touchTargetSize, contentHeight
                                                              + topPadding + bottomPadding),
                                                     Math.max(Theme.touchTargetSize, 40
                                                              * galleryMetrics.height + topPadding
                                                              + bottomPadding))
                            height: implicitHeight
                            font.pixelSize: Theme.fontNormal
                            wrapMode: TextEdit.Wrap
                            textFormat: TextEdit.PlainText
                            color: Theme.mOnSurface
                            font.family: Theme.fontFamily
                            selectionColor: Theme.primaryContainer
                            selectedTextColor: Theme.mOnPrimaryContainer
                            Accessible.name: qsTr("File text preview")
                            background: Rectangle {
                                color: "transparent"
                                radius: Theme.radiusSmall
                                border.width: parent.activeFocus ? Theme.focusStrokeWidth : 0
                                border.color: Theme.focusRingColor
                            }
                            FontMetrics {
                                id: galleryMetrics
                                font: galleryText.font
                            }
                        }
                    }
                    ColumnLayout {
                        anchors.centerIn: parent
                        width: Math.max(0, parent.width - Theme.space2XL * 2)
                        visible: preview.busy || picture.status === Image.Loading || (preview.kind
                                                                                      !== "text" &&
                                                                                      !gallery.imageReady)
                        BusyIndicator {
                            Layout.alignment: Qt.AlignHCenter
                            visible: preview.busy || picture.status === Image.Loading
                            running: visible && !Motion.reduced
                            Accessible.name: qsTr("Preparing preview")
                        }
                        Label {
                            Layout.fillWidth: true
                            objectName: "galleryPreviewStatus"
                            text: gallery.directory && imageSearch.exhausted
                                  ? qsTr("No images in the current view.") : gallery.errorText()
                            textFormat: Text.PlainText
                            wrapMode: Text.Wrap
                            horizontalAlignment: Text.AlignHCenter
                            color: Theme.mOnSurfaceVariant
                        }
                        ToolbarButton {
                            onClicked: {
                                imageSearch.offset = 0;
                                imageSearch.restart();
                            }
                            objectName: "galleryFirstImage"
                            Layout.alignment: Qt.AlignHCenter
                            visible: gallery.directory && !gallery.multiple && !imageSearch.exhausted
                            enabled: !imageSearch.running && !gallery.publishing && gallery.interactionEnabled
                            text: qsTr("Go to first image")
                        }
                        ToolbarButton {
                            onClicked: gallery.syncPreview(false, true)
                            Layout.alignment: Qt.AlignHCenter
                            text: preview.errorCode === "cloud" ? qsTr("Load preview") : qsTr("Retry")
                            visible: !preview.busy && (preview.kind === "error"
                                                       || gallery.imageFailed)
                        }
                    }
                }
                Rectangle {
                    id: metadataPane
                    objectName: "galleryMetadataPane"
                    Layout.fillWidth: !gallery.metadataBesidePreview
                    Layout.fillHeight: gallery.metadataBesidePreview
                    Layout.preferredWidth: gallery.metadataBesidePreview
                                           ? Theme.galleryMetadataWidth : -1
                    Layout.minimumWidth: 0
                    Layout.preferredHeight: gallery.metadataBesidePreview ? Theme.scaled(180) :
                                                                            metadataFields.implicitHeight
                                                                            + Theme.spaceL * 2
                    color: Theme.surfaceContainer
                    radius: Theme.radiusMedium
                    clip: true
                    Accessible.role: Accessible.Grouping
                    Accessible.name: qsTr("File metadata")
                    ScrollView {
                        id: metadataScroll
                        objectName: "galleryMetadataScroll"
                        // Narrow layout has one outer scroll owner; Control otherwise
                        // consumes wheel input even when its content already fits.
                        wheelEnabled: gallery.metadataBesidePreview
                        anchors.fill: parent
                        anchors.margins: Theme.spaceL
                        contentWidth: availableWidth
                        clip: true
                        ScrollBar.horizontal.policy: ScrollBar.AlwaysOff
                        ColumnLayout {
                            id: metadataFields
                            width: metadataScroll.availableWidth
                            spacing: Theme.spaceM
                            Label {
                                Layout.fillWidth: true
                                visible: !gallery.metadataBesidePreview
                                //: %1 is the current count or position, %Ln the total number of entries.
                                text: gallery.currentIndex >= 0 ? qsTr("%1 of %Ln", "", Number(
                                                                           gallery.directoryModel.count)
                                                                       || 0).arg(Format.number(
                                                                                     gallery.currentIndex
                                                                                     + 1)) : ""
                                wrapMode: Text.Wrap
                                color: Theme.mOnSurfaceVariant
                            }
                            PropertyField {
                                objectName: "gallerySummary"
                                Layout.fillWidth: true
                                visible: gallery.multiple
                                label: qsTr("Selection")
                                //: %1 is the selection count and %2 the formatted total size.
                                value: gallery.multiple ? qsTr("Selected: %1 · %2").arg(
                                                              Format.number(
                                                                  gallery.directoryModel.selectedCount)).arg(
                                                              Format.dataSizeText(
                                                                  gallery.directoryModel.selectedSizeBytes)) :
                                                          ""
                            }
                            PropertyField {
                                Layout.fillWidth: true
                                visible: gallery.multiple
                                label: qsTr("File types")
                                value: gallery.selectionInfo.Types || ""
                            }
                            PropertyField {
                                Layout.fillWidth: true
                                visible: gallery.multiple
                                label: qsTr("Modified")
                                value: gallery.dateLabel(gallery.selectionInfo.Earliest) + " – "
                                       + gallery.dateLabel(gallery.selectionInfo.Latest)
                            }
                            PropertyField {
                                objectName: "galleryDimensions"
                                Layout.fillWidth: true
                                visible: value.length > 0
                                label: qsTr("Dimensions")
                                value: gallery.facts.pixels || ""
                            }
                            PropertyField {
                                Layout.fillWidth: true
                                visible: value.length > 0
                                label: qsTr("GPS coordinates")
                                value: gallery.facts.gps || ""
                            }
                            ColumnLayout {
                                visible: !gallery.multiple
                                Layout.fillWidth: true
                                spacing: Theme.spaceXS
                                Label {
                                    text: qsTr("Name")
                                    color: Theme.mOnSurfaceVariant
                                }
                                Label {
                                    objectName: "cutVisualName"
                                    Layout.fillWidth: true
                                    text: gallery.entryName
                                    textFormat: Text.PlainText
                                    wrapMode: Text.WrapAnywhere
                                    opacity: gallery.entryCutPending ? 0.55 : 1
                                    color: Theme.mOnSurface
                                    font.family: Theme.fontFamily
                                    font.pixelSize: Theme.fontLarger
                                    Accessible.name: qsTr("Name")
                                }
                            }
                            Label {
                                objectName: "cutVisualBadge"
                                visible: gallery.entryCutPending
                                text: qsTr("Cut", "state")
                                textFormat: Text.PlainText
                                color: Theme.mOnSurfaceVariant
                                font.pixelSize: Theme.fontSmall
                            }
                            PropertyField {
                                objectName: "galleryMetadataType"
                                visible: !gallery.multiple
                                Layout.fillWidth: true
                                label: qsTr("Type")
                                value: gallery.metadataCard ? (gallery.metadataCard.typeDescription
                                                               || qsTr("File")) : ""
                            }
                            PropertyField {
                                readonly property string exactSize: gallery.metadataCard
                                                                    ? Format.exactBytesText(
                                                                          gallery.metadataCard.sizeBytes) :
                                                                      ""
                                objectName: "galleryMetadataSize"
                                visible: !gallery.multiple
                                Layout.fillWidth: true
                                label: qsTr("Size")
                                value: gallery.metadataCard ? Format.dataSizeText(
                                                                  gallery.metadataCard.sizeBytes) :
                                                              ""
                                HoverHandler {
                                    id: gallerySizeHover
                                }
                                MetadataTip {
                                    objectName: "gallerySizeTip"
                                    visible: gallerySizeHover.hovered && parent.exactSize.length > 0
                                    text: Format.usesExactSizes() ? parent.value : qsTranslate(
                                                                        "PropertiesDialog",
                                                                        "%1 (%2 bytes)").arg(
                                                                        parent.value).arg(
                                                                        parent.exactSize)
                                }
                            }
                            PropertyField {
                                objectName: "galleryMetadataModified"
                                visible: !gallery.multiple
                                Layout.fillWidth: true
                                label: qsTr("Modified")
                                value: gallery.metadataCard
                                       && gallery.metadataCard.modifiedAvailable
                                       ? Format.exactTimeText(gallery.metadataCard.modifiedText,
                                                              gallery.metadataCard.modifiedNsec) :
                                         ""
                            }
                            Label {
                                Layout.fillWidth: true
                                visible: preview.kind === "text" && preview.truncated
                                text: qsTr("Only the first 64 KiB or 40 lines are shown.")
                                wrapMode: Text.Wrap
                                color: Theme.mOnSurfaceVariant
                            }
                        }
                    }
                }
            }
            Item {
                id: renameActions
                objectName: "galleryRenameActionSlot"
                Layout.fillWidth: true
                // The same useful toolbar space hosts rename controls. Reserve the
                // measured label + buttons even before editing, keeping captions still.
                implicitHeight: Math.max(galleryToolbar.implicitHeight, gallery.renameActionHeight)
                RowLayout {
                    id: galleryToolbar
                    anchors.left: parent.left
                    anchors.top: parent.top
                    anchors.bottom: parent.bottom
                    width: previewSurface.width
                    visible: !gallery.renameActionsActive
                    Item {
                        Layout.fillWidth: true
                    }
                    ToolbarButton {
                        onClicked: gallery.activationRequested(gallery.currentIndex)
                        objectName: "galleryOpen"
                        text: qsTr("Open", "verb")
                        enabled: gallery.interactionEnabled && !!gallery.entryUri
                    }
                    ToolbarButton {
                        onClicked: gallery.quickViewRequested(gallery.currentIndex)
                        text: qsTr("Quick preview")
                        compact: gallery.width < 500
                        symbol: "visibility"
                        enabled: gallery.interactionEnabled && !!gallery.entryUri
                    }
                    ToolbarButton {
                        onClicked: gallery.propertiesRequested(gallery.currentIndex)
                        objectName: "galleryProperties"
                        text: qsTr("Properties")
                        compact: gallery.width < 500
                        symbol: "info"
                        enabled: gallery.interactionEnabled && !!gallery.entryUri
                    }
                    Item {
                        Layout.fillWidth: true
                    }
                }
                Label {
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    visible: gallery.metadataBesidePreview && !gallery.renameActionsActive
                    //: %1 is the current count or position, %Ln the total number of entries.
                    text: gallery.currentIndex >= 0 ? qsTr("%1 of %Ln", "", Number(
                                                               gallery.directoryModel.count)
                                                           || 0).arg(Format.number(
                                                                         gallery.currentIndex + 1)) :
                                                      ""
                    color: Theme.mOnSurfaceVariant
                }
            }
            ListView {
                id: ribbon
                objectName: "galleryRibbon"
                Layout.fillWidth: true
                Layout.preferredHeight: Math.max(gallery.cardHeight + Theme.spaceM, Theme.scaled(
                                                     100))
                orientation: ListView.Horizontal
                cacheBuffer: width * 2
                spacing: Theme.spaceS
                clip: true
                model: gallery.directoryModel
                currentIndex: gallery.currentIndex
                ScrollBar.horizontal: ScrollBar {}
                delegate: Rectangle {
                    id: card
                    required property int index
                    required property string name
                    required property string entryUri
                    required property string iconSymbol
                    required property bool isSelected
                    required property string typeDescription
                    required property string mime
                    required property var size
                    required property string sizeBytes
                    required property var modified
                    required property bool modifiedAvailable
                    required property string modifiedText
                    required property int modifiedNsec
                    readonly property alias renameAnchorUri: card.entryUri
                    readonly property Item renameNameSlot: ribbonName
                    readonly property bool cutPending: {
                        const revision = cutLifecycle.revision;
                        return cutLifecycle.isCut(entryUri);
                    }
                    readonly property bool inViewport: x + width > ribbon.contentX && x
                                                       < ribbon.contentX + ribbon.width
                    readonly property bool thumbnailAdmitted: inViewport && index >= Math.floor(
                                                                  ribbon.contentX
                                                                  / gallery.cardStride) && index
                                                              < Math.floor(ribbon.contentX
                                                                           / gallery.cardStride)
                                                              + 12
                    Accessible.onPressAction: gallery.choose(index, 0)
                    width: gallery.cardWidth
                    height: gallery.cardHeight
                    radius: Theme.radiusSmall
                    color: isSelected ? Theme.primaryContainer : Theme.surfaceContainer
                    border.width: index === Math.max(0, gallery.currentIndex)
                                  ? Theme.focusStrokeWidth : 0
                    border.color: Theme.focusRingColor
                    Accessible.role: Accessible.ListItem
                    Accessible.name: name
                    Accessible.selected: isSelected
                    // Warm only the disk cache. Offscreen delegates own no Image.
                    Loader {
                        asynchronous: true
                        active: !card.inViewport && !ribbon.moving && !gallery.publishing &&
                                !preview.busy && !gallery.directoryModel.isDirectoryRow(card.index)
                                && card.x + card.width > ribbon.contentX - ribbon.width * 2 && card.x
                                < ribbon.contentX + ribbon.width * 3
                        sourceComponent: Item {
                            function start() {
                                warm.prefetchThumbnail(card.entryUri);
                            }
                            Component.onCompleted: Qt.callLater(start)
                            Component.onDestruction: warm.cancel()
                            PreviewModel {
                                id: warm
                            }
                            Connections {
                                function onEntryUriChanged() {
                                    warm.prefetchThumbnail(card.entryUri);
                                }
                                target: card
                            }
                        }
                    }
                    SelectionMark {
                        selected: card.isSelected
                        horizontal: true
                    }
                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: Theme.spaceS
                        MaterialIcon {
                            objectName: "galleryRibbonIcon"
                            Layout.alignment: Qt.AlignHCenter
                            opacity: gallery.renameActionsCoverEntry && gallery.renameEditingUri
                                     === card.entryUri ? 0 : 1
                            symbol: card.iconSymbol
                            color: Theme.primary
                            font.pixelSize: Theme.iconLarge
                        }
                        Label {
                            id: ribbonName
                            objectName: "cutVisualName"
                            Layout.fillWidth: true
                            text: Format.fileCaption(card.name, font, width, gallery.directoryModel, card.index, gallery.directoryModel.count, card.entryUri, false)
                            opacity: gallery.renameEditingUri === card.entryUri ? 0 :
                                                                                  card.cutPending
                                                                                  ? 0.55 : 1
                            textFormat: Text.PlainText
                            elide: Text.ElideMiddle
                            horizontalAlignment: Text.AlignHCenter
                            color: Theme.mOnSurface
                        }
                    }
                    TapHandler {
                        onTapped: {
                            if (!(point.modifiers & (Qt.AltModifier | Qt.MetaModifier)))
                                gallery.choose(card.index, (point.modifiers & Qt.ControlModifier
                                                            ? 1 : 0) | (point.modifiers
                                                                        & Qt.ShiftModifier ? 2 :
                                                                                             0));
                        }
                        onDoubleTapped: if (!point.modifiers)
                                            gallery.activationRequested(card.index)
                        enabled: gallery.interactionEnabled
                        acceptedButtons: Qt.LeftButton
                    }
                    TapHandler {
                        onTapped: {
                            if (point.modifiers & (Qt.AltModifier | Qt.MetaModifier))
                                return;
                            gallery.newTabUriRequested(card.entryUri,
                                                       gallery.directoryModel.isDirectoryRow(
                                                           card.index));
                        }
                        enabled: gallery.interactionEnabled
                        acceptedButtons: Qt.MiddleButton
                    }
                    TapHandler {
                        onTapped: {
                            if (point.modifiers & (Qt.AltModifier | Qt.MetaModifier))
                                return;
                            if (!card.isSelected)
                                gallery.choose(card.index, 0);
                            else {
                                gallery.interacted();
                                gallery.currentIndex = card.index;
                                gallery.directoryModel.moveSelectionCursor(card.index);
                            }
                            const p = card.mapToItem(null, point.position.x, point.position.y);
                            gallery.contextMenuRequested(card.index, p.x, p.y);
                        }
                        enabled: gallery.interactionEnabled
                        acceptedButtons: Qt.RightButton
                    }
                    Label {
                        objectName: "cutVisualBadge"
                        z: 1
                        anchors.top: parent.top
                        anchors.right: parent.right
                        anchors.margins: Theme.spaceS
                        visible: card.cutPending
                        text: qsTr("Cut", "state")
                        textFormat: Text.PlainText
                        color: Theme.mOnSurface
                        font.pixelSize: Theme.fontSmall
                        background: Rectangle {
                            color: Theme.surfaceContainer
                            radius: Theme.radiusSmall
                        }
                    }
                    Connections {
                        function onRefreshVisibleThumbnails() {
                            if (!card.thumbnailAdmitted || gallery.directoryModel.isDirectoryRow(
                                        card.index))
                                return;
                            ribbonThumbnail.pendingUri = card.entryUri;
                            ribbonThumbnail.item?.schedule();
                        }
                        target: gallery
                    }
                    Connections {
                        function onEntryUriChanged() {
                            ribbonThumbnail.pendingUri = "";
                        }
                        function onInViewportChanged() {
                            if (!card.inViewport)
                                ribbonThumbnail.pendingUri = "";
                        }
                        target: card
                    }
                    Loader {
                        id: ribbonThumbnail
                        // The preview has priority. Keep one explicit request on
                        // the loader until this visible card can decode again.
                        property string pendingUri: ""
                        objectName: "galleryRibbonThumbnail"
                        asynchronous: true
                        opacity: gallery.renameActionsCoverEntry && gallery.renameEditingUri
                                 === card.entryUri ? 0 : 1
                        // Reserve the label even while the thumbnail fades in.
                        // Both children share the same top inset inside the card.
                        anchors.top: parent.top
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.margins: Theme.spaceS
                        height: Math.max(0, ribbonName.y - Theme.spaceXS)
                        // Give the main preview first admission to the shared worker pool.
                        active: !gallery.publishing && card.thumbnailAdmitted && !preview.busy &&
                                !gallery.directoryModel.isDirectoryRow(card.index)
                        sourceComponent: Item {
                            id: thumbnail
                            function schedule() {
                                Qt.callLater(thumb.start);
                            }
                            Component.onDestruction: thumb.cancel()
                            PreviewModel {
                                id: thumb
                                function start() {
                                    if (!ribbonThumbnail.active || !card.thumbnailAdmitted)
                                        return;
                                    if (ribbonThumbnail.pendingUri === card.entryUri) {
                                        ribbonThumbnail.pendingUri = "";
                                        thumb.refreshThumbnail(card.entryUri);
                                    } else {
                                        inspectThumbnail(card.entryUri);
                                    }
                                }
                                onImageStaged: gallery.stageImage()
                                Component.onCompleted: Qt.callLater(start)
                                batchImages: true
                            }
                            Connections {
                                function onThumbnailsBatchChanged() {
                                    if (thumb.hasStagedImage())
                                        thumb.publishStagedImage();
                                }
                                target: gallery.directoryModel
                            }
                            Connections {
                                function onEntryUriChanged() {
                                    thumbnail.schedule();
                                }
                                target: card
                            }
                            Connections {
                                function onThumbnailRevisionChanged() {
                                    thumbnail.schedule();
                                }
                                target: gallery
                            }
                            ViewportImage {
                                anchors.fill: parent
                                inViewport: card.inViewport
                                thumbnailSource: thumb.imageSource
                                opacity: status === Image.Ready ? 1 : 0
                                visible: status === Image.Ready
                                Behavior on opacity {
                                    enabled: Motion.effectsEnabled
                                    NumberAnimation {
                                        duration: Motion.thumbnailDuration
                                        easing.type: Easing.BezierSpline
                                        easing.bezierCurve: Motion.thumbnailCurve
                                    }
                                }
                            }
                            // A timed-out queue request is not a broken file. The explicit
                            // retry avoids persistent timers and offscreen decoder work.
                            ToolbarButton {
                                onClicked: thumb.inspectThumbnail(card.entryUri)
                                anchors.centerIn: parent
                                visible: thumb.kind === "error"
                                text: qsTr("Retry thumbnail")
                                symbol: "refresh"
                                compact: true
                            }
                        }
                    }
                }
            }
        }
    }
    Connections {
        function onImageSourceChanged() {
            gallery.imageFailed = false;
            picture.source = preview.imageSource;
        }
        target: preview
    }
}
