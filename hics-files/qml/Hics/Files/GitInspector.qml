pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

Dialog {
    id: inspector
    property string location
    property string issue
    property bool unavailable: false
    property var repository: ({})
    property string patch
    property string filename
    property bool running: false
    property bool enabledHere: false
    function showFor(uri) {
        location = uri;
        open();
    }
    function clearReport() {
        Format.stopInspector();
        running = false;
        patch = "";
        issue = "";
        unavailable = false;
        details.checked = false;
        repository = {};
    }
    function query(key, name) {
        if (!enabledHere || running)
            return;
        running = true;
        unavailable = false;
        details.checked = false;
        issue = "";
        patch = "";
        filename = name;
        if (!key)
            repository = {};
        Format.inspectRepository(location, key, data => {
            running = false;
            const response = data ? JSON.parse(data) : {error: "unavailable"};
            if (response.error) {
                unavailable = response.error === "unavailable";
                issue = response.error === "missing" ? qsTr("This folder is outside a Git repository.")
                      : response.error === "local" ? qsTr("Choose a local folder.")
                      : response.error === "limit" ? qsTr("The result exceeds the preview limit.")
                      : unavailable ? qsTr("Could not load Git status. Try again.")
                      : qsTr("Cannot read repository data. Refresh and try again.");
                return;
            }
            if (!key) {
                repository = response;
                files.currentIndex = response.rows.findIndex(row => row.preview);
                files.positionViewAtBeginning();
                if (files.currentIndex >= 0)
                    files.forceActiveFocus();
            } else {
                const parts = [];
                if (response.staged)
                    parts.push(qsTr("Staged changes"), response.staged);
                if (response.working)
                    parts.push(qsTr("Working tree"), response.working);
                patch = parts.join("\n");
                if (!patch)
                    issue = qsTr("No textual changes to display.");
                else {
                    patchView.contentY = 0;
                    back.forceActiveFocus();
                }
            }
        });
    }
    function label(kind) {
        switch (kind) {
        case "ignored": return qsTr("Ignored");
        case "conflict": return qsTr("Conflict");
        case "deleted": return qsTr("Deleted");
        case "new": return qsTr("New");
        default: return qsTr("Modified");
        }
    }
    onOpened: toggle.forceActiveFocus()
    onAboutToHide: {
        enabledHere = false;
        clearReport();
    }
    objectName: "gitInspector"
    title: qsTr("Git status")
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(780), parent.width - Theme.spaceL)
    height: Math.min(Theme.scaled(560), parent.height - Theme.spaceL)
    modal: true
    padding: Theme.spaceL
    closePolicy: Popup.CloseOnEscape
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusDialog
        border.color: Theme.outline
    }
    header: Label {
        padding: Theme.spaceL
        text: inspector.title
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontHeadline
        color: Theme.mOnSurface
    }
    contentItem: ColumnLayout {
        RowLayout {
            ToolbarButton {
                id: toggle
                onClicked: {
                    inspector.enabledHere = !inspector.enabledHere;
                    inspector.clearReport();
                    if (inspector.enabledHere)
                        inspector.query("", "");
                }
                objectName: "gitToggle"
                checked: inspector.enabledHere
                text: checked ? qsTr("Disable Git") : qsTr("Enable Git here")
                symbol: "account_tree"
            }
            Item { Layout.fillWidth: true }
            ToolbarButton {
                onClicked: inspector.query("", "")
                objectName: "gitRefresh"
                visible: inspector.enabledHere
                enabled: !inspector.running
                compact: !inspector.unavailable
                tonal: inspector.unavailable
                symbol: "refresh"
                text: inspector.unavailable ? qsTr("Retry") : qsTr("Refresh")
            }
            ToolbarButton {
                onClicked: inspector.reject()
                compact: true
                symbol: "close"
                text: qsTr("Close")
            }
        }
        Label {
            objectName: "gitBranch"
            Layout.fillWidth: true
            color: Theme.primary
            font.family: Theme.fontFamily
            textFormat: Text.PlainText
            elide: Text.ElideMiddle
            text: inspector.repository.branch ? inspector.repository.branch + "   ·   " + inspector.repository.root
                                          : Format.displayPath(inspector.location)
        }
        Label {
            objectName: "gitInfo"
            Layout.fillWidth: true
            visible: text.length > 0
            text: !inspector.enabledHere ? qsTr("Inspect this repository until the panel closes.")
                  : inspector.running ? qsTr("Reading repository…")
                  : inspector.issue || (inspector.repository.limited ? qsTr("Showing the first 4096 entries.")
                  : files.count === 0 ? qsTr("No changes.") : "")
            wrapMode: Text.Wrap
            color: Theme.mOnSurface
            font.family: Theme.fontFamily
        }
        ToolbarButton {
            id: details
            objectName: "gitDetails"
            visible: inspector.unavailable
            checkable: true
            symbol: checked ? "expand_less" : "expand_more"
            text: qsTr("Details")
        }
        Label {
            objectName: "gitDiagnostic"
            Layout.fillWidth: true
            visible: inspector.unavailable && details.checked
            text: qsTr("Git extension unavailable or timed out. Check hics-fm-git and libgit2.")
            color: Theme.mOnSurfaceVariant
            wrapMode: Text.Wrap
        }
        ListView {
            id: files
            Keys.onReturnPressed: {
                if (currentItem?.enabled)
                    currentItem.clicked();
            }
            objectName: "gitRows"
            Layout.fillWidth: true
            Layout.fillHeight: true
            visible: !inspector.patch
            clip: true
            model: inspector.repository.rows || []
            ScrollBar.vertical: ScrollBar {}
            delegate: ItemDelegate {
                id: entry
                required property int index
                required property var modelData
                onClicked: {
                    files.currentIndex = index;
                    inspector.query(modelData.key, modelData.name);
                }
                objectName: "gitRow-" + index
                width: files.width
                height: Math.max(Theme.touchTargetSize, Theme.scaled(44))
                enabled: modelData.preview && !inspector.running
                Accessible.name: modelData.name + " · " + inspector.label(modelData.kind)
                background: Rectangle {
                    radius: Theme.radiusSmall
                    color: entry.ListView.isCurrentItem ? Theme.primaryContainer
                           : entry.hovered ? Theme.surfaceContainer : "transparent"
                }
                contentItem: RowLayout {
                    Label {
                        Layout.fillWidth: true
                        text: entry.modelData.name
                        textFormat: Text.PlainText
                        font.family: Theme.fontFamily
                        color: Theme.mOnSurface
                        elide: Text.ElideMiddle
                    }
                    Label {
                        Layout.maximumWidth: files.width * 0.45
                        text: inspector.label(entry.modelData.kind)
                        font.family: Theme.fontFamily
                        color: entry.modelData.kind === "ignored" ? Theme.onSurfaceVariant : Theme.primary
                        elide: Text.ElideRight
                    }
                }
            }
        }
        ToolbarButton {
            id: back
            onClicked: {
                inspector.patch = "";
                files.forceActiveFocus();
            }
            objectName: "gitBack"
            Layout.fillWidth: true
            visible: !!inspector.patch
            symbol: "arrow_back"
            text: inspector.filename
        }
        Flickable {
            id: patchView
            Layout.fillWidth: true
            Layout.fillHeight: true
            visible: !!inspector.patch
            clip: true
            contentHeight: diff.height
            contentWidth: width
            ScrollBar.vertical: ScrollBar {}
            Text {
                id: diff
                objectName: "gitPatch"
                width: patchView.width
                text: inspector.patch
                textFormat: Text.PlainText
                wrapMode: Text.WrapAnywhere
                color: Theme.mOnSurface
                font.family: "monospace"
            }
        }
    }
}
