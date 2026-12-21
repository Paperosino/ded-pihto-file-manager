pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

ColumnLayout {
    id: panel
    objectName: "extractionPanel"
    required property var owner
    property var report: ({})
    property bool expanded: false
    readonly property bool running: report.phase === "running" || report.phase === "undoing"
    readonly property bool available: !running && !report.op
    visible: !!report.phase
    Layout.fillWidth: true
    spacing: Theme.small
    signal navigate(string uri)
    readonly property string temporaryTitle: owner.fuseUnavailable ? qsTr("Extract to temporary folder (no FUSE)") : qsTr("Extract to temporary folder")
    Component.onCompleted: owner.checkFuse()
    function start(snapshot, temporary) {
        if (!available) return
        expanded = false
        report = {phase: owner.startExtraction(snapshot, !!temporary) ? "running" : "failed"}
    }
    Connections {
        target: panel.owner
        function onExtractionUpdate(value) { panel.report = JSON.parse(value) }
    }
    RowLayout {
        Layout.fillWidth: true
        Label {
            objectName: "extractStatus"
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            color: panel.report.phase === "failed" ? Theme.error : Theme.onSurfaceVariant
            text: {
                const r = panel.report
                switch (r.phase) {
                //: %1 is processed entries, %2 is the total number of entries.
                case "running": return r.total ? qsTr("Extracting %1 of %2").arg(r.processed).arg(r.total) : qsTr("Preparing extraction…")
                case "complete": return r.damaged ? qsTr("Recovered entries extracted. The archive is incomplete.") : qsTr("Extraction complete.")
                case "uncertain": return qsTr("Check the operation journal before retrying extraction.")
                case "occupied": return qsTr("Destination exists or is inaccessible.")
                case "cancelled": return qsTr("Extraction cancelled.")
                case "undoing": return qsTr("Moving partial results to Trash…")
                case "undone": return qsTr("Partial results moved to Trash.")
                case "undoFailed": return qsTr("Could not move partial results to Trash.")
                //: %1 is the count of corrupt archive members.
                case "failed": return r.failed ? qsTr("Damaged entries: %1").arg(r.failed) : qsTr("Extraction failed. Check the format, permissions and free space.")
                default: return ""
                }
            }
        }
        ToolbarButton {
            objectName: "openTemporaryExtraction"
            visible: !!panel.report.temporary
            text: qsTr("Open temporary folder")
            symbol: "folder_open"
            onClicked: panel.navigate(panel.report.temporary)
        }
        ToolbarButton {
            objectName: "extractStop"
            visible: panel.report.phase === "running"
            text: qsTr("Cancel")
            onClicked: panel.owner.stopArchive()
        }
        ToolbarButton {
            objectName: "extractDetails"
            visible: !panel.running && !!panel.report.details?.length
            text: qsTr("Details")
            symbol: panel.expanded ? "expand_less" : "expand_more"
            onClicked: panel.expanded = !panel.expanded
        }
        ToolbarButton {
            objectName: "extractUndo"
            visible: !panel.running && !!panel.report.op
            text: qsTr("Undo")
            symbol: "undo"
            onClicked: if (panel.owner.undoExtraction(panel.report.op)) panel.report = {phase:"undoing"}
        }
        ToolbarButton {
            visible: !panel.running
            compact: true
            text: qsTr("Close")
            symbol: "close"
            onClicked: panel.report = ({})
        }
    }
    Label {
        visible: !panel.running && !!panel.report.op
        Layout.fillWidth: true
        color: Theme.onSurfaceVariant
        wrapMode: Text.Wrap
        text: qsTr("Partial results were kept. Undo moves the staging folder to Trash.")
    }
    ListView {
        objectName: "extractIssues"
        visible: panel.expanded && count > 0
        Layout.fillWidth: true
        Layout.preferredHeight: Math.min(120, contentHeight)
        model: panel.report.details || []
        clip: true
        keyNavigationEnabled: true
        activeFocusOnTab: true
        ScrollBar.vertical: ScrollBar {}
        delegate: Label {
            required property string modelData
            width: ListView.view.width - Theme.space2XL
            text: modelData
            textFormat: Text.PlainText
            color: Theme.onSurfaceVariant
            wrapMode: Text.WrapAnywhere
        }
    }
}
