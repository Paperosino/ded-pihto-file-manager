pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls
import Hics.Files 1.0
import Hics.Native

Dialog {
    id: dialog
    font.pixelSize: Theme.fontNormal
    readonly property bool compactTable: !duplicateMode && (width < Theme.scaled(620) || height < Theme.scaled(410))
    required property bool canUpdate
    property bool planning: false
    property var choices: []
    property var pending: null
    readonly property var summary: planning && comparison.phase === 2
        ? JSON.parse(comparison.updateSummary(JSON.stringify(choices))) : null
    property bool duplicateMode: false
    signal trashPrepared(string sources)
    property int reviewSet: 0
    property int savedOffset: 0
    property bool keepNewest: true
    function review(group, newest) {
        savedOffset = offset;
        keepNewest = newest;
        offset = 0;
        reviewSet = group;
        results.forceActiveFocus();
    }
    property var collapsedSets: []
    readonly property var visibleRows: {
        if (!duplicateMode || reviewSet)
            return pageData.rows;
        const rows = [];
        let previous = 0;
        for (const item of pageData.rows) {
            if (item.set !== previous) {
                rows.push({ header: true, preview: item.preview, set: item.set, paths: item.paths,
                            copies: item.copies, saving: item.saving });
                previous = item.set;
            }
            if (!collapsedSets.includes(item.set))
                rows.push(item);
        }
        return rows;
    }
    function toggleGroup(group, index) {
        collapsedSets = collapsedSets.includes(group)
            ? collapsedSets.filter(value => value !== group) : collapsedSets.concat([group]);
        results.currentIndex = index;
        results.forceActiveFocus();
    }
    property string first: ""
    property string second: ""
    property int filterIndex: 0
    function changePage(delta: int): void {
        const next = offset + delta;
        if (next < 0 || next >= (pageData?.total ?? 0))
            return;
        offset = next;
        results.currentIndex = results.count ? 0 : -1;
        results.positionViewAtBeginning();
        results.forceActiveFocus();
    }
    Shortcut {
        sequence: "Alt+PgUp"
        enabled: dialog.activeFocus && dialog.offset > 0
        onActivated: dialog.changePage(-100)
    }
    Shortcut {
        sequence: "Alt+PgDown"
        enabled: dialog.activeFocus && dialog.offset + 100 < (dialog.pageData?.total ?? 0)
        onActivated: dialog.changePage(100)
    }
    property int offset: 0
    readonly property var pageData: comparison.phase === 2 ? JSON.parse(
        comparison.page(reviewSet ? -reviewSet : filterIndex, offset)) : ({ total: 0, rows: [] })
    readonly property var labels: ({
        left: qsTr("Only on left"), right: qsTr("Only on right"),
        unknown: qsTr("Not checked"), type: qsTr("Different types"),
        size: qsTr("Different sizes"), time: qsTr("Different times"),
        bytes: qsTr("Different contents"), equal: qsTr("Same contents"),
        metadata: qsTr("Same metadata")
    })
    readonly property real tableWidth: Math.max(0, results.width - Theme.spaceL)
    readonly property real middleWidth: Math.round(Math.min(Theme.scaled(260), tableWidth * 0.38))
    readonly property real sideWidth: Math.floor((tableWidth - middleWidth) / 2)
    component Cell: Label {
        width: dialog.sideWidth
        padding: dialog.compactTable ? Theme.spaceXS : Theme.spaceS
        textFormat: Text.PlainText
        color: Theme.onSurface
        verticalAlignment: Text.AlignVCenter
        elide: Text.ElideMiddle
        FullTextHint {}
    }
    signal prepared(var requests)
    function showDuplicates(root) {
        planning = false;
        collapsedSets = [];
        duplicateMode = true;
        first = root;
        second = "";
        filterIndex = 0;
        offset = 0;
        open();
        comparison.duplicates(root);
    }
    function showPair(a, b) {
        duplicateMode = false;
        first = a;
        second = b;
        filterIndex = 0;
        open();
        start(false);
    }
    function start(bytes) {
        choices = [];
        planning = false;
        offset = 0;
        comparison.compare(first, second, bytes);
    }
    onClosed: {
        comparison.cancel();
        reviewSet = 0;
        if (pending) {
            const requests = pending;
            pending = null;
            prepared(requests);
        }
        planning = false;
        choices = [];
    }
    onPageDataChanged: results.positionViewAtBeginning()
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(820), (parent?.width || 0) - Theme.spaceL)
    height: Math.min(reviewSet && pageData.total <= 5 && comparison.phase === 2
                     ? Theme.scaled(250 + pageData.total * 48) : Theme.scaled(620), (parent?.height || 0) - Theme.spaceL)
    padding: compactTable ? Theme.spaceS : Theme.spaceL
    modal: true
    focus: true
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusLarge
        border.color: Theme.outline
        border.width: 1
    }
    contentItem: ColumnLayout {
        spacing: dialog.compactTable ? 0 : Theme.spaceXS
        Label {
            Layout.fillWidth: true
            color: Theme.onSurface
            text: dialog.duplicateMode ? qsTr("Exact duplicates") : qsTr("Compare folders")
            font.pixelSize: Theme.fontLarge
            font.bold: true
        }
        Label {
            Layout.fillWidth: true
            visible: dialog.duplicateMode
            text: Format.displayPath(dialog.first)
            textFormat: Text.PlainText
            color: Theme.onSurface
            elide: Text.ElideMiddle
            FullTextHint {}
        }
        Label {
            Layout.fillWidth: true
            objectName: "duplicateSummary"
            visible: dialog.duplicateMode && comparison.phase === 2
            color: Theme.onSurface
            text: dialog.reviewSet ? (dialog.keepNewest ? qsTr("Keep newest · Review files before moving to Trash") : qsTr("Keep oldest · Review files before moving to Trash"))
            //: %1 is the number of duplicate groups, %2 is logical size, %3 is the number of unchecked entries.
                : visible ? qsTr("Groups: %1 · Potential logical savings: %2 · Not checked: %3").arg(
                        dialog.pageData.sets).arg(Format.dataSizeText(dialog.pageData.savings)).arg(
                        dialog.pageData.skipped) : ""
            wrapMode: Text.Wrap
            Accessible.role: Accessible.StaticText
        }
        Flow {
            Layout.fillWidth: true
            visible: !dialog.duplicateMode
            Repeater {
                model: [qsTr("All"), dialog.labels.left, dialog.labels.right,
                        qsTr("Different"), dialog.labels.unknown]
                delegate: ToolbarButton {
                    required property int index
                    required property string modelData
                    onClicked: {
                        dialog.offset = 0;
                        dialog.filterIndex = index;
                    }
                    objectName: "comparisonFilter" + index
                    compact: dialog.compactTable
                    symbol: compact ? ["list", "arrow_back", "arrow_forward", "compare_arrows", "warning"][index] : ""
                    text: modelData
                    checked: dialog.filterIndex === index
                }
            }
        }
        Label {
            Layout.fillWidth: true
            color: comparison.phase === 3 ? Theme.error : Theme.onSurface
            text: dialog.reviewSet && comparison.phase === 6 ? qsTr("Cannot verify duplicates. Run the search again.")
                : dialog.reviewSet && comparison.phase === 4 ? qsTr("Rechecking duplicate files…")
                : comparison.phase === 4 ? qsTr("Checking both folders…")
                : comparison.phase === 6 ? qsTr("Cannot confirm this plan. Compare again and review conflicts.")
                : comparison.phase === 1 ? qsTr("Comparing…")
                : comparison.phase === 3 ? qsTr("Cannot compare these folders. Use local paths within the scan limit.")
                : comparison.phase === 0 ? qsTr("Comparison cancelled")
                : dialog.pageData.total === 0 ? qsTr("No matches")
                : (dialog.offset + 1) + "–" + (dialog.offset + dialog.pageData.rows.length)
                  + " / " + dialog.pageData.total
            wrapMode: Text.Wrap
            Accessible.role: Accessible.StaticText
        }
        Label {
            Layout.fillWidth: true
            objectName: "updateSummary"
            visible: !!dialog.summary
            color: dialog.summary?.blocked ? Theme.error : Theme.onSurface
            text: !dialog.summary ? "" : dialog.summary.blocked
                ? qsTr("Update unavailable. Check for unreadable entries or overlapping folders.")
                //: %1 counts missing entries, %2 counts selected updates, %3 is their combined logical volume.
                : qsTr("Left to right · Add %1 · Update %2 · %3").arg(dialog.summary.missing)
                    .arg(dialog.summary.updates).arg(Format.dataSizeText(dialog.summary.bytes))
            wrapMode: Text.Wrap
        }
        Label {
            Layout.fillWidth: true
            visible: !!dialog.summary && !dialog.summary.blocked
            color: Theme.onSurface
            //: %1 counts unselected changes and incompatible objects.
            text: qsTr("Excluded: %1 · No deletions. Select changed files below.").arg(dialog.summary?.excluded ?? 0)
            wrapMode: Text.Wrap
        }
        Row {
            // Left and right denote physical columns, including in an RTL window.
            LayoutMirroring.enabled: false
            objectName: "comparisonHeader"
            visible: !dialog.duplicateMode
            Layout.fillWidth: true
            Cell {
                objectName: "comparisonLeftRoot"
                //: %1 is the path of the left folder being compared.
                text: qsTr("Left · %1").arg(Format.displayPath(dialog.first))
                font.bold: true
            }
            Cell {
                width: dialog.middleWidth
                horizontalAlignment: Text.AlignHCenter
                text: qsTr("Comparison result")
                font.bold: true
            }
            Cell {
                objectName: "comparisonRightRoot"
                //: %1 is the path of the right folder being compared.
                text: qsTr("Right · %1").arg(Format.displayPath(dialog.second))
                font.bold: true
            }
        }
        ReviewList {
            id: results
            Layout.fillHeight: true
            Layout.fillWidth: true
            objectName: "comparisonResults"
            clip: true
            model: dialog.visibleRows
            Keys.onReturnPressed: event => {
                const row = dialog.visibleRows[currentIndex];
                event.accepted = !!row?.header;
                if (event.accepted)
                    dialog.toggleGroup(row.set, currentIndex);
            }
            activeFocusOnTab: true
            ScrollBar.vertical: ScrollBar {}
            delegate: Rectangle {
                id: entryRow
                required property var modelData
                required property int index
                readonly property string stateCode: modelData.state || ""
                readonly property bool single: !!modelData.set
                readonly property bool current: results.activeFocus && ListView.isCurrentItem
                objectName: "comparisonRow" + index
                color: current ? Theme.primaryContainer : heading ? Theme.surfaceContainer :
                       single ? "transparent" : index % 2 ? Theme.surfaceContainer : "transparent"
                readonly property string decision: !single || heading || !dialog.reviewSet ? ""
                    : modelData[dialog.keepNewest ? "newest" : "oldest"] ? "keep" : "trash"
                radius: Theme.radiusSmall
                readonly property bool heading: !!modelData.header
                readonly property string detail: heading ? "" : dialog.reviewSet ?
                        (decision === "keep"
                         ? (modelData.linked ? qsTr("Keep hard link") : qsTr("Keep"))
                         : (modelData.linked ? qsTr("Move hard link to Trash") : qsTr("Move to Trash")))
                    : !single ? dialog.labels[modelData.state]
                    //: %1 is the logical size of one file.
                    : modelData.linked ? qsTr("Hard link · %1").arg(Format.dataSizeText(modelData.size))
                    : Format.dataSizeText(modelData.size)
                width: dialog.tableWidth
                height: heading ? groupButton.implicitHeight + actions.height + Theme.spaceS :
                        Math.max(Theme.scaled(40), badge.implicitHeight + (decision ? Theme.spaceS : 0), leftName.implicitHeight,
                                 updateChoice.visible ? updateChoice.implicitHeight : 0)
                Accessible.role: Accessible.ListItem
                Accessible.name: heading ? groupButton.text : modelData.path + " " + detail
                ToolbarButton {
                    id: groupButton
                    x: groupArt.x + groupArt.width + Theme.spaceS
                    width: Math.max(0, parent.width - x)
                    visible: entryRow.heading
                    objectName: visible ? "duplicateGroup" + entryRow.modelData.set : ""
                    readonly property bool folded: dialog.collapsedSets.includes(entryRow.modelData.set)
                    symbol: folded ? "chevron_right" : "expand_more"
                    //: %1 is group number, %2 path count, %3 distinct inode count, %4 potential logical savings.
                    text: !entryRow.heading ? "" : qsTr("Group %1 · Names: %2 · Copies: %3 · Save up to %4")
                        .arg(entryRow.modelData.set).arg(entryRow.modelData.paths)
                        .arg(entryRow.modelData.copies).arg(Format.dataSizeText(entryRow.modelData.saving))
                    onClicked: dialog.toggleGroup(entryRow.modelData.set, entryRow.index)
                }
                Loader {
                    id: groupArt
                    active: entryRow.heading && dialog.visible && entryRow.y < results.contentY + results.height
                            && entryRow.y + height > results.contentY
                    x: Theme.spaceS
                    y: Theme.spaceXS
                    width: groupButton.height - 2 * Theme.spaceXS
                    height: width
                    sourceComponent: Item {
                        readonly property string sourceUri: entryRow.modelData.preview || ""
                        Component.onCompleted: Qt.callLater(loadPreview)
                        function loadPreview() {
                            if (groupArt.active && sourceUri.startsWith("file:"))
                                preview.inspectRowThumbnail(sourceUri, JSON.stringify([sourceUri, entryRow.modelData.set]));
                        }
                        Component.onDestruction: if (preview)
                                                     preview.cancel()
                        PreviewModel {
                            id: preview
                        }
                        MaterialIcon {
                            anchors.centerIn: parent
                            visible: !picture.ready
                            symbol: "content_copy"
                            color: Theme.onSurfaceVariant
                            Accessible.ignored: true
                        }
                        ThumbnailItem {
                            id: picture
                            objectName: "duplicateThumbnail" + entryRow.modelData.set
                            anchors.fill: parent
                            entryId: parent.sourceUri
                            textureKey: preview.requestedUri === entryId ? preview.imageSource : ""
                            thumbClass: Math.min(256, Math.max(1, Math.ceil(width * Screen.devicePixelRatio)))
                            Accessible.ignored: true
                        }
                    }
                }
                Loader {
                    id: actions
                    x: Theme.spaceS
                    y: groupButton.height
                    width: parent.width - 2 * x
                    active: entryRow.heading && !groupButton.folded
                    height: item?.implicitHeight ?? 0
                    sourceComponent: Flow {
                        ToolbarButton {
                            objectName: "keepNewest" + entryRow.modelData.set
                            text: qsTr("Keep newest")
                            onClicked: dialog.review(entryRow.modelData.set, true)
                        }
                        ToolbarButton {
                            objectName: "keepOldest" + entryRow.modelData.set
                            text: qsTr("Keep oldest")
                            onClicked: dialog.review(entryRow.modelData.set, false)
                        }
                    }
                }
                ToolbarButton {
                    id: updateChoice
                    anchors.verticalCenter: parent.verticalCenter
                    readonly property var entry: parent.modelData
                    onClicked: {
                        const id = entry.choice;
                        dialog.choices = checked ? dialog.choices.filter(n => n !== id) : dialog.choices.concat([id]);
                    }
                    objectName: "chooseUpdate" + entry.choice
                    visible: dialog.planning && entry.choice != null
                    checked: dialog.choices.includes(entry.choice)
                    symbol: checked ? "check_box" : "check_box_outline_blank"
                    //: %1 is the relative path of a file in the left folder.
                    toolTipText: qsTr("Update %1").arg(entry.path)
                    Accessible.name: toolTipText
                }
                Cell {
                    id: leftName
                    visible: !entryRow.heading
                    objectName: "comparisonLeftName"
                    x: updateChoice.visible ? updateChoice.width : 0
                    width: Math.max(0, (entryRow.single ? badge.x : dialog.sideWidth) - x)
                    height: parent.height
                    text: entryRow.heading ? "" : entryRow.stateCode === "right" ? "—" : Format.displayLiteralPath(entryRow.modelData.path)
                    font.bold: entryRow.current
                    color: entryRow.current ? Theme.onPrimaryContainer : Theme.onSurface
                }
                Cell {
                    id: badge
                    visible: !entryRow.heading
                    objectName: "comparisonState"
                    width: entryRow.single ? Math.min(implicitWidth, parent.width * 0.48) : dialog.middleWidth
                    x: entryRow.single ? parent.width - width - Theme.spaceS : dialog.sideWidth
                    anchors.verticalCenter: parent.verticalCenter
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.Wrap
                    elide: Text.ElideNone
                    text: entryRow.stateCode === "left" ? entryRow.detail + "  →" :
                          entryRow.stateCode === "right" ? "←  " + entryRow.detail : entryRow.detail
                    readonly property bool uncertain: entryRow.stateCode === "unknown"
                    readonly property bool neutral: entryRow.single || entryRow.stateCode === "metadata"
                    readonly property bool same: entryRow.stateCode === "equal"
                    color: entryRow.decision ? (entryRow.decision === "keep" ? Theme.onSecondaryContainer : Theme.onErrorContainer)
                           : entryRow.single && entryRow.current ? Theme.onPrimaryContainer
                           : uncertain ? Theme.onErrorContainer : neutral ? Theme.onSurfaceVariant :
                           same ? Theme.onPrimaryContainer : Theme.onTertiaryContainer
                    background: Rectangle {
                        radius: Theme.radiusSmall
                        color: entryRow.decision ? (entryRow.decision === "keep" ? Theme.secondaryContainer : Theme.errorContainer)
                               : entryRow.single ? "transparent"
                               : badge.uncertain ? Theme.errorContainer : badge.neutral ? Theme.surfaceContainerHigh :
                               badge.same ? Theme.primaryContainer : Theme.tertiaryContainer
                    }
                }
                Cell {
                    objectName: "comparisonRightName"
                    visible: !entryRow.single
                    x: dialog.sideWidth + dialog.middleWidth
                    height: parent.height
                    text: entryRow.stateCode === "left" ? "—" : Format.displayLiteralPath(entryRow.modelData.path)
                    font.bold: entryRow.current
                    color: entryRow.current ? Theme.onPrimaryContainer : Theme.onSurface
                }
            }
        }
        Rectangle {
            Layout.fillWidth: true
            implicitHeight: 1
            color: Theme.outline
            visible: dialog.duplicateMode
        }
        Flow {
            Layout.fillWidth: true
            ToolbarButton {
                onClicked: dialog.changePage(-100)
                toolTipText: text + "  Alt+PgUp"
                compact: dialog.compactTable
                symbol: compact ? "chevron_left" : ""
                visible: dialog.offset > 0
                text: qsTr("Previous")
            }
            ToolbarButton {
                onClicked: dialog.changePage(100)
                toolTipText: text + "  Alt+PgDown"
                compact: dialog.compactTable
                symbol: compact ? "chevron_right" : ""
                visible: dialog.offset + 100 < dialog.pageData.total
                text: qsTr("Next")
            }
            ToolbarButton {
                objectName: "backToGroups"
                visible: dialog.reviewSet > 0 && comparison.phase === 2
                text: qsTr("Back to groups")
                onClicked: {
                    dialog.reviewSet = 0;
                    dialog.offset = dialog.savedOffset;
                }
            }
            ToolbarButton {
                objectName: "confirmDuplicateTrash"
                visible: dialog.reviewSet > 0 && comparison.phase === 2
                enabled: dialog.canUpdate
                text: qsTr("Move marked files to Trash")
                onClicked: comparison.prepareDuplicates(dialog.reviewSet, dialog.keepNewest)
            }
            ToolbarButton {
                onClicked: dialog.start(true)
                objectName: "compareBytes"
                compact: dialog.compactTable
                symbol: compact ? "compare_arrows" : ""
                highlighted: enabled && !dialog.planning
                visible: !dialog.duplicateMode
                enabled: comparison.phase !== 1 && comparison.phase !== 4
                text: qsTr("Compare contents")
            }
            ToolbarButton {
                onClicked: {
                    if (dialog.planning)
                        comparison.prepareUpdate(JSON.stringify(dialog.choices));
                    else {
                        dialog.filterIndex = 0;
                        dialog.offset = 0;
                        dialog.planning = true;
                    }
                }
                objectName: "updateRight"
                compact: dialog.compactTable
                symbol: compact ? "arrow_forward" : ""
                visible: !dialog.duplicateMode && comparison.phase === 2
                enabled: dialog.canUpdate && (!dialog.planning || (dialog.summary && !dialog.summary.blocked
                         && dialog.summary.missing + dialog.summary.updates > 0))
                text: dialog.planning ? qsTr("Apply plan") : qsTr("Update right folder")
            }
            ToolbarButton {
                onClicked: comparison.cancel()
                objectName: "cancelComparison"
                compact: dialog.compactTable
                symbol: compact ? "cancel" : ""
                visible: comparison.phase === 1 || comparison.phase === 4
                text: qsTr("Cancel")
            }
            ToolbarButton {
                onClicked: dialog.close()
                objectName: "closeComparison"
                compact: dialog.compactTable
                symbol: compact ? "close" : ""
                text: qsTr("Close")
            }
        }
    }
    FolderComparison {
        id: comparison
        onPhaseChanged: {
            if (phase === 5 && dialog.visible && dialog.reviewSet) {
                dialog.trashPrepared(updateRequests());
                dialog.close();
            } else if (phase === 5 && dialog.visible && dialog.canUpdate) {
                dialog.pending = JSON.parse(updateRequests());
                dialog.close();
            }
        }
        objectName: "folderComparison"
    }
}
