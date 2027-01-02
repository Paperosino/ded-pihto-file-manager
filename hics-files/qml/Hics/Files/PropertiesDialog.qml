pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

Dialog {
    id: dialog

    // REQ-A11Y-016: the name a screen reader hears when the dialog takes focus.
    readonly property string accessibleName: qsTr("Properties")
    readonly property AnnotationDialog annotationDialog: annotationLoader.item
    readonly property AclEditorDialog aclDialog: aclLoader.item
    property Item returnFocusItem
    readonly property var extra: metadata.inspection.length ? JSON.parse(metadata.inspection) : ({})
    readonly property var own: extra.own || ({})
    readonly property var annotations: own.values || ({})
    readonly property bool hasSecurity: metadata.owner.length > 0 || metadata.permissions.length > 0
                                        || metadata.acl.length > 0
                                        || metadata.aclDefaultText.length > 0
                                        || metadata.aclAvailable || metadata.specialBits || !
                                        !dialog.extra.label || (dialog.extra.flags?.length || 0)
                                        > 0 || (dialog.extra.capabilities?.permitted?.length || 0)
                                        + (dialog.extra.capabilities?.inheritable?.length || 0) > 0
                                        || dialog.extra.capabilities?.rootId != null || !
                                        !dialog.extra.capabilityIssue
    readonly property bool hasStorage: metadata.kind === 2
                                       || metadata.links.length > 0 || !!dialog.extra.allocated || (
                                           dialog.extra.regions?.length || 0) > 0
    readonly property bool hasAdditional: !!dialog.extra.attributes?.length || dialog.extra.project
                                          != null || metadata.device.length > 0
                                          || metadata.ioBlockSize.length > 0
                                          || metadata.nameBytes.length > 0
    readonly property list<Item> tabs: [generalTab, accessTab, datesTab, storageTab]
    property int page: 0
    property int groupCount: 0
    property string groupLocation: ""
    property string groupSize: ""
    property string groupNames: ""
    readonly property bool single: groupCount === 0
    readonly property bool hasDates: metadata.created.length > 0 || metadata.modified.length > 0
                                     || metadata.accessed.length > 0 || metadata.changed.length > 0
    readonly property bool hasDetails: hasDates || !!extra.attributes?.length || extra.project != null
                                       || metadata.device.length > 0 || metadata.ioBlockSize.length > 0
    readonly property bool canNavigate: opened && single && !metadata.busy && !metadata.error.length
                                        && !extensions.visible && !annotationDialog?.visible
                                        && !aclDialog?.visible && !ownershipLoader.item?.visible
    property bool showRegions: false
    property bool showNameBytes: false
    property bool usageRevealPending: false
    readonly property bool savingPermissions: metadata.saving || metadata.aclSaving
    property bool showSaveProgress: false
    property string pendingUsageUri: ""

    property bool versionsVisible: false
    property string cloudSource: ""
    signal cloudCopy(var owner, string source, string destination)
    function cloudLabel(state) {
        switch (state) {
        case "cloud": return qsTr("Cloud only");
        case "local": return qsTr("Available locally");
        case "conflict": return qsTr("Sync conflict");
        case "error": return qsTr("Sync error");
        default: return qsTr("Sync status unknown");
        }
    }
    function selectPage(index) {
        page = index;
        const viewport = detailsLoader.item.contentItem;
        viewport.cancelFlick();
        viewport.contentY = viewport.originY;
        tabs[index].forceActiveFocus(Qt.ShortcutFocusReason);
    }
    function stepPage(step) {
        for (let offset = 1; offset <= tabs.length; ++offset) {
            const index = (page + offset * step + tabs.length) % tabs.length;
            if (tabs[index].visible) {
                selectPage(index);
                return;
            }
        }
    }
    function showSelection(view) {
        const model = view.activeDirectoryModel;
        groupLocation = model.location;
        groupSize = view.selectionSizeBytes;
        groupCount = view.selectionCount;
        const names = JSON.parse(model.selectedNamesJson());
        groupNames = names.join("\n") + (groupCount > names.length ? "\n…": "");
        page = 0;
        pendingUsageUri = "";
        open();
        const viewport = detailsLoader.item.contentItem;
        viewport.cancelFlick();
        viewport.contentY = viewport.originY;
    }
    function showUsageFor(uri, name) {
        showFor(uri, name);
        usageRevealPending = true;
    }

    function startPendingUsage() {
        if (!pendingUsageUri || !opened || metadata.busy)
            return;
        const uri = pendingUsageUri;
        pendingUsageUri = "";
        if (uri === metadata.requestedUri && metadata.kind === 1 && !metadata.cloudFolder &&
                !metadata.error.length && !metadata.measuring) {
            metadata.measure();
        }
    }

    function showFor(uri, name) {
        groupCount = 0;
        page = 0;
        pendingUsageUri = "";
        showRegions = false;
        showNameBytes = false;
        usageRevealPending = false;
        octalPaste.invalidateScope();
        detailsLoader.active = true;
        detailsLoader.item.resetFields();
        const pane = returnFocusItem;
        const row = pane?.currentIndex ?? -1;
        const model = pane?.activeDirectoryModel;
        versionsVisible = false;
        cloudSource = model && row >= 0 && !pane.treeActive && model.rowUri(row) === uri
                      ? model.rowSourceSnapshot(row) : "";
        metadata.inspect(uri, name);
        open();
    }

    onSavingPermissionsChanged: {
        showSaveProgress = false;
        if (savingPermissions)
            saveDelay.restart();
        else
            saveDelay.stop();
    }
    onAboutToShow: {
        detailsLoader.active = true;
        annotationLoader.active = true;
        aclLoader.active = true;
    }
    onAboutToHide: {
        usageRevealPending = false;
        pendingUsageUri = "";
        octalPaste.invalidateScope();
    }
    onClosed: {
        octalPaste.invalidateScope();
        extensions.close();
        annotationDialog?.close();
        ownershipLoader.item?.dismiss();
        aclDialog?.close();
        metadata.cancel();
        if (returnFocusItem)
            returnFocusItem.forceActiveFocus();
    }
    onOpened: {
        closeButton.forceActiveFocus();
        Qt.callLater(startPendingUsage);
    }

    anchors.centerIn: parent
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    font.family: Theme.fontFamily
    modal: true
    objectName: "propertiesDialog"
    padding: Theme.space2XL
    parent: Overlay.overlay
    width: Math.min(560, parent ? parent.width - Theme.space3XL : 560)
    height: Math.min(implicitHeight, parent ? parent.height - Theme.space3XL : implicitHeight)

    background: Rectangle {
        border.color: Theme.outline
        border.width: 1
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusDialog
    }
    // Keep the model and dialog addressable from startup. Create the fields
    // before inspect() can notify them and retain the same focus targets on reopen.
    contentItem: Loader {
        id: detailsLoader
        active: false
        sourceComponent: dialog.detailsComponent
    }
    readonly property Component detailsComponent: ScrollView {
        id: scroll
        readonly property alias modeField: octalField
        readonly property alias ownerButton: changeOwner
        readonly property alias aclButton: editAclButton
        function resetFields() {
            octalField.clear();
            timeSection.expanded = true;
            securitySection.expanded = true;
            storageSection.expanded = true;
            additionalSection.expanded = true;
        }

        clip: true
        contentWidth: availableWidth
        implicitHeight: Math.min(fields.implicitHeight, Math.max(Theme.space4XL * 3, dialog.parent
                                                                 ? dialog.parent.height
                                                                   - Theme.space4XL * 4
                                                                   - Theme.space2XL :
                                                                   Theme.space4XL * 8))
        objectName: "propertiesScroll"
        Connections {
            function onRequestedUriChanged() {
                scroll.contentItem.cancelFlick();
                scroll.contentItem.contentY = scroll.contentItem.originY;
            }
            target: metadata
        }
        // A nested ColumnLayout can still place the result below the button
        // after contentHeightChanged. Recheck once with polished geometry.
        Connections {
            function onFrameSwapped() {
                if (dialog.usageRevealPending) {
                    usageLabel.revealUsage();
                    dialog.usageRevealPending = false;
                }
            }
            enabled: dialog.opened && dialog.usageRevealPending && usageLabel.visible && !metadata.measuring
            target: scroll.Window.window
        }
        Connections {
            function onContentHeightChanged() {
                if (dialog.usageRevealPending)
                    usageLabel.revealUsage();
            }
            target: scroll.contentItem
        }

        ColumnLayout {
            id: fields

            spacing: Theme.spaceL
            width: scroll.availableWidth

            ColumnLayout {
                objectName: "propertiesSelection"
                visible: !dialog.single
                Layout.fillWidth: true
                PropertyField {
                    Layout.fillWidth: true
                    label: qsTr("Items")
                    value: Format.number(dialog.groupCount)
                }
                PropertyField {
                    Layout.fillWidth: true
                    label: qsTr("Location")
                    value: dialog.groupLocation
                }
                PropertyField {
                    Layout.fillWidth: true
                    label: qsTr("Size")
                    value: Format.dataSizeText(dialog.groupSize)
                }
                Label {
                    Layout.fillWidth: true
                    text: dialog.groupNames
                    textFormat: Text.PlainText
                    wrapMode: Text.WrapAnywhere
                    color: Theme.mOnSurface
                }
            }
            Label {
                Accessible.role: Accessible.StaticText
                color: Theme.mOnSurfaceVariant
                text: qsTr("Reading properties…")
                visible: dialog.single && metadata.busy
            }
            CopyableMessage {
                Accessible.role: Accessible.AlertMessage
                Layout.fillWidth: true
                color: Theme.error
                text: metadata.error
                textFormat: Text.PlainText
                visible: dialog.single && metadata.error.length > 0
                wrapMode: Text.Wrap
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: Theme.spaceL
                visible: dialog.single && !metadata.busy && !metadata.error.length

                PropertySection {
                    id: overviewSection
                    visible: dialog.page === 0

                    Layout.fillWidth: true
                    collapsible: false
                    objectName: "propertiesOverviewSection"
                    title: qsTr("Overview")

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: Theme.spaceM

                        Rectangle {
                            Layout.alignment: Qt.AlignTop
                            color: Theme.primaryContainer
                            implicitHeight: Theme.space4XL
                            implicitWidth: Theme.space4XL
                            radius: Theme.radiusFull

                            MaterialIcon {
                                anchors.centerIn: parent
                                color: Theme.onPrimaryContainer
                                symbol: metadata.iconSymbol.length ? metadata.iconSymbol : "draft"
                            }
                        }
                        Label {
                            Layout.fillWidth: true
                            objectName: "propertiesDisplayName"
                            text: metadata.displayName
                            color: Theme.mOnSurface
                            font.family: Theme.fontFamily
                            font.pixelSize: Theme.fontLarge
                            textFormat: Text.PlainText
                            wrapMode: Text.WrapAnywhere
                        }
                        ToolbarButton {
                            onClicked: {
                                dialog.versionsVisible = !dialog.versionsVisible;
                                if (dialog.versionsVisible && !metadata.versionBusy)
                                    versions.load();
                            }
                            objectName: "previousVersions"
                            visible: dialog.single && metadata.canChecksum && !metadata.cloudState
                            checked: dialog.versionsVisible
                            symbol: "history"
                            text: qsTr("Previous versions")
                            compact: dialog.width < Theme.scaled(480)
                        }
                    }
                    ColumnLayout {
                        id: versions
                        property int position: 0
                        property bool restoring: false
                        property bool showResult: false
                        readonly property var rows: metadata.versions ? JSON.parse(metadata.versions) : []
                        readonly property var row: rows[position]
                        function describe(entry) {
                            if (!entry)
                                return "";
                            const date = entry.time === null ? "" : " · " +
                                new Date(entry.time * 1000).toLocaleString(Qt.locale(), Locale.ShortFormat);
                            //: %1 is the numeric Snapper snapshot ID, %2 the file length in bytes.
                            return qsTr("Snapshot %1 · %2 bytes").arg(entry.id).arg(entry.size) + date;
                        }
                        function choose(index) {
                            if (metadata.versionBusy || !timeline.opened || !rows[index])
                                return;
                            position = index;
                            timeline.close();
                        }
                        onVisibleChanged: if (!visible && timeline?.visible) timeline.close()
                        function load() {
                            position = 0;
                            request(-1, false);
                        }
                        function request(index, save) {
                            restoring = save;
                            showResult = true;
                            metadata.versionRequest(index, save);
                        }
                        onPositionChanged: showResult = false
                        Layout.fillWidth: true
                        visible: dialog.versionsVisible && dialog.single && metadata.canChecksum
                        spacing: Theme.spaceXS
                        RowLayout {
                            Layout.fillWidth: true
                            Label {
                                Layout.fillWidth: true
                                text: qsTr("Snapper · Latest 128 snapshots · Separate from Undo")
                                color: Theme.mOnSurface
                                font.family: Theme.fontFamily
                                wrapMode: Text.Wrap
                            }
                            ToolbarButton {
                                onClicked: versions.load()
                                objectName: "refreshVersions"
                                enabled: !metadata.versionBusy
                                compact: true
                                symbol: "refresh"
                                text: qsTr("Refresh versions")
                            }
                        }
                        RowLayout {
                            Layout.fillWidth: true
                            visible: !!versions.row
                            enabled: !metadata.versionBusy
                            ToolbarButton {
                                onClicked: --versions.position
                                objectName: "newerVersion"
                                enabled: versions.position > 0
                                compact: true
                                symbol: "chevron_left"
                                text: qsTr("Newer version")
                            }
                            ToolbarButton {
                                id: versionChoice
                                onClicked: timeline.open()
                                objectName: "versionInfo"
                                Layout.fillWidth: true
                                Layout.minimumWidth: 0
                                symbol: "history"
                                trailingSymbol: "expand_more"
                                text: versions.describe(versions.row)
                                wrapText: true
                                Accessible.description: qsTr("Previous versions")
                                Popup {
                                    id: timeline
                                    parent: Overlay.overlay
                                    anchors.centerIn: parent
                                    width: Math.min(Theme.scaled(530), (parent?.width ?? dialog.width) - Theme.space2XL)
                                    height: Math.min((parent?.height ?? dialog.height) - Theme.space2XL,
                                                     entries.contentHeight + padding * 2)
                                    padding: Theme.spaceS
                                    modal: true
                                    focus: true
                                    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
                                    onOpened: {
                                        entries.currentIndex = versions.position;
                                        entries.positionViewAtIndex(entries.currentIndex, ListView.Contain);
                                        entries.forceActiveFocus();
                                    }
                                    onClosed: if (versionChoice.visible) versionChoice.forceActiveFocus()
                                    background: Rectangle {
                                        color: Theme.surfaceContainerHigh
                                        radius: Theme.radiusMedium
                                        border.color: Theme.outline
                                    }
                                    contentItem: ListView {
                                        id: entries
                                        objectName: "snapshotTimeline"
                                        model: timeline.visible ? versions.rows : []
                                        clip: true
                                        spacing: Theme.spaceXS
                                        keyNavigationEnabled: true
                                        Accessible.name: qsTr("Previous versions")
                                        ScrollBar.vertical: ScrollBar {}
                                        Keys.onReturnPressed: versions.choose(currentIndex)
                                        Keys.onEnterPressed: versions.choose(currentIndex)
                                        Keys.onSpacePressed: versions.choose(currentIndex)
                                        delegate: ToolbarButton {
                                            required property int index
                                            required property var modelData
                                            onClicked: versions.choose(index)
                                            width: entries.width
                                            checked: index === versions.position
                                            symbol: checked ? "check" : "history"
                                            textAlignment: Text.AlignLeft
                                            text: versions.describe(modelData)
                                            wrapText: true
                                            activeFocusOnTab: false
                                        }
                                        highlightMoveDuration: 0
                                        highlight: Rectangle {
                                            z: 2
                                            color: "transparent"
                                            radius: Theme.radiusMedium
                                            border.color: Theme.focusRingColor
                                            border.width: Theme.focusStrokeWidth
                                        }
                                    }
                                }
                            }
                            ToolbarButton {
                                onClicked: ++versions.position
                                objectName: "olderVersion"
                                enabled: versions.position + 1 < versions.rows.length
                                compact: true
                                symbol: "chevron_right"
                                text: qsTr("Older version")
                            }
                        }
                        RowLayout {
                            Layout.fillWidth: true
                            visible: !!versions.row
                            enabled: !metadata.versionBusy
                            ToolbarButton {
                                onClicked: versions.request(versions.position, false)
                                objectName: "compareVersion"
                                compact: dialog.width < Theme.scaled(490)
                                symbol: "compare_arrows"
                                text: qsTr("Compare")
                            }
                            ToolbarButton {
                                onClicked: versions.request(versions.position, true)
                                objectName: "restoreVersion"
                                compact: dialog.width < Theme.scaled(370)
                                symbol: "file_copy"
                                text: qsTr("Restore beside original")
                            }
                        }
                        Label {
                            Layout.fillWidth: true
                            objectName: "versionStatus"
                            visible: versions.showResult && text.length > 0
                            textFormat: Text.PlainText
                            text: {
                                if (metadata.versionBusy)
                                    return versions.restoring ? qsTr("Restoring…") : qsTr("Checking…");
                                const result = metadata.versionResult;
                                if (result.startsWith("saved:"))
                                    //: %1 is the new file name in the current directory.
                                    return qsTr("Saved beside original: %1").arg(result.slice(6));
                                switch (result) {
                                case "equal": return qsTr("Contents match");
                                case "different": return qsTr("Contents differ");
                                case "empty": return qsTr("No accessible versions found");
                                case "failed": return qsTr("Check the snapshot, permissions and destination name. Existing files are never replaced.");
                                default: return "";
                                }
                            }
                            color: metadata.versionResult === "failed" ? Theme.error : Theme.mOnSurface
                            font.family: Theme.fontFamily
                            wrapMode: Text.WrapAnywhere
                        }
                    }
                    RowLayout {
                        Layout.fillWidth: true
                        spacing: Theme.spaceS
                        PropertyField {
                            Layout.fillWidth: true
                            Layout.minimumWidth: 0
                            label: qsTr("Location")
                            value: Format.displayLocation(metadata.requestedUri)
                        }
                        ToolbarButton {
                            readonly property string path: Format.plainLocalPath(metadata.requestedUri)
                            objectName: "propertiesCopyPath"
                            Layout.alignment: Qt.AlignBottom
                            Layout.minimumHeight: Theme.touchTargetSize
                            visible: path.length > 0
                            compact: true
                            text: qsTranslate("FileView", "Copy path")
                            symbol: "content_copy"
                            onClicked: Format.copyPlainPath(path)
                        }
                    }
                    PropertyField {
                        objectName: "cloudStatus"
                        Layout.fillWidth: true
                        visible: !!metadata.cloudState && dialog.single
                        label: qsTr("Cloud storage")
                        value: dialog.cloudLabel(metadata.cloudState)
                    }
                    RowLayout {
                        Layout.fillWidth: true
                        visible: !!metadata.cloudState && dialog.single
                        ToolbarButton {
                            onClicked: metadata.inspect(metadata.requestedUri, metadata.displayName)
                            objectName: "cloudRefresh"
                            enabled: !metadata.busy
                            symbol: "refresh"
                            text: qsTr("Refresh status")
                            compact: dialog.width < Theme.scaled(560)
                        }
                        ToolbarButton {
                            onClicked: {
                                const pane = dialog.returnFocusItem;
                                const model = pane?.activeDirectoryModel;
                                if (!model || model.rowForSourceSnapshot(dialog.cloudSource) < 0)
                                    return;
                                const source = dialog.cloudSource;
                                const target = model.homeLocation();
                                dialog.close();
                                dialog.cloudCopy(pane, source, target);
                            }
                            objectName: "cloudDownload"
                            visible: metadata.cloudReadable && !!dialog.cloudSource
                            enabled: !metadata.busy && !dialog.returnFocusItem?.activeDirectoryModel.busy
                            symbol: "download"
                            text: qsTr("Save a copy…")
                            compact: dialog.width < Theme.scaled(400)
                        }
                    }
                    GridLayout {
                        Layout.fillWidth: true
                        columns: width >= Theme.scaled(380) ? 2 : 1
                        columnSpacing: Theme.spaceL
                        visible: metadata.kind !== 1
                        // REQ-I18N-012/013: the human-readable size follows the locale, while the exact byte
                        // count is always shown so there is no argument about the real number.
                        PropertyField {
                            Layout.fillWidth: true
                            label: qsTr("Size")
                            objectName: "propertiesSizeField"
                            value: {
                                if (metadata.cloudFolder)
                                    return "—";
                                const exact = Format.exactBytesText(metadata.size);
                                if (!exact.length)
                                    return qsTr("Unavailable");
                                const human = Format.dataSizeText(metadata.size);
                                if (Format.usesExactSizes())
                                    return human;
                                //: %1 is the human-readable size, %2 the exact byte count.
                                return human.length ? qsTr("%1 (%2 bytes)").arg(human).arg(exact) : qsTr(
                                                          "Unavailable");
                            }
                        }
                        PropertyField {
                            Layout.fillWidth: true
                            Layout.alignment: Qt.AlignTop
                            objectName: "overviewAllocation"
                            label: qsTr("Allocated on disk")
                            visible: metadata.kind === 2 && !!dialog.extra.allocated
                            value: visible ? Format.dataSizeText(dialog.extra.allocated) : ""
                        }
                    }
                    RowLayout {
                        visible: metadata.kind === 1 && !metadata.cloudFolder
                        Layout.fillWidth: true
                        spacing: Theme.small
                        Label {
                            id: usageLabel
                            function revealUsage() {
                                if (!visible || !dialog.opened || !dialog.usageRevealPending)
                                    return;
                                fields.ensurePolished();
                                const viewport = scroll.contentItem;
                                const top = mapToItem(viewport, 0, 0).y;
                                const bottom = top + height;
                                let target = viewport.contentY;
                                if (top < 0)
                                    target += top;
                                else if (bottom > viewport.height)
                                    target += bottom - viewport.height;
                                const maximum = Math.max(0, viewport.contentHeight
                                                         - viewport.height);
                                target = Math.max(0, Math.min(maximum, target));
                                viewport.contentY = target;
                            }
                            onTextChanged: {
                                if (dialog.usageRevealPending && usageLabel.text.length && metadata.kind === 1) {
                                    Qt.callLater(revealUsage);
                                }
                            }
                            // The first text change may be laid out with the previous height;
                            // a wrapped pseudolocale or narrow label needs a second reveal.
                            onHeightChanged: {
                                if (dialog.usageRevealPending && usageLabel.text.length && metadata.kind === 1) {
                                    Qt.callLater(revealUsage);
                                }
                            }
                            objectName: "folderUsage"
                            Layout.fillWidth: true
                            color: metadata.usage === "error" || metadata.skipped > 0 ? Theme.error :
                                                                                        Theme.mOnSurfaceVariant

                            visible: metadata.measuring || metadata.usage.length > 0
                            wrapMode: Text.Wrap
                            text: {
                                if (metadata.measuring)
                                    return qsTr("Calculating space used…");
                                if (metadata.usage === "error")
                                    return qsTr("Could not measure all items. Try again.");
                                if (!metadata.usage.length)
                                    return "";
                                const size = Format.dataSizeText(metadata.usage);
                                //: %1 is the exact total including the localized byte unit.
                                const exact = qsTr("Space used (unique files): %1").arg(size);
                                //: %1 is the human-readable size, %2 the exact byte count.
                                const total = Format.usesExactSizes() ? exact : qsTr(
                                                                            "Space used (unique files): %1 (%2 bytes)").arg(
                                                                            size).arg(
                                                                            Format.exactBytesText(
                                                                                metadata.usage));
                                //: %1 is the subtotal with units, %2 counts skipped folders.
                                return metadata.skipped > 0 ? qsTr(
                                                                  "%1\nPartial result. Unavailable folders: %2").arg(
                                                                  total).arg(metadata.skipped) :
                                                              total;
                            }
                        }
                        ToolbarButton {
                            onClicked: {
                                dialog.usageRevealPending = !metadata.measuring;
                                metadata.measure();
                            }
                            enabled: !dialog.pendingUsageUri.length
                            objectName: "folderMeasure"
                            text: metadata.measuring ? qsTr("Cancel calculation") : qsTr(
                                                           "Calculate space used")
                            compact: true
                            Layout.minimumHeight: Theme.touchTargetSize
                            symbol: metadata.measuring ? "close" : metadata.usage.length ? "refresh" : "calculate"
                        }
                    }
                    GridLayout {
                        Layout.fillWidth: true
                        columns: width >= Theme.scaled(380) ? 2 : 1
                        columnSpacing: Theme.spaceL
                        // REQ-META-028: the exact number of entries, read when the panel opens. The
                        // text may still end in "+" if the directory could not be read at all, in
                        // which case the link count is the only bound available.
                        PropertyField {
                            Layout.fillWidth: true
                            objectName: "propertiesCountField"
                            label: qsTr("Items")
                            value: metadata.itemCount
                            visible: metadata.itemCount.length > 0 && metadata.kind === 1
                        }
                        PropertyField {
                            objectName: "overviewModified"
                            Layout.fillWidth: true
                            label: qsTr("Modified")
                            visible: metadata.modified.length > 0
                            value: visible ? Format.relativeTimeText(metadata.modified, Format.clockSeconds) : ""
                        }
                    }
                    RowLayout {
                        Layout.fillWidth: true
                        spacing: Theme.spaceS
                        PropertyField {
                            Layout.fillWidth: true
                            objectName: "propertiesTypeField"
                            label: qsTr("Type")
                            value: metadata.fileType || [qsTr("Unknown"), qsTr("Folder"), qsTr(
                                                             "File"), qsTr("Symbolic link"), qsTr(
                                                             "Special file")][metadata.kind]
                        }
                        ToolbarButton {
                            onClicked: metadata.detectType()
                            objectName: "detectTypeButton"
                            Layout.alignment: Qt.AlignBottom
                            // Pseudo-localized labels are much wider than the English source.
                            // Cap the button so the type value keeps room and the label wraps
                            // inside the dialog at 640 px instead of escaping its right edge.
                            Layout.maximumWidth: Theme.scaled(220)
                            text: metadata.typeDetecting ? qsTr("Detecting…") : qsTr("Detect type")
                            symbol: "search"
                            compact: false
                            wrapText: true
                            visible: metadata.kind === 2
                            enabled: metadata.typeDetectionAvailable && !metadata.busy &&
                                     !metadata.typeDetecting && !metadata.saving &&
                                     !metadata.aclSaving
                        }
                        BusyIndicator {
                            objectName: "mimeDetectionProgress"
                            Layout.preferredWidth: Theme.space2XL
                            Layout.preferredHeight: Theme.space2XL
                            Layout.alignment: Qt.AlignVCenter
                            visible: metadata.typeDetecting && !Theme.reducedMotion
                            running: visible
                            Accessible.ignored: true
                        }
                        ToolbarButton {
                            onClicked: metadata.cancelTypeDetection()
                            objectName: "cancelTypeDetection"
                            visible: metadata.typeDetecting
                            Layout.alignment: Qt.AlignBottom
                            text: qsTr("Cancel")
                            compact: true
                            symbol: "close"
                        }
                    }
                    CopyableMessage {
                        Layout.fillWidth: true
                        objectName: "typeDetectionError"
                        visible: metadata.typeDetectionError.length > 0
                        text: metadata.typeDetectionError
                        color: Theme.error
                        wrapMode: Text.Wrap
                        Accessible.role: Accessible.AlertMessage
                    }
                    ToolbarButton {

                        onClicked: dialog.showNameBytes = !dialog.showNameBytes
                        checkable: true
                        checked: dialog.showNameBytes
                        enabled: metadata.nameBytes.length > 0
                        objectName: "showNameBytes"
                        text: dialog.showNameBytes ? qsTr("Hide name bytes") : qsTr(
                                                         "Show name bytes")
                    }
                    PropertyField {
                        Layout.fillWidth: true
                        label: qsTr("Name bytes (hex)")
                        objectName: "nameBytesField"
                        value: metadata.nameBytes
                        visible: dialog.showNameBytes
                    }
                    Label {
                        Layout.fillWidth: true
                        objectName: "metadataLocalNotice"
                        visible: dialog.own.portable === false
                        text: qsTr("Local metadata does not travel with the file.")
                        font.family: Theme.fontFamily
                        color: Theme.onSecondaryContainer
                        padding: Theme.medium
                        wrapMode: Text.Wrap
                        background: Rectangle {
                            color: Theme.secondaryContainer
                            radius: Theme.radiusSmall
                        }
                    }
                    Flow {
                        id: tagFlow

                        Layout.fillWidth: true
                        Layout.preferredHeight: childrenRect.height
                        visible: tags.count > 0
                        spacing: Theme.small
                        objectName: "propertiesTagFlow"

                        Repeater {
                            id: tags

                            model: dialog.annotations.tags || []

                            delegate: Rectangle {
                                id: tagChip

                                required property string modelData
                                required property int index
                                readonly property string tone: (dialog.own.tagColors || [])[index]
                                || ""

                                width: Math.min(tagFlow.width, tagLabel.implicitWidth
                                                + Theme.medium * 2 + (tone ? Theme.medium * 2 : 0))
                                height: tagLabel.implicitHeight + Theme.small * 2
                                color: Theme.primaryContainer
                                radius: Theme.radiusFull

                                Rectangle {
                                    anchors.left: parent.left
                                    anchors.leftMargin: Theme.medium
                                    anchors.verticalCenter: parent.verticalCenter
                                    width: Theme.medium
                                    height: width
                                    radius: width / 2
                                    visible: tagChip.tone.length > 0
                                    color: tagChip.tone || "transparent"
                                    border.color: Theme.onPrimaryContainer
                                }
                                Label {
                                    id: tagLabel

                                    anchors.left: parent.left
                                    anchors.leftMargin: Theme.medium + (tagChip.tone ? Theme.medium
                                                                                       * 2 : 0)
                                    anchors.right: parent.right
                                    anchors.rightMargin: Theme.medium
                                    anchors.verticalCenter: parent.verticalCenter
                                    text: tagChip.modelData
                                    textFormat: Text.PlainText
                                    elide: Text.ElideRight
                                    font.family: Theme.fontFamily
                                    color: Theme.onPrimaryContainer
                                }
                            }
                        }
                    }
                    PropertyField {
                        Layout.fillWidth: true
                        objectName: "propertiesRating"
                        visible: value.length > 0
                        label: qsTr("Rating")
                        //: %1 is a file rating on the indicated scale.
                        value: dialog.annotations.rating ? qsTr("%1 of 5").arg(
                                                               dialog.annotations.rating) : ""
                    }
                    PropertyField {
                        Layout.fillWidth: true
                        visible: value.length > 0
                        label: qsTr("XDG rating")
                        //: %1 is a file rating on the indicated scale.
                        value: dialog.annotations["xdg-rating"] ? qsTr("%1 of 10").arg(
                                                                      dialog.annotations["xdg-rating"]) :
                                                                  ""
                    }
                    PropertyField {
                        Layout.fillWidth: true
                        objectName: "propertiesComment"
                        visible: value.length > 0
                        label: qsTr("Comment")
                        value: dialog.annotations.comment || dialog.annotations["xdg-comment"] || ""
                    }
                }

                PropertySection {
                    id: timeSection

                    Layout.fillWidth: true
                    objectName: "propertiesTimeSection"
                    title: qsTr("Time")
                    visible: dialog.page === 2 && dialog.hasDates

                    // REQ-META-011: an absent creation time hides the row instead of showing a
                    // dash, because the filesystem cannot answer at all.
                    PropertyField {
                        Layout.fillWidth: true
                        label: qsTr("Created")
                        value: Format.exactTimeText(metadata.created, metadata.createdNsec) || qsTr(
                                   "Unavailable")
                        visible: metadata.created.length > 0
                    }
                    PropertyField {
                        Layout.fillWidth: true
                        label: qsTr("Modified")
                        value: metadata.modified.length ? (Format.exactTimeText(metadata.modified,
                                                                                metadata.modifiedNsec)
                                                           || qsTr("Unavailable")) : qsTr(
                                                              "Unavailable")
                        visible: metadata.modified.length > 0
                    }
                    PropertyField {
                        Layout.fillWidth: true
                        objectName: "propertiesAccessedField"
                        label: qsTr("Last accessed")
                        visible: metadata.accessed.length > 0
                        value: visible ? Format.exactTimeText(metadata.accessed,
                                                              metadata.accessedNsec) : ""
                    }
                    // REQ-META-010: "changed" is the inode change time, which moves when
                    // permissions or ownership change even though the contents do not.
                    PropertyField {
                        Layout.fillWidth: true
                        label: qsTr("Changed")
                        value: Format.exactTimeText(metadata.changed, metadata.changedNsec) || qsTr(
                                   "Unavailable")
                        visible: metadata.changed.length > 0
                    }
                }

                PropertySection {
                    id: securitySection

                    Layout.fillWidth: true
                    objectName: "propertiesSecuritySection"
                    title: qsTr("Security")
                    visible: dialog.page === 1 && dialog.hasSecurity

                    PropertyField {
                        Layout.fillWidth: true
                        objectName: "propertiesOwnerField"
                        label: qsTr("Owner and group")
                        value: metadata.owner || qsTr("Unavailable")
                    }
                    ToolbarButton {
                        id: changeOwner
                        function revealOwnerAction() {
                            if (!activeFocus || !visible)
                                return;
                            const view = scroll.contentItem;
                            view.cancelFlick();
                            const top = mapToItem(view, 0, 0).y;
                            const bottom = top + height;
                            if (top < 0)
                                view.contentY += top;
                            else if (bottom > view.height)
                                view.contentY += bottom - view.height + Theme.spaceS;
                        }
                        onClicked: {
                            ownershipLoader.active = true;
                            ownershipLoader.item.open();
                        }
                        onActiveFocusChanged: if (activeFocus)
                                                  Qt.callLater(changeOwner.revealOwnerAction)
                        onYChanged: if (activeFocus)
                                        Qt.callLater(changeOwner.revealOwnerAction)
                        objectName: "changeOwner"
                        text: qsTr("Change owner and group…")
                        symbol: "edit"
                        wrapText: true
                        Layout.maximumWidth: parent.width
                        visible: metadata.ownershipIdentity.length > 0 && !metadata.cloudFolder && (
                                     metadata.kind === 1 || metadata.kind === 2)
                        enabled: !metadata.busy && !metadata.saving && !metadata.aclSaving
                                 && metadata.annotationStatus !== 1 && !ownershipLoader.item
                                 ?.pending
                    }
                    PropertyField {
                        Layout.fillWidth: true
                        objectName: "propertiesPermissionsField"
                        label: qsTr("Permissions")
                        value: metadata.permissions || qsTr("Unavailable")
                        HoverHandler {
                            id: modeHover
                        }
                        MetadataTip {
                            visible: modeHover.hovered && metadata.permissions.length > 0
                                     && dialog.opened
                            objectName: "propertiesPermissionsTip"
                            //: %1 is the ACL summary. Keep the line break before the explanation.
                            text: metadata.kind === 1 ? qsTr(
                                                            "%1\nDefault ACLs apply only to newly created items. Existing items keep their permissions.").arg(
                                                            metadata.permissions) :
                                                        metadata.permissions
                        }
                    }
                    // REQ-META-005: the same permissions, changeable. The grid is the nine `rwx`
                    // bits; setuid, setgid and sticky are never offered here, because a permission
                    // dialog that can hand out a set-uid bit by a stray click is a privilege
                    // escalation waiting to happen. They are shown when present, kept by every
                    // change, and dropped only by the explicit action below.
                    ColumnLayout {
                        id: permissionsEditor
                        onVisibleChanged: if (!visible && octalPaste)
                                              octalPaste.invalidateScope()

                        Layout.fillWidth: true
                        objectName: "permissionsEditor"
                        enabled: !metadata.aclSaving && !metadata.typeDetecting
                        spacing: Theme.small
                        visible: metadata.modeEditable

                        Label {
                            Accessible.role: Accessible.StaticText
                            Layout.fillWidth: true
                            color: Theme.mOnSurfaceVariant
                            font.pixelSize: Theme.fontNormal
                            text: qsTr("Change permissions")
                            textFormat: Text.PlainText
                        }
                        // A fixed 4x4 grid: the row headers in column 0 and one bit per cell. Each
                        // cell is assigned explicitly rather than flowed, so a missing or repeated
                        // cell is a layout error the probe sees instead of a silent shuffle.
                        GridLayout {
                            id: permissionGrid
                            function permissionName(bit: int): string {
                                const action = [qsTr("read"), qsTr("write"), qsTr("execute")][(8
                                                                                               - bit) % 3];
                                const owner = [qsTr("Owner"), qsTr("Group"), qsTr(
                                                   "Others")][Math.floor((8 - bit) / 3)];
                                //: %1 is the permission class and %2 the action.
                                return qsTr("%1: %2").arg(owner).arg(action);
                            }
                            columnSpacing: Theme.small
                            columns: 4
                            rowSpacing: Theme.small

                            enabled: !metadata.saving
                            opacity: metadata.saving ? 0.6 : 1

                            Repeater {
                                model: [
                                    {
                                        label: "",
                                        row: 0,
                                        column: 0,
                                        header: true
                                    },
                                    {
                                        label: qsTr("Read"),
                                        row: 0,
                                        column: 1,
                                        header: true
                                    },
                                    {
                                        label: qsTr("Write"),
                                        row: 0,
                                        column: 2,
                                        header: true
                                    },
                                    {
                                        label: qsTr("Execute"),
                                        row: 0,
                                        column: 3,
                                        header: true
                                    },
                                    {
                                        label: qsTr("Owner"),
                                        row: 1,
                                        column: 0,
                                        header: true
                                    },
                                    {
                                        label: qsTr("Group"),
                                        row: 2,
                                        column: 0,
                                        header: true
                                    },
                                    {
                                        label: qsTr("Others"),
                                        row: 3,
                                        column: 0,
                                        header: true
                                    }
                                ]

                                delegate: Label {
                                    required property var modelData

                                    Accessible.ignored: modelData.label.length === 0
                                    Accessible.role: Accessible.StaticText
                                    Layout.alignment: Qt.AlignVCenter | Qt.AlignLeft
                                    Layout.column: modelData.column
                                    Layout.row: modelData.row
                                    color: Theme.mOnSurfaceVariant
                                    text: modelData.label
                                }
                            }
                            Repeater {
                                model: [8, 7, 6, 5, 4, 3, 2, 1, 0]

                                delegate: Rectangle {
                                    id: permissionBit
                                    required property int modelData

                                    Accessible.onPressAction: metadata.togglePermission(
                                                                  permissionBit.modelData)
                                    Keys.onSpacePressed: metadata.togglePermission(
                                                             permissionBit.modelData)

                                    Accessible.checkable: true
                                    Accessible.checked: (metadata.mode & (1
                                                                          << permissionBit.modelData))
                                                        !== 0
                                    Accessible.name: permissionGrid.permissionName(
                                                         permissionBit.modelData)
                                    // A screen reader hears the bit as a checkbox with its current
                                    // state; the keyboard reaches it through `activeFocusOnTab` and
                                    // the space key. Neither path can produce a special bit, because
                                    // only the nine `rwx` bits exist here.
                                    Accessible.role: Accessible.CheckBox
                                    Layout.alignment: Qt.AlignCenter
                                    Layout.column: (8 - permissionBit.modelData) % 3 + 1
                                    Layout.preferredHeight: Math.max(Theme.touchTargetSize,
                                                                     Theme.scaled(
                                                                         Theme.touchTargetSize),
                                                                     Theme.scaled(
                                                                         Theme.rowHeights[3]))
                                    Layout.preferredWidth: Math.max(Theme.touchTargetSize,
                                                                    Theme.scaled(
                                                                        Theme.touchTargetSize),
                                                                    Theme.scaled(
                                                                        Theme.rowHeights[3]))
                                    Layout.row: Math.floor((8 - permissionBit.modelData) / 3) + 1
                                    activeFocusOnTab: true
                                    border.color: Theme.focusRingColor
                                    border.width: permissionBit.activeFocus
                                                  ? Theme.focusStrokeWidth :
                                                    permissionBitMouse.hovered
                                                    ? Theme.focusStrokeWidth : 0
                                    color: permissionBit.Accessible.checked
                                           ? Theme.primaryContainer : Theme.surfaceContainer
                                    enabled: !metadata.saving
                                    objectName: "permissionBit" + permissionBit.modelData
                                    radius: Theme.radiusSmall

                                    Label {
                                        Accessible.ignored: true
                                        anchors.centerIn: parent
                                        color: Theme.mOnSurface
                                        text: permissionBit.Accessible.checked ? "\u2713" : ""
                                    }
                                    HoverHandler {
                                        id: permissionBitMouse

                                        enabled: !metadata.saving
                                    }
                                    // Mouse and touch go through the tap handler; the keyboard
                                    // through space; assistive technology through `onPressAction`.
                                    TapHandler {

                                        onTapped: metadata.togglePermission(permissionBit.modelData)
                                        enabled: !metadata.saving
                                    }
                                }
                            }
                        }
                        Label {
                            Accessible.role: Accessible.StaticText
                            Layout.fillWidth: true
                            color: Theme.mOnSurfaceVariant
                            text: qsTr(
                                      "This object also has set-user-ID, set-group-ID or sticky bits. They are kept when you change the permissions above.")
                            visible: metadata.specialBits
                            wrapMode: Text.Wrap
                        }
                        ToolbarButton {

                            onClicked: metadata.clearSpecialBits()
                            Layout.fillWidth: true
                            enabled: !metadata.saving
                            objectName: "clearSpecialBitsButton"
                            text: qsTr("Remove special bits")
                            visible: metadata.specialBits
                        }
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: Theme.small

                            TextField {
                                id: octalField

                                Keys.onEnterPressed: applyOctalButton.clicked()
                                Keys.onReturnPressed: applyOctalButton.clicked()
                                ContextMenu.menu: TextPasteMenu {
                                    editor: octalField
                                    policy: octalPaste
                                }

                                Accessible.name: qsTr("Octal mode")
                                Layout.fillWidth: true
                                Layout.preferredHeight: Theme.scaled(Theme.rowHeights[4])
                                color: Theme.mOnSurface
                                enabled: !metadata.saving
                                font.family: Theme.fontFamily
                                objectName: "octalField"
                                padding: Theme.small
                                placeholderText: qsTr("Octal mode, for example 640")
                                placeholderTextColor: Theme.mOnSurfaceVariant
                                selectByMouse: true
                                selectedTextColor: Theme.onSurface
                                selectionColor: Theme.primaryContainer
                                verticalAlignment: TextInput.AlignVCenter

                                background: Rectangle {
                                    border.color: Theme.focusRingColor
                                    border.width: octalField.activeFocus ? Theme.focusStrokeWidth :
                                                                           0
                                    color: Theme.surfaceContainer
                                    radius: Theme.radiusSmall
                                }
                            }
                            ToolbarButton {
                                id: applyOctalButton

                                onClicked: metadata.applyMode(octalField.text)

                                // `Layout.alignment`, never `anchors`: an item inside a layout that
                                // anchors itself is positioned against the layout's bounds and cannot
                                // be laid out by it, which is how this row ended up with a 512-point
                                // implicit width and pushed the button past the dialog's right edge.
                                Layout.alignment: Qt.AlignVCenter

                                // The field takes the room left after the button, whose width is a
                                // token multiple rather than "whatever is left": `implicitWidth` read
                                // zero while the row was being solved. Without a floor the button was
                                // pushed past the dialog's right edge, where it is visible, enabled and
                                // unclickable — every action must stay reachable with a mouse.
                                Layout.minimumWidth: Theme.space3XL * 3
                                Layout.preferredWidth: Theme.space3XL * 3
                                enabled: !metadata.saving && octalField.text.length > 0
                                objectName: "applyOctalButton"
                                text: qsTr("Apply")
                            }
                        }
                        CopyableMessage {
                            Accessible.role: Accessible.AlertMessage
                            Layout.fillWidth: true
                            color: metadata.saving ? Theme.mOnSurfaceVariant : Theme.error
                            objectName: "modeErrorLabel"
                            text: metadata.modeError
                            textFormat: Text.PlainText
                            visible: metadata.modeError.length > 0
                            wrapMode: Text.Wrap
                        }
                        TextPasteStatus {
                            objectName: "octalPasteStatus"
                            policy: octalPaste
                        }
                    }
                    // REQ-META-047: a symbolic link has no permissions of its own. On Linux `chmod`
                    // on a link silently changes its *target*, so the editor is absent and says why
                    // instead of offering an action that would affect a different object.
                    Label {
                        Accessible.role: Accessible.StaticText
                        Layout.fillWidth: true
                        color: Theme.mOnSurfaceVariant
                        objectName: "symlinkPermissionsNote"
                        text: qsTr(
                                  "A symbolic link does not have permissions of its own, so they cannot be changed.")
                        visible: metadata.kind === 3
                        wrapMode: Text.Wrap
                    }
                    Label {
                        Accessible.role: Accessible.StaticText
                        Layout.fillWidth: true
                        color: Theme.mOnSurfaceVariant
                        objectName: "specialFilePermissionsNote"
                        text: qsTr(
                                  "Permissions of special files are shown but cannot be changed here.")
                        visible: metadata.kind === 4
                        wrapMode: Text.Wrap
                    }
                    // REQ-META-118: the entries behind the trailing "+" of the permissions line,
                    // in the same form `getfacl` prints. The row is hidden when the file has no
                    // ACL that grants anything beyond its mode.
                    PropertyField {
                        Layout.fillWidth: true
                        label: qsTr("Access control list")
                        value: metadata.acl
                        visible: metadata.acl.length > 0
                    }
                    PropertyField {
                        Layout.fillWidth: true
                        objectName: "propertiesDefaultAclField"
                        label: qsTr("Default ACL")
                        value: metadata.aclDefaultText
                        visible: metadata.kind === 1 && metadata.aclDefaultText.length > 0
                    }
                    Label {
                        Layout.fillWidth: true
                        Accessible.role: Accessible.StaticText
                        visible: metadata.kind === 1 && metadata.aclAvailable && metadata.aclDefaultText.length === 0
                        text: dialog.extra.defaultAclReadable ? qsTr("No default ACL is set for this folder.")
                              : dialog.extra.aclReadFailed ? qsTr("Could not read the default ACL. Reopen Properties to retry.")
                              : qsTr("Default ACLs are not supported here.")
                        color: Theme.mOnSurfaceVariant
                        wrapMode: Text.Wrap
                    }
                    RowLayout {
                        Layout.fillWidth: true
                        spacing: Theme.spaceS
                        visible: metadata.kind === 1 || metadata.kind === 2
                        ToolbarButton {
                            id: editAclButton
                            onClicked: dialog.aclDialog.open()
                            objectName: "editAclButton"
                            text: qsTr("Edit ACL…")
                            symbol: "edit"
                            compact: true
                            enabled: metadata.aclAvailable && !metadata.saving &&
                                     !metadata.aclSaving && !metadata.typeDetecting
                        }
                        Label {
                            Layout.fillWidth: true
                            Accessible.role: Accessible.StaticText
                            visible: (metadata.kind === 1 || metadata.kind === 2) &&
                                     !metadata.aclAvailable
                            text: dialog.extra.aclReadFailed ? qsTr("Could not read the ACL. Check access and reopen Properties.")
                                  : dialog.extra.aclReadFailed === false ? qsTr("This filesystem does not support ACLs.")
                                  : qsTr("ACL editing is not available for this object.")
                            color: Theme.mOnSurfaceVariant
                            wrapMode: Text.Wrap
                        }
                    }
                    Label {
                        Layout.fillWidth: true
                        objectName: "propertiesCapabilityIssue"
                        Accessible.role: Accessible.StaticText
                        visible: !!dialog.extra.capabilityIssue
                        text: {
                            if (!visible)
                                return "";
                            switch (dialog.extra.capabilityIssue) {
                            case "unsupported":
                                return qsTr(
                                            "File capabilities are not supported by this filesystem.");
                            case "denied":
                                return qsTr(
                                            "File capabilities could not be read: permission denied.");
                            case "invalid":
                                return qsTr("File capabilities metadata is malformed.");
                            default:
                                return qsTr("File capabilities could not be read.");
                            }
                        }
                        color: dialog.extra.capabilityIssue === "unsupported"
                               ? Theme.mOnSurfaceVariant : Theme.error
                        wrapMode: Text.Wrap
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: Theme.small
                        visible: !!dialog.extra.capabilities && ((
                                                                     dialog.extra.capabilities.permitted
                                                                     ?.length || 0) + (
                                                                     dialog.extra.capabilities.inheritable
                                                                     ?.length || 0) > 0)

                        Label {
                            text: qsTr("File capabilities")
                            color: Theme.mOnSurfaceVariant
                            font.family: Theme.fontFamily
                            font.pixelSize: Theme.fontNormal
                        }
                        Flow {
                            Layout.fillWidth: true
                            objectName: "propertiesCapabilityFlow"
                            spacing: Theme.small
                            Accessible.name: qsTr("File capabilities")
                            Repeater {
                                model: {
                                    const capabilities = dialog.extra.capabilities || ({});
                                    const permitted = (capabilities.permitted || []).map(name => ({
                                        name: name,
                                        kind: "permitted",
                                        effective: capabilities.effective === true
                                    }));
                                    const inheritable = (capabilities.inheritable || []).map(name
                                                                                             => ({
                                                                                                 name: name,
                                                                                                 kind: "inheritable",
                                                                                                 effective:
                                                                                                 false
                                                                                             }));
                                    return permitted.concat(inheritable);
                                }
                                delegate: Label {
                                    required property var modelData
                                    Accessible.role: Accessible.StaticText
                                    Accessible.name: text
                                    objectName: "propertiesCapabilityBadge"
                                    //: %1 is a Linux capability name such as cap_setuid, %2 its state. Preserve the name.
                                    text: modelData.kind === "inheritable" || modelData.effective
                                          ? qsTr("%1 — %2").arg(modelData.name).arg(modelData.kind
                                                                                    === "inheritable"
                                                                                    ? qsTr("inheritable") :
                                                                                      qsTr("effective")) :
                                            modelData.name
                                    width: Math.min(implicitWidth, parent.width)
                                    padding: Theme.small
                                    font.family: Theme.fontFamily
                                    font.pixelSize: Theme.fontNormal
                                    wrapMode: Text.Wrap
                                    color: Theme.onPrimaryContainer
                                    background: Rectangle {
                                        color: Theme.primaryContainer
                                        radius: Theme.radiusFull
                                    }
                                }
                            }
                        }
                    }
                    PropertyField {
                        Layout.fillWidth: true
                        objectName: "propertiesCapabilityRootField"
                        label: qsTr("Capability root ID")
                        visible: dialog.extra.capabilities?.rootId != null
                        value: visible ? String(dialog.extra.capabilities.rootId) : ""
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: Theme.small
                        visible: !!dialog.extra.flags?.length

                        Label {
                            text: qsTr("File flags")
                            color: Theme.mOnSurfaceVariant
                            font.family: Theme.fontFamily
                            font.pixelSize: Theme.fontNormal
                        }
                        Flow {
                            Layout.fillWidth: true
                            spacing: Theme.small
                            Repeater {
                                model: dialog.extra.flags || []
                                delegate: Label {
                                    required property string modelData
                                    text: modelData === "immutable" ? qsTr("Immutable") : modelData
                                                                      === "append" ? qsTr(
                                                                                         "Append only") :
                                                                                     modelData
                                                                                     === "compressed"
                                                                                     ? qsTr("Compressed") :
                                                                                       qsTr("Exclude from dump")
                                    padding: Theme.small
                                    font.family: Theme.fontFamily
                                    font.pixelSize: Theme.fontNormal
                                    color: Theme.onPrimaryContainer
                                    background: Rectangle {
                                        color: Theme.primaryContainer
                                        radius: Theme.radiusFull
                                    }
                                }
                            }
                        }
                    }
                    PropertyField {
                        Layout.fillWidth: true
                        objectName: "propertiesLabelField"
                        label: qsTr("SELinux context")
                        visible: !!dialog.extra.label
                        value: visible ? dialog.extra.label : ""
                    }
                }

                PropertySection {
                    id: storageSection

                    Layout.fillWidth: true
                    objectName: "propertiesStorageSection"
                    title: qsTr("Storage")
                    visible: dialog.page === 3 && dialog.hasStorage

                    PropertyField {
                        Layout.fillWidth: true
                        objectName: "propertiesAllocationField"
                        label: qsTr("Allocated on disk")
                        visible: metadata.kind === 2 && !!dialog.extra.allocated
                        value: visible ? Format.dataSizeText(dialog.extra.allocated) : ""
                    }
                    PropertyField {
                        Layout.fillWidth: true
                        objectName: "propertiesSharedBlocks"
                        visible: dialog.extra.sharedBlocks === true
                        label: qsTr("Disk blocks")
                        value: qsTr("Shared with other files")
                    }
                    PropertyField {
                        Layout.fillWidth: true
                        objectName: "propertiesOpenCount"
                        visible: !!dialog.annotations.opened
                        label: qsTr("Opens on this device")
                        value: dialog.annotations.opened || ""
                    }
                    // REQ-META-013: how many names the inode has; more than one means the file
                    // survives under another name and an edit through either is seen by both.
                    PropertyField {
                        Layout.fillWidth: true
                        label: qsTr("Links")
                        value: metadata.links
                        visible: metadata.links.length > 0
                    }
                    ToolbarButton {
                        onClicked: metadata.calculateChecksum()
                        objectName: "propertiesChecksumButton"
                        visible: metadata.canChecksum
                        text: metadata.checking ? qsTr("Cancel calculation") : qsTr(
                                                      "Calculate CRC32C")
                        symbol: metadata.checking ? "close" : "calculate"
                    }
                    PropertyField {
                        Layout.fillWidth: true
                        objectName: "propertiesChecksum"
                        visible: metadata.checksum.length > 0
                        label: qsTr("Checksum (CRC32C)")
                        value: metadata.checksum
                    }
                    ToolbarButton {
                        onClicked: dialog.showRegions = !dialog.showRegions
                        objectName: "propertiesLayoutToggle"
                        visible: !!dialog.extra.regions?.length
                        text: dialog.showRegions ? qsTr("Hide file layout") : qsTr(
                                                       "Show file layout")
                        symbol: dialog.showRegions ? "expand_less" : "expand_more"
                    }
                    PropertyField {
                        Layout.fillWidth: true
                        objectName: "propertiesRegionsField"
                        label: qsTr("File layout (byte offsets)")
                        visible: dialog.showRegions && !!dialog.extra.regions?.length
                        //: %1 is the exact byte offset and %2 the human-readable length.
                        value: visible ? dialog.extra.regions.map(r => (r.hole ? qsTr(
                                                                                     "Hole at %1 · %2") :
                                                                                 //: %1 is a byte offset and %2 the length of the data extent.
                                                                                 qsTr("Data at %1 · %2")).arg(
                                             Format.exactBytesText(r.offset)).arg(
                                             Format.dataSizeText(r.length))).join("\n") : ""
                    }
                }

                PropertySection {
                    id: additionalSection

                    Layout.fillWidth: true
                    objectName: "propertiesAdditionalSection"
                    title: qsTr("Additional")
                    visible: dialog.page === 2 && (!!dialog.extra.attributes?.length || dialog.extra.project != null
                             || metadata.device.length > 0 || metadata.ioBlockSize.length > 0)

                    PropertyField {
                        Layout.fillWidth: true
                        objectName: "propertiesProjectField"
                        label: qsTr("Project ID")
                        visible: dialog.extra.project != null
                        value: visible ? String(dialog.extra.project) : ""
                    }
                    // REQ-META-015: only a device node has a device number, so the row is hidden
                    // for ordinary files rather than shown empty.
                    PropertyField {
                        Layout.fillWidth: true
                        label: qsTr("Device")
                        value: metadata.device
                        visible: metadata.device.length > 0
                    }
                    // REQ-META-016: the filesystem's preferred I/O size.
                    PropertyField {
                        Layout.fillWidth: true
                        label: qsTr("Block size")
                        value: Format.dataSizeText(metadata.ioBlockSize) || qsTr("Unavailable")
                        visible: metadata.ioBlockSize.length > 0
                    }
                    PropertyField {
                        Layout.fillWidth: true
                        objectName: "propertiesAttributesField"
                        //: %1 is the number of attribute names on this file.
                        label: qsTr("Extended attributes (%1)").arg(dialog.extra.attributes?.length
                                                                    || 0)
                        visible: !!dialog.extra.attributes?.length
                        value: {
                            if (!visible)
                                return "";
                            const names = dialog.extra.attributes.slice(0, 200);
                            const remaining = dialog.extra.attributes.length - names.length;
                            if (remaining > 0) {
                                //: %1 is the count of additional attributes omitted from the list.
                                names.push(qsTr("… %1 more").arg(remaining));
                            }
                            return names.join("\n");
                        }
                    }
                }
            }
            Label {
                Layout.fillWidth: true
                color: Theme.mOnSurfaceVariant
                text: qsTr("These are the link's own properties, not its target's.")
                visible: metadata.kind === 3
                wrapMode: Text.Wrap
            }
        }
    }
    enter: Transition {
        NumberAnimation {
            duration: Motion.popupEffectsDuration
            easing.bezierCurve: Motion.popupEffectsCurve
            easing.type: Easing.BezierSpline
            from: 0
            property: "opacity"
            to: 1
        }
    }
    exit: Transition {
        NumberAnimation {
            duration: Motion.popupEffectsDuration
            easing.bezierCurve: Motion.popupEffectsCurve
            easing.type: Easing.BezierSpline
            from: 1
            property: "opacity"
            to: 0
        }
    }
    footer: Item {
        implicitHeight: Theme.space4XL + Theme.spaceL

        ToolbarButton {
            id: showExtensions
            onClicked: extensions.open()
            objectName: "showExtensions"
            visible: dialog.single
            anchors.left: parent.left
            anchors.leftMargin: Theme.space2XL
            anchors.verticalCenter: parent.verticalCenter
            // Mirroring anchors makes x depend on width. Budget by sibling
            // widths instead so the footer works in both layout directions.
            width: Math.min(implicitWidth, Math.max(0, parent.width - 2 * Theme.space2XL
                                                    - closeButton.width - Theme.spaceS - (
                                                        editMetadata.visible ? editMetadata.width
                                                                               + Theme.spaceS : 0)))
            enabled: !metadata.busy && !metadata.error.length
            text: qsTr("Extensions")
        }
        ToolbarButton {
            id: editMetadata
            onClicked: dialog.annotationDialog.open()
            objectName: "editMetadata"
            anchors.right: closeButton.left
            anchors.rightMargin: Theme.spaceS
            anchors.verticalCenter: parent.verticalCenter
            visible: dialog.single && !!dialog.own.revision
            enabled: !metadata.busy && !metadata.saving && !metadata.aclSaving &&
                     !metadata.typeDetecting && metadata.annotationStatus !== 1
            compact: editLabel.advanceWidth + closeButton.implicitWidth
                     + showExtensions.implicitWidth + Theme.space4XL * 3 > parent.width
            symbol: "edit"
            text: qsTr("Edit metadata")
            TextMetrics {
                id: editLabel
                font: editMetadata.font
                text: editMetadata.text
            }
        }
        ToolbarButton {
            id: closeButton

            onClicked: dialog.close()
            objectName: "propertiesClose"

            anchors.right: parent.right
            anchors.rightMargin: Theme.space2XL
            anchors.verticalCenter: parent.verticalCenter
            text: qsTr("Close")
        }
    }
    header: Column {
        Label {
            bottomPadding: Theme.spaceM
            color: Theme.mOnSurface
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontHeadline
            padding: Theme.space2XL
            text: qsTr("Properties")
        }
        RowLayout {
            id: pageStrip
            readonly property bool iconsOnly: generalTab.labelWidth + accessTab.labelWidth
                                              + datesTab.labelWidth + storageTab.labelWidth
                                              + 3 * spacing > width
            width: parent.width - 2 * Theme.space2XL
            x: Theme.space2XL
            visible: dialog.single && !metadata.busy && !metadata.error.length
                     && (dialog.hasSecurity || dialog.hasDetails || dialog.hasStorage)
            spacing: Theme.spaceXS
            Accessible.role: Accessible.PageTabList
            component PropertyTab: ToolbarButton {
                id: pageButton
                required property int index
                required property string glyph
                readonly property real labelWidth: visible ? Math.max(Theme.touchTargetSize,
                                                    tabText.advanceWidth + 2 * Theme.medium + 4) : 0
                onClicked: dialog.selectPage(index)
                Keys.onLeftPressed: dialog.stepPage(mirrored ? 1 : -1)
                Keys.onRightPressed: dialog.stepPage(mirrored ? -1 : 1)
                objectName: "propertiesTab" + index
                Layout.fillWidth: true
                Layout.minimumWidth: Theme.touchTargetSize
                Layout.minimumHeight: Theme.touchTargetSize
                compact: pageStrip.iconsOnly
                symbol: compact ? glyph : ""
                Layout.preferredWidth: compact ? Theme.touchTargetSize : labelWidth
                checked: dialog.page === index
                Accessible.role: Accessible.PageTab
                Accessible.selected: checked
                TextMetrics {
                    id: tabText
                    font: pageButton.font
                    text: pageButton.text
                }
            }
            PropertyTab {
                id: generalTab
                index: 0
                text: qsTr("General")
                glyph: "info"
            }
            PropertyTab {
                id: accessTab
                index: 1
                visible: dialog.hasSecurity
                text: qsTr("Access")
                glyph: "lock"
            }
            PropertyTab {
                id: datesTab
                index: 2
                visible: dialog.hasDetails
                text: qsTr("Time and metadata")
                glyph: "schedule"
            }
            PropertyTab {
                id: storageTab
                index: 3
                visible: dialog.hasStorage
                text: qsTr("Storage")
                glyph: "storage"
            }
        }
        Loader {
            width: parent.width
            active: dialog.showSaveProgress && !dialog.aclDialog?.visible
            sourceComponent: saveProgress
        }
        Label {
            width: parent.width
            visible: dialog.single && text.length > 0 && !dialog.aclDialog?.visible
            text: !metadata.modeEditable && metadata.modeError.length ? metadata.modeError :
                                                                        metadata.aclError
            textFormat: Text.PlainText
            wrapMode: Text.Wrap
            color: Theme.error
            Accessible.role: Accessible.AlertMessage
        }
    }
    Timer {
        id: saveDelay
        // Leave time for layout and the first frame within the 200 ms deadline.
        interval: 120
        onTriggered: dialog.showSaveProgress = dialog.savingPermissions
    }
    Component {
        id: saveProgress
        Rectangle {
            objectName: "permissionsSaveProgress"
            color: Theme.primaryContainer
            radius: Theme.radiusLarge
            implicitHeight: saveActions.implicitHeight + 2 * Theme.spaceS
            RowLayout {
                id: saveActions
                anchors.fill: parent
                anchors.margins: Theme.spaceS
                spacing: Theme.spaceS
                BusyIndicator {
                    Layout.preferredWidth: Theme.space2XL
                    Layout.preferredHeight: Theme.space2XL
                    running: !Theme.reducedMotion && visible
                    visible: !Theme.reducedMotion
                    Accessible.ignored: true
                }
                Label {
                    objectName: "permissionsSaveStatus"
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    color: Theme.onPrimaryContainer
                    wrapMode: Text.Wrap
                    Accessible.role: Accessible.StaticText
                    text: metadata.stoppingSave ? qsTr(
                                                      "Cancellation requested. Waiting for the result…") :
                                                  qsTr("Applying permissions…")
                }
                ToolbarButton {
                    objectName: "cancelPermissionsSave"
                    visible: !dialog.aclDialog?.visible
                    enabled: !metadata.stoppingSave
                    text: qsTr("Cancel")
                    onClicked: metadata.cancelSave()
                }
            }
        }
    }

    // REQ-UX-023: bounded async clipboard for octal input.
    FilenamePastePolicy {
        id: octalPaste
        target: detailsLoader.item?.modeField ?? null
        plainText: true
        blocked: metadata.saving
    }

    Shortcut {
        enabled: dialog.canNavigate
        sequence: "Ctrl+Tab"
        onActivated: dialog.stepPage(1)
    }
    Shortcut {
        enabled: dialog.canNavigate
        sequence: "Ctrl+Shift+Tab"
        onActivated: dialog.stepPage(-1)
    }
    PropertiesModel {
        id: metadata

        objectName: "propertiesModel"
        onBusyChanged: {
            // Each inspection clears the previous result, including refresh
            // after editing metadata. Consume the URI once, never on tab changes.
            if (busy)
                dialog.pendingUsageUri = requestedUri;
            else if (dialog.pendingUsageUri)
                Qt.callLater(dialog.startPendingUsage);
        }
    }
    // Keep each editor alive after first use. Pending writes and focus restoration
    // must survive closing the parent while an editor is active.
    Loader {
        id: annotationLoader
        active: false
        sourceComponent: AnnotationDialog {
            objectName: "annotationEditor"
            metadata: metadata
            values: Object.assign({}, dialog.annotations, {
                                      tagColors: dialog.own.tagColors || []
                                  })
            trigger: editMetadata
        }
    }
    Loader {
        id: ownershipLoader
        active: false
        sourceComponent: OwnershipDialog {
            onRefreshRequested: {
                if (dialog.opened) {
                    metadata.inspect(metadata.requestedUri, metadata.displayName);
                    closeButton.forceActiveFocus();
                }
            }
            metadata: metadata
            trigger: detailsLoader.item.ownerButton
            objectName: "ownershipEditor"
        }
    }
    Loader {
        id: aclLoader
        active: false
        sourceComponent: AclEditorDialog {
            metadata: metadata
            progressComponent: dialog.showSaveProgress ? saveProgress : null
            hostDialog: dialog
            returnFocusItem: detailsLoader.item.aclButton
            objectName: "aclEditor"
        }
    }
    Dialog {
        id: extensions
        readonly property string accessibleName: title
        readonly property var catalog: metadata.extensions.length ? JSON.parse(metadata.extensions) :
                                                                    ({})
        readonly property string response: metadata.extensionResult
        onOpened: {
            metadata.extensionRequest(-1);
            extensionsClose.forceActiveFocus();
        }
        onClosed: {
            metadata.extensionRequest(-2);
            showExtensions.forceActiveFocus();
        }
        objectName: "extensionDialog"
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(640, parent ? parent.width - Theme.space3XL : 640)
        height: Math.min(600, parent ? parent.height - Theme.space3XL : 600)
        padding: Theme.spaceL
        modal: true
        closePolicy: Popup.CloseOnEscape
        title: qsTr("Extensions")
        background: Rectangle {
            radius: Theme.radiusDialog
            color: Theme.surfaceContainerHigh
            border.color: Theme.outline
            border.width: 1
        }
        header: Label {
            text: extensions.title
            padding: Theme.spaceL
            color: Theme.mOnSurface
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontHeadline
        }
        contentItem: ColumnLayout {
            spacing: Theme.spaceM
            Label {
                id: actionStatus
                objectName: "extensionStatus"
                activeFocusOnTab: metadata.extensionBusy || activeFocus
                Accessible.role: Accessible.StaticText
                Accessible.name: text
                padding: Theme.spaceS
                background: Rectangle {
                    color: Theme.surfaceContainerHigh
                    radius: Theme.radiusSmall
                    border.width: actionStatus.activeFocus ? Theme.focusStrokeWidth : 0
                    border.color: Theme.focusRingColor
                }
                Layout.fillWidth: true
                Layout.maximumHeight: extensions.availableHeight / 4
                clip: true
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
                maximumLineCount: 3
                elide: Text.ElideRight
                color: Theme.mOnSurface
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontNormal
                text: metadata.extensionBusy ? qsTr("Working…") : extensions.response === "timeout"
                                               ? qsTr("The extension timed out.") :
                                                 extensions.response === "error" ? qsTr(
                                                                                       "Cannot run the extension.") :
                                                                                   //: %1 is the output of the selected extension.
                                                                                   extensions.response.length
                                                                                   ? qsTr("Result: %1").arg(
                                                                                         JSON.parse(
                                                                                             extensions.response).text.trim(
                                                                                             )) : extensions.catalog.rows
                                                                                     ?.length ? qsTr(
                                                                                                    "Allow the listed permissions for one run only.") :
                                                                                                qsTr("No matching actions")
            }
            ScrollView {
                id: actionScroll
                objectName: "extensionViewport"
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                activeFocusOnTab: enabled && contentHeight > availableHeight
                contentWidth: availableWidth
                ColumnLayout {
                    width: actionScroll.availableWidth
                    spacing: Theme.spaceM
                    Repeater {
                        model: extensions.catalog.rows || []
                        delegate: Rectangle {
                            id: actionCard
                            required property var modelData
                            required property int index
                            Layout.fillWidth: true
                            implicitHeight: actionDetails.implicitHeight + 2 * Theme.spaceL
                            radius: Theme.radiusLarge
                            color: Theme.surfaceContainerLow
                            ColumnLayout {
                                id: actionDetails
                                anchors.fill: parent
                                anchors.margins: Theme.spaceL
                                spacing: Theme.spaceS
                                Label {
                                    Layout.fillWidth: true
                                    wrapMode: Text.Wrap
                                    textFormat: Text.PlainText
                                    font.family: Theme.fontFamily
                                    font.pixelSize: Theme.fontLarger
                                    color: Theme.mOnSurface
                                    text: actionCard.modelData.source === "builtin" ? qsTr(
                                                                                          "File name") :
                                                                                      actionCard.modelData.title
                                }
                                Label {
                                    readonly property var entry: actionCard.modelData
                                    readonly property string origin: entry.source === "builtin"
                                                                     ? qsTr("Built-in") :
                                                                       entry.source === "system"
                                                                       ? qsTr("System") : qsTr(
                                                                             "User")
                                    //: %1 is the list of requested capabilities.
                                    readonly property string grants: qsTr("Permissions: %1").arg(
                                                                         entry.permissions.join(
                                                                             ", "))
                                    Layout.fillWidth: true
                                    wrapMode: Text.Wrap
                                    textFormat: Text.PlainText
                                    font.family: Theme.fontFamily
                                    font.pixelSize: Theme.fontNormal
                                    color: Theme.mOnSurface
                                    text: [entry.name, entry.version || qsTr("Version unknown"),
                                        entry.author || qsTr("Author unknown"), origin].join(" · ")
                                    + "\n" + entry.plugin + " · API " + entry.api_version + "\n"
                                    + grants

                                }
                                ToolbarButton {
                                    onActiveFocusChanged: {
                                        if (!activeFocus)
                                            return;
                                        const view = actionScroll.contentItem;
                                        const top = actionCard.mapToItem(view.contentItem, 0, 0).y;
                                        const bottom = top + actionCard.height;
                                        if (bottom > view.contentY + view.height)
                                            view.contentY = bottom - view.height;
                                        else if (top < view.contentY)
                                            view.contentY = top;
                                    }
                                    onClicked: metadata.extensionRequest(actionCard.index)
                                    objectName: "runExtension" + actionCard.index
                                    Layout.maximumWidth: actionDetails.width
                                    wrapText: true
                                    enabled: !metadata.extensionBusy &&
                                             !actionCard.modelData.disabled
                                    text: actionCard.modelData.disabled ? qsTr(
                                                                              "Disabled after three failures") :
                                                                          qsTr("Allow once and run")
                                }
                            }
                        }
                    }
                    Repeater {
                        model: extensions.catalog.issues || []
                        delegate: Label {
                            required property string modelData
                            Layout.fillWidth: true
                            textFormat: Text.PlainText
                            wrapMode: Text.Wrap
                            font.family: Theme.fontFamily
                            font.pixelSize: Theme.fontNormal
                            color: Theme.mOnSurface
                            //: %1 identifies a rejected extension and the cause.
                            text: qsTr("Unavailable: %1").arg(modelData.endsWith(
                                                                  ": unsupported api_version (expected 1.0)")
                                                              ? qsTr("This extension requires a different API version.") :
                                                                modelData)
                        }
                    }
                }
            }
        }
        footer: Item {
            implicitHeight: Theme.space4XL + Theme.spaceL
            ToolbarButton {
                id: extensionsClose
                onClicked: extensions.close()
                objectName: "extensionsClose"
                KeyNavigation.tab: metadata.extensionBusy ? actionStatus : null
                anchors.right: parent.right
                anchors.rightMargin: Theme.spaceL
                anchors.verticalCenter: parent.verticalCenter
                text: qsTr("Close")
            }
        }
    }
}
