pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

Dialog {
    id: table
    required property CopyJob job
    required property bool available
    property var marked: ({})
    property var choices: ({})
    property bool review: false
    property int currentSource: -1
    property bool simple: false
    property string filterKind: ""
    required property var pair
    required property int sourceCount
    signal inspect(int index)
    readonly property var filtered: {
        if (!rows || review)
            return rows || [];
        const needle = search.text.trim().toLocaleLowerCase();
        return rows.filter(row => (!filterKind || filterKind === row.kind) &&
            (!needle || Format.displayPath(row.source).toLocaleLowerCase().includes(needle)));
    }
    readonly property var currentRow: rows?.find(row => row.index === currentSource) ?? null
    readonly property var matching: currentRow && currentRow.known && currentRow.kind !== "other"
            ? filtered.filter(row => row.known && row.kind === currentRow.kind) : []
    function focusRow(index) {
        currentSource = index;
        similar.checked = false;
        if (simple)
            inspect(index);
        else
            list.currentIndex = filtered.findIndex(row => row.index === index);
    }
    function switchMode() {
        simple = !simple;
        focusRow(filtered.some(row => row.index === currentSource) ? currentSource : filtered[0].index);
    }
    function targets() {
        if (!simple)
            return marked;
        const group = {};
        if (similar.checked) {
            for (const row of matching)
                group[row.index] = true;
        } else if (currentRow)
            group[currentSource] = true;
        return group;
    }
    readonly property var rows: job.conflictTable.length ? JSON.parse(job.conflictTable) : null
    readonly property int count: Object.keys(marked).length
    readonly property int assigned: Object.keys(choices).length
    signal applyPlan(string encoded)
    function toggle(index: int) {
        const group = Object.assign({}, marked);
        if (group[index])
            delete group[index];
        else
            group[index] = true;
        marked = group;
    }
    function selectGroup(kind: string) {
        const group = {};
        for (const row of filtered)
            if (!kind || row.kind === kind)
                group[row.index] = true;
        marked = group;
    }
    function accepts(action: string): bool {
        if (!rows || review || (simple ? !currentRow || !pair : !count))
            return false;
        const selected = targets();
        return rows.every(row => !selected[row.index] || action === "skip" ||
                          (row.known && (action === "both" ? !!row.candidate :
                          (row.kind === "folder" || (row.kind === "file" && action === "replace")))));
    }
    function assign(action: string) {
        if (!accepts(action))
            return;
        const next = Object.assign({}, choices);
        for (const key of Object.keys(targets())) {
            if (action === "skip")
                delete next[key];
            else
                next[key] = action;
        }
        choices = next;
        marked = {};
    }
    readonly property bool replacing: Object.values(choices).includes("replace")
    readonly property bool merging: Object.values(choices).includes("merge")
    function icon(action) {
        return action === "replace" ? "swap_horiz" : action === "merge" ? "folder_open"
             : action === "both" ? "file_copy" : "arrow_forward";
    }
    function escapeName(value) {
        return value.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
                    .replace(/ /g, "&nbsp;");
    }
    function changedName(before, after) {
        const a = Array.from(Format.displayName(before).slice(1, -1));
        const b = Array.from(Format.displayName(after).slice(1, -1));
        const limit = Math.min(a.length, b.length);
        let start = 0;
        let end = 0;
        while (start < limit && a[start] === b[start])
            ++start;
        while (end < limit - start && a[a.length - 1 - end] === b[b.length - 1 - end])
            ++end;
        const stop = b.length - end;
        return "\u2068" + escapeName(b.slice(0, start).join("")) + "<b><u>"
                + escapeName(b.slice(start, stop).join("")) + "</u></b>"
                + escapeName(b.slice(stop).join("")) + "\u2069";
    }
    component Decision: Rectangle {
        required property string action
        readonly property color ink: action === "replace" ? Theme.onErrorContainer
            : action === "both" ? Theme.onSuccessContainer
            : action === "merge" ? Theme.onTertiaryContainer : Theme.onSurfaceVariant
        color: action === "replace" ? Theme.errorContainer : action === "both"
            ? Theme.successContainer : action === "merge" ? Theme.tertiaryContainer : Theme.surfaceContainerHigh
        radius: Theme.radiusSmall
        implicitHeight: Math.max(Theme.fileHeight, Math.max(label.implicitHeight, glyph.implicitHeight) + Theme.itemGap)
        MaterialIcon {
            id: glyph
            anchors.left: parent.left
            anchors.leftMargin: Theme.spaceS
            anchors.verticalCenter: parent.verticalCenter
            symbol: table.icon(parent.action)
            color: parent.ink
            Accessible.ignored: true
        }
        Label {
            id: label
            anchors.left: glyph.right
            anchors.right: parent.right
            anchors.margins: Theme.spaceS
            anchors.verticalCenter: parent.verticalCenter
            text: table.describe(parent.action)
            color: parent.ink
            wrapMode: Text.Wrap
        }
    }
    function describe(action: string): string {
        if (action === "replace")
            return qsTr("Replace");
        if (action === "merge")
            return qsTr("Merge");
        if (action === "both")
            return qsTr("Keep both");
        return qsTr("Skip if occupied");
    }
    function submit() {
        if (!available || !rows || !review || count)
            return;
        const plan = {replace: [], merge: [], both: []};
        for (const row of rows) {
            const action = choices[row.index];
            if (action)
                plan[action].push(row.index);
        }
        const encoded = assigned ? JSON.stringify(plan) : "[]";
        close();
        applyPlan(encoded);
    }
    readonly property int presentation: parent?.Window.window?.windowConflictMode ?? -1
    onAvailableChanged: {
        if (!available && visible)
            close();
        else if (available && presentation === 2)
            Qt.callLater(() => { if (table.available && !table.visible) table.open(); });
    }
    onAboutToShow: {
        marked = {};
        choices = {};
        simple = false;
        currentSource = -1;
        filterKind = "";
        search.clear();
        review = false;
        job.reviewConflicts(true);
    }
    onOpened: {
        cancelButton.forceActiveFocus();
        if (presentation === 0 && filtered.length)
            switchMode();
    }
    onClosed: {
        searchPaste.invalidateScope();
        job.reviewConflicts(false);
    }
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(940), (parent?.width || 0) - Theme.spaceL)
    height: Math.min(Theme.scaled(670), (parent?.height || 0) - Theme.spaceL)
    font.pixelSize: Theme.fontNormal
    padding: Theme.spaceL
    modal: true
    focus: true
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusLarge
        border.width: 1
        border.color: Theme.outline
    }
    contentItem: ColumnLayout {
        Label {
            Layout.fillWidth: true
            color: Theme.onSurface
            font.bold: true
            text: !table.rows ? (table.job.conflictTable.length ? qsTr("Refresh the conflict list.") : qsTr("Reading conflicts…"))
                //: %1 counts conflicts and %2 counts assigned actions.
                : table.review ? qsTr("Conflicts · %1    Actions · %2").arg(table.rows.length).arg(table.assigned)
                //: %1 counts conflicts and %2 counts selected rows.
                : qsTr("Conflicts · %1    Selected · %2").arg(table.rows.length).arg(table.count)
            wrapMode: Text.Wrap
        }
        RowLayout {
            Layout.fillWidth: true
            visible: !table.review && !!table.rows
            FilenamePastePolicy {
                id: searchPaste
                target: search
                plainText: true
            }
            TextField {
                id: search
                objectName: "conflictSearch"
                Layout.fillWidth: true
                Layout.minimumWidth: Theme.scaled(60)
                visible: !table.simple
                color: Theme.onSurface
                placeholderTextColor: Theme.onSurfaceVariant
                selectionColor: Theme.primaryContainer
                selectedTextColor: Theme.onPrimaryContainer
                background: Rectangle {
                    radius: height / 2
                    color: Theme.surfaceContainerLow
                    border.width: Theme.focusStrokeWidth
                    border.color: search.activeFocus ? Theme.focusRingColor : "transparent"
                }
                placeholderText: qsTr("Find a conflict")
                Accessible.name: placeholderText
                ContextMenu.menu: TextPasteMenu {
                    editor: search
                    policy: searchPaste
                }
                onTextChanged: table.marked = {}
            }
            ToolbarButton {
                objectName: "filterConflictKind"
                visible: !table.simple
                text: !table.filterKind ? qsTr("All") : table.filterKind === "file" ? qsTr("Files") : qsTr("Folders")
                onClicked: {
                    table.marked = {};
                    table.filterKind = !table.filterKind ? "file" : table.filterKind === "file" ? "folder" : "";
                }
            }
            ToolbarButton {
                objectName: "toggleConflictMode"
                enabled: !table.count && table.filtered.length > 0 && !searchPaste.confirmationBlocked
                text: table.simple ? qsTr("Edit plan") : qsTr("One at a time")
                onClicked: table.switchMode()
            }
            Repeater {
                model: table.simple ? [-1, 1] : []
                delegate: ToolbarButton {
                    required property int modelData
                    readonly property int next: table.filtered.findIndex(row => row.index === table.currentSource) + modelData
                    enabled: next >= 0 && next < table.filtered.length
                    symbol: modelData < 0 ? "arrow_back" : "arrow_forward"
                    Accessible.name: modelData < 0 ? qsTr("Previous") : qsTr("Next")
                    onClicked: table.focusRow(table.filtered[next].index)
                }
            }
        }
        TextPasteStatus {
            policy: searchPaste
            Layout.fillWidth: true
        }
        Flickable {
            id: simpleViewport
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumHeight: 0
            visible: table.simple && !table.review
            clip: true
            contentWidth: width
            contentHeight: simpleBody.implicitHeight
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: ScrollBar {}
            ColumnLayout {
                FormFocus { viewport: simpleViewport }
                id: simpleBody
                width: simpleViewport.width - Theme.spaceM
                RowLayout {
                    Layout.fillWidth: true
                    Repeater {
                        model: table.simple && table.pair ? [table.pair.left, table.pair.right] : []
                        delegate: ColumnLayout {
                            id: side
                            Layout.alignment: Qt.AlignTop
                            required property int index
                            required property var modelData
                            Layout.fillWidth: true
                            Layout.preferredWidth: 1
                            PreviewModel {
                                id: thumb
                                function requestPreview() {
                                    if (side.modelData.kind === "file")
                                        inspectThumbnail(side.modelData.uri);
                                }
                                Component.onCompleted: Qt.callLater(requestPreview)
                                Component.onDestruction: cancel()
                            }
                            Image {
                                visible: !!source.toString()
                                source: thumb.imageSource
                                Layout.preferredHeight: Theme.scaled(56)
                                Layout.preferredWidth: Theme.scaled(56)
                                cache: false
                                asynchronous: true
                                fillMode: Image.PreserveAspectFit
                            }
                            Label {
                                text: side.index ? qsTranslate("CopyDialog", "Existing item") : qsTranslate("CopyDialog", "Source")
                                color: Theme.onSurface
                                font.bold: true
                            }
                            Label {
                                Layout.fillWidth: true
                                textFormat: Text.PlainText
                                maximumLineCount: 2
                                elide: Text.ElideMiddle
                                FullTextHint {}
                                wrapMode: Text.WrapAnywhere
                                text: Format.displayPath(side.modelData.uri)
                                color: Theme.onSurface
                            }
                            Label {
                                Layout.fillWidth: true
                                text: Format.dataSizeText(side.modelData.size || "") + " · " +
                                    (side.modelData.seconds ? Format.exactTimeText(side.modelData.seconds, side.modelData.nanos) : "—")
                                wrapMode: Text.Wrap
                                color: Theme.onSurfaceVariant
                            }
                        }
                    }
                }
                Decision {
                    action: table.choices[table.currentSource] || "skip"
                    Layout.fillWidth: true
                }
                Flow {
                    Layout.fillWidth: true
                    Layout.preferredHeight: implicitHeight
                    ToolbarButton {
                        id: similar
                        objectName: "applySimilar"
                        checkable: true
                        visible: table.matching.length > 1
                        //: %1 counts visible, verified conflicts of exactly the same type.
                        text: qsTr("Apply to %1 similar conflicts").arg(table.matching.length)
                    }
                    ToolbarButton {
                        visible: table.pair?.left.kind === "file" && table.pair?.right.kind === "file"
                        text: qsTranslate("CopyDialog", "View differences")
                        onClicked: differences.open()
                    }
                }
                ConflictPreview {
                    id: differences
                    pair: table.simple ? table.pair : null
                }
            }
        }
        Flow {
            Layout.fillWidth: true
            Layout.preferredHeight: implicitHeight
            visible: !!table.rows && !table.review && !table.simple
            ToolbarButton {
                onClicked: table.selectGroup("")
                objectName: "markAll"
                text: qsTr("All")
            }
            ToolbarButton {
                onClicked: table.selectGroup("file")
                objectName: "markFiles"
                text: qsTr("Files")
            }
            ToolbarButton {
                onClicked: table.selectGroup("folder")
                objectName: "markFolders"
                text: qsTr("Folders")
            }
            ToolbarButton {
                onClicked: table.marked = {}
                text: qsTr("Clear selection")
            }
        }
        ListView {
            id: list
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            spacing: Theme.spaceXS
            visible: !table.simple || table.review
            model: table.filtered
            currentIndex: -1
            ScrollBar.vertical: ScrollBar {}
            delegate: ItemDelegate {
                id: entry
                required property var modelData
                readonly property string choice: table.choices[modelData.index] || "skip"
                readonly property string target: choice === "both" ? modelData.candidate : modelData.name
                onClicked: if (!table.review) {
                    table.focusRow(modelData.index);
                    table.toggle(modelData.index);
                }
                objectName: "markConflict" + modelData.index
                width: list.width - Theme.spaceL
                padding: Theme.spaceS
                highlighted: !!table.marked[modelData.index]
                Accessible.name: Format.displayPath(modelData.source) + " " + table.describe(choice) + " " + Format.displayLiteralPath(target)
                Accessible.selected: highlighted
                background: Rectangle {
                    color: entry.highlighted ? Theme.primaryContainer : Theme.surfaceContainerLow
                    radius: Theme.radiusXS
                    border.width: entry.activeFocus ? Theme.focusStrokeWidth : 0
                    border.color: Theme.focusRingColor
                }
                contentItem: RowLayout {
                    Label {
                        Layout.fillWidth: true
                        objectName: "conflictSource" + entry.modelData.index
                        text: (entry.highlighted ? "✓  " : "") + Format.displayPath(entry.modelData.source)
                        textFormat: Text.PlainText
                        wrapMode: Text.WrapAnywhere
                        color: entry.highlighted ? Theme.onPrimaryContainer : Theme.onSurface
                    }
                    Decision {
                        objectName: "decision" + entry.modelData.index
                        Layout.preferredWidth: Math.min(entry.width * 0.36, Theme.scaled(205))
                        action: entry.choice
                    }
                    Label {
                        objectName: "conflictTarget" + entry.modelData.index
                        Layout.preferredWidth: entry.width * 0.28
                        text: entry.choice === "both" ? table.changedName(entry.modelData.name, entry.target)
                                                     : Format.displayLiteralPath(entry.target)
                        textFormat: entry.choice === "both" ? Text.StyledText : Text.PlainText
                        wrapMode: Text.WrapAnywhere
                        color: entry.highlighted ? Theme.onPrimaryContainer : Theme.onSurface
                    }
                }
            }
        }
        Flow {
            Layout.fillWidth: true
            Layout.preferredHeight: implicitHeight
            visible: !!table.rows && !table.review
            Repeater {
                model: ["skip", "both", "replace", "merge"]
                delegate: ToolbarButton {
                    required property string modelData
                    onClicked: table.assign(modelData)
                    objectName: "assign_" + modelData
                    enabled: table.accepts(modelData)
                    text: table.describe(modelData)
                }
            }
        }
        Label {
            Layout.fillWidth: true
            objectName: "replacementWarning"
            visible: table.review && table.replacing
            padding: Theme.spaceS
            text: qsTr("Replace exchanges the entire item, including folder contents. The existing metadata moves to a backup.")
            color: Theme.onErrorContainer
            background: Rectangle {
                color: Theme.errorContainer
                radius: Theme.radiusSmall
            }
            wrapMode: Text.Wrap
        }
        Label {
            Layout.fillWidth: true
            visible: table.review && table.merging
            text: qsTr("Merge skips occupied files.")
            color: Theme.tertiary
            wrapMode: Text.Wrap
        }
        Label {
            Layout.fillWidth: true
            visible: !!table.rows && (!table.simple || table.review)
            text: table.review && !table.assigned && table.rows?.length === table.sourceCount ? qsTr("Nothing will be copied.")
                : table.review ? qsTr("Permissions, ownership, ACLs or attributes may not transfer. Check the report.")
                : qsTr("Select rows, then choose an action. New conflicts are skipped. Suggested names are checked again before writing.")
            color: Theme.onSurfaceVariant
            wrapMode: Text.Wrap
        }
        Flow {
            Layout.fillWidth: true
            Layout.preferredHeight: implicitHeight
            spacing: Theme.spaceS
            ToolbarButton {
                id: cancelButton
                onClicked: table.close()
                objectName: "cancelTable"
                text: qsTr("Cancel")
            }
            ToolbarButton {
                onClicked: table.review = !table.review
                objectName: "reviewTable"
                highlighted: !table.review && enabled
                enabled: !!table.rows && !table.count && !searchPaste.confirmationBlocked
                text: table.review ? qsTr("Edit") : qsTr("Review plan")
            }
            ToolbarButton {
                onClicked: table.submit()
                objectName: "submitTable"
                highlighted: true
                visible: table.review
                text: qsTr("Apply and copy")
            }
        }
    }
    Shortcut {
        onActivated: table.close()
        sequence: "Escape"
        autoRepeat: false
        enabled: table.opened
    }
}
