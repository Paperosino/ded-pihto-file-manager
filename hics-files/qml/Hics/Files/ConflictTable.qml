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
        for (const row of rows)
            if (!kind || row.kind === kind)
                group[row.index] = true;
        marked = group;
    }
    function accepts(action: string): bool {
        if (!rows || !count || review)
            return false;
        return rows.every(row => !marked[row.index] || action === "skip" ||
                          (row.known && (action === "both" ? !!row.candidate :
                          (row.kind === "folder" || (row.kind === "file" && action === "replace")))));
    }
    function assign(action: string) {
        if (!accepts(action))
            return;
        const next = Object.assign({}, choices);
        for (const key of Object.keys(marked)) {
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
        implicitHeight: Math.max(label.implicitHeight, glyph.implicitHeight) + Theme.spaceM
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
    onAvailableChanged: if (!available && visible) close()
    onAboutToShow: {
        marked = {};
        choices = {};
        review = false;
        job.reviewConflicts(true);
    }
    onOpened: cancelButton.forceActiveFocus()
    onClosed: job.reviewConflicts(false)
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
        Flow {
            Layout.fillWidth: true
            Layout.preferredHeight: implicitHeight
            visible: !!table.rows && !table.review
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
            model: table.rows || []
            currentIndex: -1
            ScrollBar.vertical: ScrollBar {}
            delegate: ItemDelegate {
                id: entry
                required property var modelData
                readonly property string choice: table.choices[modelData.index] || "skip"
                readonly property string target: choice === "both" ? modelData.candidate : modelData.name
                onClicked: if (!table.review) table.toggle(modelData.index)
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
            visible: !!table.rows
            text: table.review ? qsTr("Permissions, ownership, ACLs or attributes may not transfer. Check the report.")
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
                enabled: !!table.rows && !table.count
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
