pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

Rectangle {
    id: row
    // A view change can retire the delegate before its asynchronous children
    // finish incubating. Cancel them while the delegate context is still valid.
    property bool disposing: false
    Component.onDestruction: disposing = true
    required property var controller
    required property string name
    required property string entryUri
    required property bool isDirectory
    required property bool isSelected
    required property int index
    /// The entry's kind: directory, file, symlink, special or unknown (REQ-META-002).
    required property string kindId
    /// The name as a hex byte dump when it is not valid UTF-8; empty otherwise
    /// (REQ-META-001).
    required property string nameHex
    /// Localized shared MIME database description, collected on a worker.
    required property string typeDescription
    /// Raw MIME remains available for technical metadata.
    required property string mime
    /// Material Symbol for this file, chosen by MIME (REQ-META-027).
    required property string iconSymbol
    /// Link count when the file has more than one name (REQ-META-013); empty otherwise.
    required property string linkBadge
    /// Logical size in bytes; -1 when the backend reported none (directories).
    required property var size
    required property var allocated
    /// Exact backend decimal roles; never round these through JavaScript Number.
    required property string sizeBytes
    required property string allocatedBytes
    /// Unix seconds: epoch zero and negative dates are valid.
    required property string modifiedText
    required property bool modifiedAvailable
    required property bool executeBits
    // Pure projection of listing roles. Never probe a path from a delegate.
    function ruleText() {
        const rules = hicsPreferences.rowRules;
        if (!rules || controller.icons || kindId !== "file" || nameHex.length
                || iconSymbol === "warning" || cutPending || controller.inlineRenameUri === entryUri)
            return "";
        const labels = [];
        const days = [0, 30, 90, 365][rules & 3];
        const mib = [0, 100, 1024, 10240][(rules >> 2) & 3];
        if (days && modifiedAvailable && Format.clockSeconds - Number(modified) >= days * 86400
                && (/^(text\/plain|application\/(pdf|msword|rtf|vnd\.(oasis\.opendocument|openxmlformats-officedocument|ms-)))/.test(mime)
                    || /\.(txt|md|pdf|docx?|xlsx?|pptx?|odt|ods|odp|rtf)\u2069?$/i.test(name)))
            labels.push(qsTr("Old document"));
        if (mib && sizeBytes.length && Number(sizeBytes) >= mib * 1048576)
            labels.push(qsTr("Large"));
        if ((rules & 16) && executeBits)
            labels.push(qsTr("Execute bit"));
        return labels.join(" · ");
    }
    required property int modifiedNsec
    required property var modified
    readonly property alias renameAnchorUri: row.entryUri
    /// Visual keyboard cursor on this row. The debounced cursor announcement and the
    /// virtual row's `focused` state own AT; an `Accessible.focused` binding here made
    /// Qt emit a Focus event for every row passed by a held arrow key.
    readonly property bool focusedRow: controller.cursorRow === index && controller.activeFocus
    readonly property Item renameNameSlot: controller.icons ? captionLabel : nameColumn
    readonly property bool cutPending: {
        const revision = cutLifecycle.revision;
        return cutLifecycle.isCut(entryUri);
    }
    /// What a screen reader says once for this row (spec 21 §3.4, REQ-A11Y-018): the
    /// name, the localized kind, the size in locale units and the modification date —
    /// never the MIME string (REQ-A11Y-022) and never raw bytes (REQ-A11Y-020). The exact
    /// URI stays in the properties dialog, so it is not repeated on every cursor move.
    readonly property string itemKindText: {
        if (typeDescription.length)
            return typeDescription;
        // REQ-I18N-018: no localized type available yet is still a word, not an empty cell.
        return isDirectory || kindId === "directory" ? qsTr("Folder") : kindId === "symlink" ? qsTr(
                                                                                                   "Link") : kindId
                                                                                               === "special"
                                                                                               ? qsTr("Special file") :
                                                                                                 qsTr("File");
    }
    readonly property string accessibilityItemDescription: {
        const parts = [itemKindText];
        if (syncBadge.item?.description)
            parts.push(syncBadge.item.description);
        if (controller.icons && hicsPreferences.iconCaption === 4 && !cutPending
                && iconCaption.text !== "—")
            parts.push(iconCaption.text);
        if (ruleLabel.text.length)
            parts.push(ruleLabel.text);
        //: %1 is a localized storage amount including the unit.
        if (controller.activeDirectoryModel.sortField === 3 && allocatedBytes.length)
            parts.push(qsTr("On disk: %1").arg(Format.dataSizeText(allocatedBytes)));
        const sizeText = Format.dataSizeText(sizeBytes);
        if (!isDirectory && kindId !== "directory" && sizeText.length)
            parts.push(sizeText);
        //: %1 is a localized modification date.
        if (modifiedAvailable)
            parts.push(qsTr("modified %1").arg(Format.relativeTimeText(modifiedText)));
        if (propertySlot.visible && detailsLoader.item?.propertyValue)
            parts.push(controller.propertyHeading + " " + propertySlot.text);
        if (ownerSlot.visible && detailsLoader.item?.owner)
            //: %1 is the file owner from the optional owner column.
            parts.push(qsTr("Owner: %1").arg(detailsLoader.item.owner));
        if (targetSlot.visible && kindId === "symlink" && detailsLoader.item?.linkTarget)
            //: %1 is the displayed path from the symbolic link target column.
            parts.push(qsTr("Link target: %1").arg(targetSlot.text));
        if (cutPending)
            parts.push(qsTr("cut"));
        return parts.join(", ");
    }
    // REQ-A11Y-010: one sentence at most.
    property bool toolsReady: false
    property bool toolsOnLeft: false
    property bool suspended: false
    property bool peek: false
    readonly property bool canHover: pointer.hovered && visible && !suspended &&
                                     !controller.newFolderEditing && !controller.externalModalOpen
                                     && !controller.contextMenuShowing && !controller.switching &&
                                     !dragEntry.active && !controller.activeDirectoryModel.busy
    readonly property alias overTools: pointer.insideTools
    function marked(text) {
        const revision = controller.filterRevision;
        return controller.activeDirectoryModel?.highlightedName(text) ?? "";
    }
    function dismissHover() {
        suspended = true;
        peek = false;
        toolsReady = false;
        toolDelay.stop();
        previewDelay.stop();
    }
    onPeekChanged: {
        if (peek)
            controller.hoverPreviewOwner = row;
        else if (controller.hoverPreviewOwner === row)
            controller.hoverPreviewOwner = null;
    }
    onEntryUriChanged: dismissHover()
    onCanHoverChanged: {
        if (canHover) {
            if (!controller.icons)
                toolDelay.restart();
            if (hicsPreferences.hoverPreview && !isDirectory)
                previewDelay.restart();
        } else {
            toolDelay.stop();
            previewDelay.stop();
            toolsReady = false;
            peek = false;
        }
    }
    width: controller.icons ? controller.cellWidth - 8 : controller.detailsContentWidth
    height: controller.compactGrid ? controller.cellHeight - 2 : controller.icons ? controller.cellHeight - 8 : controller.rowHeight
    color: "transparent"
    // REQ-A11Y-009: the Name stays the bare file name; type, size and date go to the
    // Description so a move through the list is not a paragraph.
    Accessible.role: Accessible.ListItem
    Accessible.name: name
    Accessible.description: accessibilityItemDescription
    Accessible.selected: isSelected
    // Idle rows need no highlight geometry, palette dependencies or border.
    Loader {
        asynchronous: true
        anchors.fill: parent
        active: !row.disposing && (row.isSelected || pointer.hovered || row.focusedRow)
        sourceComponent: Rectangle {
            objectName: "rowFocusSurface"
            radius: Theme.radiusSmall
            color: row.isSelected ? Theme.primaryContainer : pointer.hovered
                                    ? Theme.surfaceContainer : "transparent"
            border.width: row.focusedRow && !row.controller.pointerSelection ? Theme.focusStrokeWidth : 0
            border.color: Theme.focusRingColor
        }
    }
    SelectionMark {
        selected: row.isSelected && row.controller.icons
        horizontal: row.controller.icons
    }
    Item {
        // The same gap the header uses, from the same place (REQ-VIEW-031).
        readonly property real gap: row.controller.columnGap
        readonly property bool rtl: Qt.application.layoutDirection === Qt.RightToLeft
        visible: !row.controller.icons
        anchors.fill: parent
        anchors.leftMargin: Theme.rowInset
        anchors.rightMargin: Theme.rowInset
        LayoutMirroring.enabled: false
        LayoutMirroring.childrenInherit: true
        // The icon teaches the same distinction the label states; a broken link must not
        // look like a document.
        MaterialIcon {
            id: iconSlot
            documentMime: visible && row.kindId === "file" && row.iconSymbol !== "warning" ? row.mime : ""
            filled: row.isDirectory
            visible: !selectionBox.active && !thumbnail.item?.ready
            // REQ-META-027: the icon follows the MIME type, from the same table the
            // type column uses.
            symbol: thumbnail.glyph
            anchors.verticalCenter: parent.verticalCenter
            x: parent.rtl ? parent.width - width : 0
            width: row.controller.rowIconWidth
            objectName: "folderListGlyph"
            color: thumbnail.tint
            font.pixelSize: row.controller.listGlyphSize
        }
        Item {
            id: listIconSlot
            anchors.centerIn: iconSlot
            width: row.controller.listThumbnailSize || Math.min(iconSlot.width, iconSlot.font.pixelSize)
            height: width
            visible: !selectionBox.active
        }
        // A single row TapHandler owns the gesture. Keep the indicator passive so
        // a click cannot both toggle membership and activate a single-click row.
        Loader {
            id: selectionBox
            asynchronous: true
            anchors.centerIn: iconSlot
            width: Math.max(24, iconSlot.width)
            height: Math.min(width, row.height)
            active: !row.disposing && !row.controller.icons && hicsPreferences.selectionBoxes
                    && (pointer.hovered || row.isSelected)
                    && row.controller.inlineRenameUri !== row.entryUri
            sourceComponent: Rectangle {
                objectName: "rowSelectionBox"
                radius: Theme.radiusSmall
                color: row.isSelected ? Theme.primary : Theme.surfaceContainerHigh
                border.width: row.isSelected ? 0 : 2
                border.color: Theme.onSurfaceVariant
                Accessible.role: Accessible.CheckBox
                Accessible.name: row.name
                Accessible.checked: row.isSelected
                Accessible.onPressAction: row.toggleSelection()
                MaterialIcon {
                    anchors.centerIn: parent
                    visible: row.isSelected
                    symbol: "check"
                    color: Theme.onPrimary
                    font.pixelSize: Math.min(Theme.iconStandard, parent.height)
                }
            }
        }
        // REQ-I18N-031/032: the name is cut at a grapheme-cluster boundary using the real
        // font's advance widths, so an accent or emoji is never split and `WWWW` is not
        // treated as wide as `iiii`.
        // The column slot, of the header's width. The slot spans it and lays its contents out
        // inside it, so a long name elides in its cell instead of pushing the Size
        // column, and the Cut badge never widens the Name column (REQ-VIEW-031).
        Item {
            id: nameColumn
            objectName: "rowNameSlot"
            anchors.verticalCenter: parent.verticalCenter
            x: parent.rtl ? iconSlot.x - parent.gap - width : iconSlot.x + iconSlot.width
                            + parent.gap

            width: row.controller.detailsNameWidth
            implicitHeight: nameLayout.implicitHeight
            RowLayout {
                id: nameLayout
                anchors.fill: parent
                anchors.leftMargin: row.toolsOnLeft && strip.active ? strip.width + Theme.small : 0
                anchors.rightMargin: !row.toolsOnLeft && strip.active ? strip.width + Theme.small : 0
                spacing: Theme.small
                Label {
                    id: nameLabel
                    readonly property string plainName: !visible || row.disposing ? "" :
                        Format.fileCaption(row.name, font, width, row.controller.directoryModel,
                                           row.index, row.controller.entryCount, row.entryUri, false)
                    readonly property string highlighted: visible ? row.marked(plainName) : ""
                    readonly property real measured: nameMeasure.advanceWidth
                    horizontalAlignment: Qt.application.layoutDirection === Qt.RightToLeft
                                         ? Text.AlignRight : Text.AlignLeft
                    // REQ-A11Y-012: the name is the row's own `Accessible.name`; this label
                    // is the same text drawn once more.
                    Accessible.ignored: true
                    opacity: row.controller.inlineRenameUri === row.entryUri ? 0 : row.cutPending
                                                                               ? 0.55 : 1
                    objectName: "cutVisualName"
                    text: highlighted || plainName
                    textFormat: highlighted ? Text.StyledText : Text.PlainText
                    color: Theme.mOnSurface
                    Layout.fillWidth: true
                    elide: Text.ElideMiddle
                    TextMetrics {
                        id: nameMeasure
                        font: nameLabel.font
                        text: row.name
                    }
                }
                Label {
                    objectName: "rowRuleLabel"
                    id: ruleLabel
                    visible: text.length > 0
                    text: row.ruleText()
                    color: row.isSelected ? Theme.mOnSurface : Theme.mPrimary
                    font.pixelSize: Theme.fontSmall
                    Layout.maximumWidth: Math.max(0, nameLayout.width * 0.45)
                    elide: Text.ElideRight
                    Accessible.ignored: true
                }
                // REQ-A11Y-012: the Cut badge repeats what the row's description and its
                // dimmed name already say.
                Label {
                    id: badge
                    objectName: "cutVisualBadge"
                    visible: row.cutPending
                    text: qsTr("Cut", "state")
                    textFormat: Text.PlainText
                    color: Theme.mOnSurfaceVariant
                    font.pixelSize: Theme.fontSmall
                    Accessible.ignored: true
                }
            }
        }
        // REQ-VIEW-035: a numeric column is right-aligned. A directory has no size of its
        // own, and `-1` from the model means "not reported", so both show a dash rather
        // than a misleading zero.
        Label {
            id: propertySlot
            objectName: "detailproperty"
            width: row.controller.propertyWidth
            visible: !row.controller.providerActive && width > 0
            x: parent.rtl ? nameColumn.x - parent.gap - width : nameColumn.x + nameColumn.width
                            + parent.gap
            anchors.verticalCenter: parent.verticalCenter
            font.family: Theme.fontFamily
            horizontalAlignment: row.controller.propertyNumeric ? Text.AlignRight : (parent.rtl
                                                                                     ? Text.AlignRight :
                                                                                       Text.AlignLeft)
            textFormat: Text.PlainText
            elide: Text.ElideRight
            color: Theme.mOnSurfaceVariant
            Accessible.ignored: true
            text: detailsLoader.item?.propertyValue || "…"
        }
        ProviderColumns {
            anchors.fill: parent
            columns: row.controller.providerColumns
            fieldWidth: row.controller.providerWidth
            nameWidth: row.controller.detailsNameWidth
            iconWidth: row.controller.rowIconWidth
            gap: row.controller.columnGap
            // The name role is an isolated display string. Do not split off a lone PDI.
            function suffix(display: string): string {
                const name = display.startsWith("\u2068") && display.endsWith("\u2069") ? display.slice(
                                                                                              1, -1) : display;
                const dot = name.lastIndexOf(".");
                return dot > 0 && dot < name.length - 1 ? "\u2068" + name.slice(dot + 1) + "\u2069" :
                                                          "";
            }
            values: row.controller.providerActive ? ({
                                                         size: Format.dataSizeText(row.sizeBytes),
                                                         modified: timeCell.text,
                                                         type: typeSlot.text,
                                                         extension: row.isDirectory ? "" : suffix(
                                                                                          row.name),
                                                         uri: row.entryUri
                                                     }) : ({})
        }
        Label {
            id: sizeCell
            visible: !row.controller.providerActive && width > 0
            readonly property Item preceding: propertySlot.visible ? propertySlot : nameColumn
            objectName: "fileSize"
            // REQ-A11Y-012: the size is repeated in the row description; the column itself
            // is decoration for AT, which must not read the same number twice.
            Accessible.ignored: true
            text: Format.dataSizeText(row.controller.activeDirectoryModel.sortField === 3
                                      ? row.allocatedBytes : row.sizeBytes) || "—"
            horizontalAlignment: Text.AlignRight
            anchors.verticalCenter: parent.verticalCenter
            x: parent.rtl ? preceding.x - parent.gap - width : preceding.x + preceding.width
                            + parent.gap
            width: row.controller.sizeColumnWidth
            color: Theme.mOnSurfaceVariant
            LayoutMirroring.enabled: false
            textFormat: Text.PlainText
            HoverHandler {
                id: sizeHover
            }
        }
        // REQ-I18N-014: dates follow the current locale through the same helper the
        // properties dialog uses.
        Label {
            id: timeCell
            visible: !row.controller.providerActive && width > 0
            objectName: "fileModified"
            // REQ-A11Y-012: the date is repeated in the row description.
            Accessible.ignored: true
            text: {
                const now = Format.clockSeconds;
                return row.modifiedAvailable ? Format.relativeTimeText(row.modifiedText, now)
                                               || "—" : "—";
            }
            Accessible.description: row.modifiedAvailable ? Format.exactTimeText(row.modifiedText,
                                                                                 row.modifiedNsec) :
                                                            ""
            horizontalAlignment: Text.AlignRight
            anchors.verticalCenter: parent.verticalCenter
            x: parent.rtl ? sizeCell.x - row.controller.resizeGap - width : sizeCell.x
                            + sizeCell.width + row.controller.resizeGap
            width: row.controller.modifiedColumnWidth
            elide: Text.ElideRight
            color: Theme.mOnSurfaceVariant
            LayoutMirroring.enabled: false
            textFormat: Text.PlainText
            HoverHandler {
                id: modifiedHover
            }
        }
        // Numbers and short type words never mirror (§4.6), so the column stays put.
        // The same width as the header's Type cell, so the column reads as one.
        Label {
            id: typeSlot
            visible: !row.controller.providerActive && width > 0
            objectName: "fileType"
            // REQ-A11Y-012: the type is repeated in the row description.
            Accessible.ignored: true
            // REQ-META-002: a symlink and a special file are named as what they are, not
            // folded into "File" — deleting a link does not delete its target.
            // REQ-META-119: a regular file shows its localized type description, more than
            // "File"; kinds that are not regular files keep their own names.
            text: row.linkBadge.length ?
                      //: %1 is the file type. %Ln counts hard links.
                      qsTr("%1 · %Ln links", "", Number(row.linkBadge) || 0).arg(
                          row.typeDescription.length ? row.typeDescription : qsTr("File")) :
                      row.kindId === "directory" ? qsTr("Folder") : row.kindId === "symlink" ? qsTr(
                                                                                                   "Link") : row.kindId
                                                                                               === "special"
                                                                                               ? qsTr("Special file") :
                                                                                                 row.kindId
                                                                                                 === "unknown"
                                                                                                 ? qsTr("Unknown") :
                                                                                                   row.typeDescription.length
                                                                                                   ? row.typeDescription :
                                                                                                     qsTr("File")
            textFormat: Text.PlainText
            color: Theme.mOnSurfaceVariant
            anchors.verticalCenter: parent.verticalCenter
            x: parent.rtl ? timeCell.x - parent.gap - width : timeCell.x + timeCell.width
                            + parent.gap

            width: row.controller.typeColumnWidth
            horizontalAlignment: Text.AlignRight
            LayoutMirroring.enabled: false
            elide: Text.ElideRight
        }
        Loader {
            id: detailsLoader
            readonly property Flickable viewport: row.controller.icons ? row.GridView.view : row.ListView.view
            readonly property bool pixels: row.controller.icons && hicsPreferences.iconCaption === 4
                                           && row.kindId === "file" && row.entryUri.startsWith("file:///")
                                           && (row.mime.startsWith("image/") || /[.](png|jpe?g|gif|bmp|webp)$/i.test(row.entryUri))
            asynchronous: true
            active: !row.disposing && !!viewport && row.visible
                    && (row.controller.icons ? pixels : row.controller.showOwners
                        || row.controller.showTargets || row.controller.propertyWidth > 0)
                    && row.y + row.height > viewport.contentY && row.y < viewport.contentY + viewport.height
            sourceComponent: Component {
                DetailColumns {
                    id: details
                    readonly property string requestKey: JSON.stringify([row.entryUri, row.kindId,
                                                                         row.controller.showOwners,
                                                                         row.controller.showTargets,
                                                                         row.controller.propertyId,
                                                                         row.controller.detailRevision,
                                                                         detailsLoader.pixels,
                                                                         row.sizeBytes, row.modified, row.modifiedNsec])
                    function request() {
                        if (!detailsLoader.active)
                            return;
                        const pixels = detailsLoader.pixels;
                        loadDetails(row.entryUri, !pixels && row.controller.showOwners,
                                    !pixels && row.controller.showTargets && row.kindId === "symlink",
                                    pixels ? "resolution" : row.controller.propertyId);
                    }
                    onRequestKeyChanged: Qt.callLater(request)
                    Component.onCompleted: Qt.callLater(request)
                }
            }
        }
        Label {
            id: ownerSlot
            Accessible.ignored: true
            objectName: "detailowner"
            width: row.controller.ownerWidth
            visible: !row.controller.providerActive && width > 0
            x: parent.rtl ? typeSlot.x - parent.gap - width : typeSlot.x + typeSlot.width
                            + parent.gap

            anchors.verticalCenter: parent.verticalCenter
            text: detailsLoader.item?.owner || "…"
            textFormat: Text.PlainText
            color: Theme.mOnSurfaceVariant
            elide: Text.ElideMiddle
        }
        Label {
            id: targetSlot
            readonly property Item previous: ownerSlot.visible ? ownerSlot : typeSlot
            Accessible.ignored: true
            objectName: "detailtarget"
            width: row.controller.targetWidth
            visible: !row.controller.providerActive && width > 0
            x: parent.rtl ? previous.x - parent.gap - width : previous.x + previous.width
                            + parent.gap

            anchors.verticalCenter: parent.verticalCenter
            text: row.kindId === "symlink" ? Format.displayLiteralPath(detailsLoader.item?.linkTarget
                                                                || "…") : "—"
            textFormat: Text.PlainText
            color: Theme.mOnSurfaceVariant
            elide: Text.ElideMiddle
        }
    }
    // Candidate paths are cheap to reject here. Rust validates the actual
    // runtime directory and provider before asking GVfs for emblems.
    Loader {
        parent: row.controller.icons ? gridIconSlot : listIconSlot
        active: row.kindId === "symlink" && !row.disposing && !selectionBox.active
        anchors.left: parent.left
        anchors.bottom: parent.bottom
        anchors.leftMargin: -Theme.spaceXS
        anchors.bottomMargin: row.controller.icons ? syncBadge.gridInset : -Theme.spaceXS
        width: Theme.scaled(row.controller.icons ? 18 : 14)
        height: width
        z: 3
        sourceComponent: Rectangle {
            objectName: "symbolicLinkBadge"
            radius: width / 2
            color: Theme.primaryContainer
            MaterialIcon {
                anchors.centerIn: parent
                symbol: "link"
                color: Theme.onPrimaryContainer
                font.pixelSize: parent.width
                batchGlyphs: true
            }
        }
    }
    Loader {
        id: syncBadge
        parent: row.controller.icons ? gridIconSlot : listIconSlot
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.rightMargin: -Theme.spaceXS
        readonly property real gridInset: Math.max(0, (gridIconSlot.height - gridIconSlot.width) / 2)
        anchors.bottomMargin: row.controller.icons ? gridInset
                                                   : -Theme.spaceXS
        width: Theme.scaled(row.controller.icons ? 20 : 16)
        height: width
        z: 3
        asynchronous: true
        active: !row.disposing && row.visible && row.index >= 0 && row.entryUri.startsWith("file:///")
                && row.entryUri.includes("/gvfs/") && !!thumbnail.viewport
                && row.y + row.height > thumbnail.viewport.contentY
                && row.y < thumbnail.viewport.contentY + thumbnail.viewport.height
                && row.x + row.width > thumbnail.viewport.contentX
                && row.x < thumbnail.viewport.contentX + thumbnail.viewport.width
        sourceComponent: Rectangle {
            id: badge
            objectName: "fileSyncBadge"
            readonly property string stateCode: status.syncBadge
            readonly property string description: {
                switch (stateCode) {
                case "cloud": return qsTranslate("PropertiesDialog", "Cloud only");
                case "local": return qsTranslate("PropertiesDialog", "Available locally");
                case "conflict": return qsTranslate("PropertiesDialog", "Sync conflict");
                case "error": return qsTranslate("PropertiesDialog", "Sync error");
                case "unknown": return qsTranslate("PropertiesDialog", "Sync status unknown");
                default: return "";
                }
            }
            readonly property string sourceKey: JSON.stringify([row.entryUri, row.modifiedText,
                                                                 row.modifiedNsec, row.sizeBytes])
            onSourceKeyChanged: if (settleBadge) {
                                    status.cancel();
                                    settleBadge.restart();
                                }
            Timer {
                id: settleBadge
                interval: 60
                running: true
                onTriggered: status.inspectSyncBadge(row.entryUri)
            }
            visible: !!description
            radius: width / 2
            color: Theme.surfaceContainerHigh
            Accessible.ignored: true
            PreviewModel {
                id: status
            }
            MaterialIcon {
                anchors.centerIn: parent
                font.pixelSize: parent.width - Theme.spaceXS
                symbol: badge.stateCode === "cloud" ? "cloud" : badge.stateCode === "local" ? "check_circle"
                        : badge.stateCode === "conflict" ? "warning" : badge.stateCode === "error" ? "error" : "help"
                color: badge.stateCode === "error" || badge.stateCode === "conflict" ? Theme.error
                       : badge.stateCode === "unknown" ? Theme.mOnSurfaceVariant : Theme.primary
            }
        }
    }
    // A single renderer per delegate. The list checkbox still owns the icon
    // slot while hovered or selected. Neither slot changes layout or input.
    Loader {
        id: thumbnail
        readonly property var art: row.isDirectory && row.iconSymbol !== "warning"
                                   ? row.Window.window?.folderDecorations?.[row.entryUri] : null
        readonly property string glyph: art ? ["folder", "folder_special", "folder_open"][art[1]] : row.iconSymbol
        readonly property color tint: art ? [Theme.primary, Theme.secondary, Theme.tertiary, Theme.mOnSurface][art[0]]
                                          : Theme.primary
        readonly property string sourceUri: art && art[2] ? art[2] : row.entryUri
        readonly property Flickable viewport: row.controller.icons ? row.GridView.view :
                                                                     row.ListView.view
        readonly property real iconLeft: parent?.parent ? row.x + parent.x + parent.parent.x : 0
        readonly property bool wanted: !row.disposing && row.visible && row.index >= 0 && !
                                       !viewport && ((art && !!art[2]) || (row.kindId === "file" && row.entryUri.startsWith(
                                           "file:") && /[.](png|jpe?g|gif|bmp|webp)$/i.test(
                                           row.entryUri))) && !!parent && viewport.width > 0
                                       && viewport.height > 0 && iconLeft + parent.width
                                       > viewport.contentX && iconLeft < viewport.contentX
                                       + viewport.width && row.y + row.height > viewport.contentY
                                       && row.y < viewport.contentY + viewport.height
        asynchronous: true
        // Loader can defer deletion and detach bindings during unloading.
        // Release the worker lease while the old item is still addressable.
        onWantedChanged: {
            if (!wanted && item)
                item.cancelPreview();
            active = wanted;
        }
        parent: row.controller.icons ? gridIconSlot : listIconSlot
        anchors.fill: parent
        active: false
        sourceComponent: Component {
            Item {
                id: thumbnailSlot
                objectName: "fileThumbnailSlot"
                readonly property bool ready: picture.ready
                // Reused delegates must drop old pixels even for edits at the same URI.
                readonly property string generation: JSON.stringify([thumbnail.sourceUri, row.sizeBytes,
                                                                     row.modified,
                                                                     row.modifiedNsec])
                property bool initialized: false
                function cancelPreview() {
                    settle.stop();
                    cached.cancel();
                }
                onGenerationChanged: if (initialized) {
                                         cancelPreview();
                                         settle.restart();
                                     }
                Component.onCompleted: {
                    initialized = true;
                    settle.start();
                }
                Component.onDestruction: if (cached)
                                             cached.cancel()
                PreviewModel {
                    id: cached
                    onImageStaged: row.controller.queueImage()
                    batchImages: true
                }
                Connections {
                    function onThumbnailsBatchChanged() {
                        if (cached.hasStagedImage())
                            cached.publishStagedImage();
                    }
                    target: row.controller.directoryModel
                }
                Connections {
                    function onRefreshVisibleThumbnails() {
                        if (thumbnail.wanted) {
                            settle.stop();
                            cached.refreshThumbnail(thumbnail.sourceUri);
                        }
                    }
                    target: row.controller
                }
                Timer {
                    id: settle
                    onTriggered: if (thumbnail.wanted)
                                     cached.inspectRowThumbnail(thumbnail.sourceUri,
                                                                thumbnailSlot.generation)
                    interval: 80
                }
                ThumbnailItem {
                    id: picture
                    function reveal() {
                        revealAnimation.stop();
                        opacity = ready ? 1 : 0.01;
                        if (ready && Motion.effectsEnabled)
                            revealAnimation.start();
                    }
                    onReadyChanged: reveal()
                    objectName: row.controller.icons ? "gridCachedThumbnail" : "listCachedThumbnail"
                    anchors.fill: parent
                    entryId: thumbnail.sourceUri
                    textureKey: thumbnail.wanted && cached.requestedUri === thumbnail.sourceUri
                                ? cached.imageSource : ""
                    thumbClass: Math.min(256, Math.max(1, Math.ceil(Math.max(width, height)
                                                                    * Screen.devicePixelRatio)))
                    Accessible.ignored: true
                    // A zero-opacity item is culled before it can synchronize its
                    // first texture. An empty node paints no pixels while waiting.
                    opacity: 0.01
                    NumberAnimation {
                        id: revealAnimation
                        target: picture
                        property: "opacity"
                        from: 0.01
                        to: 1
                        duration: Motion.thumbnailDuration
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Motion.thumbnailCurve
                    }
                    Connections {
                        function onReducedChanged() {
                            if (Motion.reduced)
                                picture.reveal();
                        }
                        target: Motion
                    }
                }
            }
        }
    }
    GridLayout {
        columns: row.controller.compactGrid ? 2 : 1
        visible: row.controller.icons
        anchors.fill: parent
        anchors.margins: row.controller.compactGrid ? Theme.rowGap : Theme.small
        columnSpacing: Theme.spaceS
        rowSpacing: Theme.spaceXS
        Item {
            id: gridIconSlot
            Layout.alignment: Qt.AlignHCenter
            Layout.fillHeight: true
            Layout.preferredWidth: row.controller.compactGrid ? Math.min(row.controller.gridPixels, row.height - 4) : row.controller.gridPixels
            Layout.preferredHeight: row.controller.compactGrid ? 0 : row.controller.gridPixels
            MaterialIcon {
                anchors.centerIn: parent
                symbol: thumbnail.glyph
                color: thumbnail.tint
                font.pixelSize: Math.min(row.controller.gridPixels, gridIconSlot.height)
                objectName: "thumbnailFallbackGlyph"
                documentMime: visible && row.kindId === "file" && row.iconSymbol !== "warning" ? row.mime : ""
                filled: row.isDirectory
                batchGlyphs: true
                visible: !thumbnail.item?.ready
            }
        }
        Label {
            id: captionLabel
            readonly property string plainCaption: !visible || row.disposing ? "" : Format.fileCaption(
                    row.name, font, width, row.controller.directoryModel, row.index,
                    row.controller.entryCount, row.entryUri, !row.controller.compactGrid, row.controller.tallCaption)
            readonly property string highlighted: visible ? row.marked(plainCaption) : ""
            // REQ-A11Y-012: the caption is the row's name drawn again under the icon.
            Accessible.ignored: true
            opacity: row.controller.inlineRenameUri === row.entryUri ? 0 : row.cutPending ? 0.55 : 1
            objectName: "cutVisualName"
            text: highlighted || plainCaption
            textFormat: highlighted ? Text.StyledText : Text.PlainText
            color: Theme.mOnSurface
            horizontalAlignment: row.controller.compactGrid ? Text.AlignLeft : Text.AlignHCenter
            Layout.fillWidth: true
            Layout.preferredWidth: 0
            // A clip node per caption splits otherwise compatible atlas and
            // glyph batches. Keep clipping for marked text and tight bounds.
            clip: highlighted.length > 0 || contentWidth + font.pixelSize > width || contentHeight
                  > height
        }
        Label {
            objectName: "cutVisualBadge"
            id: iconCaption
            visible: !row.controller.compactGrid
            Accessible.ignored: true
            Layout.minimumWidth: 0
            Layout.preferredWidth: 0
            Layout.minimumHeight: Math.ceil(Theme.fontBodyLarge * 1.4)
            textFormat: Text.PlainText
            elide: Text.ElideRight
            maximumLineCount: 1
            text: {
                if (row.cutPending)
                    return qsTr("Cut", "state");
                switch (hicsPreferences.iconCaption) {
                case 1:
                    return row.sizeBytes.length ? Format.dataSizeText(row.sizeBytes) : "—";
                case 2:
                    return timeCell.text;
                case 3:
                    return row.itemKindText;
                case 4:
                    return detailsLoader.pixels && detailsLoader.item?.propertyValue || "—";
                case 5:
                    return "";
                default:
                    return row.isDirectory ? qsTr("Folder") : qsTr("File");
                }
            }
            color: Theme.mOnSurfaceVariant
            horizontalAlignment: Text.AlignHCenter
            Layout.fillWidth: true
        }
    }
    // One popup per delegate. Size and date take priority over the name hint.
    MetadataTip {
        readonly property bool showSize: sizeCell.visible && sizeHover.hovered
                                         && row.sizeBytes.length > 0
        readonly property bool showTime: timeCell.visible && modifiedHover.hovered
                                         && row.modifiedAvailable
        objectName: "entryMetadataTip"
        avoid: row
        parent: showSize ? sizeCell : showTime ? timeCell : row
        delay: 600
        visible: row.canHover && !row.peek && !row.overTools && !row.controller.newFolderEditing &&
                 !row.controller.externalModalOpen && !row.controller.contextMenuVisible && (
                     showSize || showTime || pointer.hovered)
        text: {
            if (showSize) {
                const exact = Format.exactBytesText(row.sizeBytes);
                if (!exact.length)
                    return "";
                const allocated = row.allocatedBytes.length && row.allocatedBytes !== row.sizeBytes;
                if (Format.usesExactSizes()) {
                    const size = Format.dataSizeText(row.sizeBytes);
                    if (!allocated)
                        return size;
                    //: %1 is logical size, %2 is disk usage. Both already include their units.
                    return qsTr("%1 · on disk: %2").arg(size).arg(Format.dataSizeText(
                                                                      row.allocatedBytes));
                }
                if (allocated) {
                    //: %1 and %2 are logical size and bytes, %3 and %4 allocated size and bytes.
                    return qsTr("%1 (%2 bytes) · on disk: %3 (%4 bytes)").arg(Format.dataSizeText(
                                                                                  row.sizeBytes)).arg(
                                exact).arg(Format.dataSizeText(row.allocatedBytes)).arg(
                                Format.exactBytesText(row.allocatedBytes));
                }
                //: %1 is the human-readable size, %2 the exact byte count.
                return qsTr("%1 (%2 bytes)").arg(Format.dataSizeText(row.sizeBytes)).arg(exact);
            }
            if (showTime)
                return Format.exactTimeText(row.modifiedText, row.modifiedNsec);
            //: %1 displays raw filename bytes.
            if (row.nameHex.length)
                return qsTr("Not valid UTF-8. Bytes: %1").arg(row.nameHex);
            if (!row.name.includes("\\"))
                return Format.displayName(row.name) + "\n" + row.accessibilityItemDescription;
            //: %1 is a displayed file or folder name.
            return qsTr(
                        "An unusual name is shown without control characters. Exact bytes are available in the URI and properties: %1").arg(
                        Format.displayPath(row.entryUri));
        }
    }
    Connections {
        function onHoverEpochChanged() {
            row.dismissHover();
        }
        target: row.controller
    }
    HoverHandler {
        id: pointer
        readonly property bool insideTools: hovered && strip.status === Loader.Ready
                                            && point.position.x >= strip.x && point.position.x
                                            < strip.x + strip.width
        property point previous: Qt.point(-1, -1)
        onHoveredChanged: if (hovered)
                              row.suspended = false
        onPointChanged: {
            if (!hovered || (point.position.x === previous.x && point.position.y === previous.y))
                return;
            previous = point.position;
            row.suspended = false;
            if (row.canHover && !row.toolsReady && !row.controller.icons)
                toolDelay.restart();
        }
    }
    Timer {
        id: toolDelay
        onTriggered: {
            if (!row.canHover || row.controller.icons)
                return;
            // A stationary pointer must never acquire a newly revealed action.
            row.toolsOnLeft = Qt.application.layoutDirection === Qt.RightToLeft;
            const px = pointer.point.position.x;
            if (px < strip.x - Theme.small || px > strip.x + strip.width + Theme.small)
                row.toolsReady = true;
        }
        interval: 320
    }
    Timer {
        id: previewDelay
        onTriggered: if (row.canHover && !row.overTools && hicsPreferences.hoverPreview)
                         row.peek = true
        interval: 800
    }
    Loader {
        id: strip
        readonly property real edge: Math.min(row.height, Theme.touchTargetSize,
                                                Math.floor((nameColumn.width - Theme.scaled(48)
                                                            - Theme.small) / (row.isDirectory ? 2 : 3)))
        readonly property real trailingX: Theme.rowInset + nameColumn.x
                                          + (row.toolsOnLeft ? 0 : nameColumn.width - width)
        asynchronous: true
        active: edge >= 24 && !row.disposing && row.toolsReady && !row.controller.icons && row.width > width
                + Theme.touchTargetSize
        width: Math.max(0, edge) * (row.isDirectory ? 2 : 3)
        height: Math.max(0, edge)
        anchors.verticalCenter: parent.verticalCenter
        x: trailingX
        sourceComponent: Rectangle {
            objectName: "hoverStrip"
            color: row.isSelected ? Theme.primaryContainer : Theme.surfaceContainerHigh
            radius: Theme.radiusMedium
            Row {
                anchors.fill: parent
                ToolbarButton {
                    onClicked: row.controller.treePropertiesRequested(row.entryUri, row.name)
                    objectName: "hoverProperties"
                    compact: true
                    focusPolicy: Qt.NoFocus
                    width: strip.edge
                    height: strip.edge
                    symbol: "info"
                    text: qsTranslate("FileView", "Properties")
                    toolTipText: text + "  Alt+Enter"
                }
                ToolbarButton {
                    onClicked: row.controller.treeOpenWithRequested(row.entryUri, row.name)
                    objectName: "hoverOpenWith"
                    compact: true
                    visible: !row.isDirectory
                    focusPolicy: Qt.NoFocus
                    width: strip.edge
                    height: strip.edge
                    symbol: "open_in_new"
                    text: qsTranslate("FileView", "Open with…")
                    toolTipText: text + "  Ctrl+Shift+O"
                }
                ToolbarButton {
                    onClicked: row.controller.hoverMenu(row.entryUri, row.name, row.isDirectory,
                                                        mapToItem(row.controller, 0, height))
                    objectName: "hoverMore"
                    compact: true
                    focusPolicy: Qt.NoFocus
                    width: strip.edge
                    height: strip.edge
                    symbol: "more_horiz"
                    text: qsTr("More actions")
                    toolTipText: text + "  Shift+F10"
                }
            }
        }
    }
    Loader {
        asynchronous: true
        active: !row.disposing && row.peek && !row.overTools && hicsPreferences.hoverPreview
        sourceComponent: Item {
            function showPreview() {
                cached.inspectCached(row.entryUri);
                previewTip.open();
            }
            Component.onCompleted: Qt.callLater(showPreview)
            Component.onDestruction: if (cached)
                                         cached.cancel()
            PreviewModel {
                id: cached
            }
            Popup {
                id: previewTip
                onClosed: row.peek = false
                objectName: "cachedHoverPreview"
                parent: row
                popupType: Popup.Item
                focus: false
                width: Math.min(320, row.Window.window.width - 2 * Theme.medium)
                height: Math.min(320, row.Window.window.height - 2 * Theme.medium)
                margins: Theme.medium
                x: Math.max(0, Math.min(pointer.point.position.x, row.width - width))
                y: row.mapToItem(null, 0, 0).y >= height + Theme.medium ? -height - Theme.small :
                                                                          row.height + Theme.small
                background: Rectangle {
                    radius: Theme.radiusLarge
                    color: Theme.surfaceContainerHigh
                    border.color: Theme.outline
                }
                contentItem: Item {
                    Image {
                        id: raster
                        anchors.fill: parent
                        source: cached.imageSource
                        asynchronous: true
                        cache: false
                        fillMode: Image.PreserveAspectFit
                    }
                    Label {
                        visible: !cached.busy && raster.status !== Image.Ready
                        anchors.centerIn: parent
                        width: parent.width - Theme.medium
                        horizontalAlignment: Text.AlignHCenter
                        wrapMode: Text.Wrap
                        text: qsTr("No cached preview")
                        color: Theme.mOnSurface
                        font.family: Theme.fontFamily
                    }
                }
            }
        }
    }

    function hitsSelectionBox(position) {
        const point = selectionBox.mapFromItem(row, position.x, position.y);
        return selectionBox.active && selectionBox.contains(point);
    }
    function toggleSelection() {
        // A checkbox action breaks the sequence of plain name clicks.
        row.controller.lastPlainClick = "";
        row.controller.cancelPendingOpen();
        row.controller.clearTypeAhead();
        row.controller.forceActiveFocus();
        row.controller.currentIndex = row.index;
        row.controller.directoryModel.selectRow(row.index, row.controller.selectionModifiers(
                                                    Qt.ControlModifier));
    }
    function bandSpace(pos) {
        if (controller.icons || overTools || !nameLabel.visible)
            return false;
        const local = nameLabel.mapFromItem(row, pos.x, pos.y);
        const edge = Math.min(nameLabel.width, nameLabel.paintedWidth + Theme.small);
        return local.x >= 0 && local.x < nameLabel.width &&
               (nameLabel.horizontalAlignment === Text.AlignRight
                ? local.x < nameLabel.width - edge : local.x > edge);
    }
    DragHandler {
        id: dragEntry
        property string pressedUri: ""
        onGrabChanged: (transition, point) => {
            if (transition === PointerDevice.GrabPassive)
                pressedUri = row.bandSpace(point.position) ? "" : row.entryUri;
        }
        onActiveChanged: {
            if (active && pressedUri === row.entryUri)
                row.controller.startFileDrag(pressedUri, row.index, row.isSelected);
        }
        target: null
        acceptedButtons: Qt.LeftButton
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
        dragThreshold: Qt.styleHints.startDragDistance
        enabled: !row.overTools && !row.controller.newFolderEditing &&
                 !row.controller.externalModalOpen && !row.controller.contextMenuShowing
    }
    TapHandler {
        onPressedChanged: if (pressed) {
                              row.dismissHover();
                              row.controller.cancelPendingOpen();
                          }
        onTapped: {
            if (point.modifiers & (Qt.AltModifier | Qt.MetaModifier))
                return;
            row.controller.pointerSelection = true;
            if (row.hitsSelectionBox(point.position)) {
                row.toggleSelection();
                return;
            }
            row.controller.clearTypeAhead();
            row.controller.forceActiveFocus();
            if (!row.bandSpace(point.position) && row.controller.slowRename(row.index, row.isSelected, point.modifiers))
                return;
            row.controller.currentIndex = row.index;
            row.controller.directoryModel.selectRow(row.index, row.controller.selectionModifiers(
                                                        point.modifiers));
            // REQ-SEL-002: with `view.single_click_open` off, a single click selects and
            // stops here — opening stays on the double click below or on a key. REQ-SEL-003:
            // with it on, the selection has just happened and the opening waits out the
            // double-click interval, where any of the spec's cancelling events stops it.
            // A modified click builds a set, so it never opens.
            if (point.modifiers & (Qt.ControlModifier | Qt.ShiftModifier))
                row.controller.cancelPendingOpen();
            else
                row.controller.clickOpen(row.index);
        }
        onDoubleTapped: {
            if (row.hitsSelectionBox(point.position))
                return;
            // The single click already armed this row; a double click supersedes it with
            // one opening, so the interval cannot open it a second time (REQ-SEL-006).
            row.controller.cancelPendingOpen();
            if (!(point.modifiers & (Qt.ControlModifier | Qt.ShiftModifier | Qt.AltModifier
                                     | Qt.MetaModifier)))
                row.controller.activate(row.index);
        }
        enabled: !row.overTools && !row.controller.newFolderEditing &&
                 !row.controller.externalModalOpen && !row.controller.contextMenuShowing
    }
    TapHandler {
        onTapped: {
            row.dismissHover();
            row.controller.newTabUriRequested(row.entryUri, row.isDirectory);
        }
        enabled: !row.overTools && !row.controller.newFolderEditing &&
                 !row.controller.externalModalOpen && !row.controller.contextMenuShowing
        acceptedButtons: Qt.MiddleButton
    }
    TapHandler {
        onPressedChanged: if (pressed) {
                              row.dismissHover();
                              row.controller.cancelPendingOpen();
                          }
        onTapped: {
            if (point.modifiers & (Qt.AltModifier | Qt.MetaModifier))
                return;
            const position = row.mapToItem(row.controller, point.position.x, point.position.y);
            row.controller.showContext(row.index, row.isSelected, position.x, position.y);
        }
        enabled: !row.overTools && !row.controller.newFolderEditing &&
                 !row.controller.externalModalOpen && !row.controller.contextMenuShowing
        acceptedButtons: Qt.RightButton
    }
}
