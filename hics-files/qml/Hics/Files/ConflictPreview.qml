pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

Dialog {
    id: root
    required property var pair
    property real blend: 0.5
    readonly property bool loading: incoming.busy || existing.busy
    readonly property bool pictures: !loading && incoming.kind === "image" && existing.kind === "image"
    readonly property bool texts: !loading && incoming.kind === "text" && existing.kind === "text"
    readonly property bool partial: incoming.truncated || existing.truncated
    readonly property var lines: texts ? differences(incoming.text, existing.text) : []
    // Keep the edit table bounded even if the preview provider changes its limits.
    function differences(before: string, after: string): var {
        const a = before.split("\n");
        const b = after.split("\n");
        const rows = [];
        const n = Math.min(128, a.length);
        const m = Math.min(128, b.length);
        const distance = [];
        for (let i = 0; i <= n; ++i)
            distance.push(new Uint16Array(m + 1));
        for (let i = n - 1; i >= 0; --i) {
            for (let j = m - 1; j >= 0; --j) {
                distance[i][j] = a[i] === b[j] ? 1 + distance[i + 1][j + 1]
                                                : Math.max(distance[i + 1][j], distance[i][j + 1]);
            }
        }
        let i = 0;
        let j = 0;
        while (i < n || j < m) {
            if (i < n && j < m && a[i] === b[j]) {
                rows.push({mark: " ", line: a[i++]});
                ++j;
            } else if (j === m || (i < n && distance[i + 1][j] >= distance[i][j + 1])) {
                rows.push({mark: "−", line: a[i++]});
            } else {
                rows.push({mark: "+", line: b[j++]});
            }
        }
        return rows;
    }
    onPairChanged: if (visible) close()
    onOpened: dismiss.forceActiveFocus()
    onAboutToShow: {
        blend = 0.5;
        incoming.inspect(pair.left.uri);
        existing.inspect(pair.right.uri);
    }
    onClosed: {
        incoming.cancel();
        existing.cancel();
    }
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(800), (parent?.width || 0) - Theme.spaceL)
    height: Math.min(Theme.scaled(600), (parent?.height || 0) - Theme.spaceL)
    padding: Theme.spaceL
    modal: true
    focus: true
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusLarge
        border.color: Theme.outline
        border.width: 1
    }
    contentItem: ColumnLayout {
        Label {
            Layout.fillWidth: true
            color: Theme.onSurface
            text: root.loading ? qsTr("Loading previews…") : root.texts ? qsTr("− Incoming   + Existing")
                : root.pictures ? qsTr("Image overlay") : qsTr("No safe preview for this pair.")
            font.bold: true
            wrapMode: Text.Wrap
        }
        Label {
            Layout.fillWidth: true
            visible: root.partial || (root.texts && (incoming.text.split("\n").length > 128 || existing.text.split("\n").length > 128))
            color: Theme.primary
            text: qsTr("Partial preview. Differences may exist beyond this excerpt.")
            wrapMode: Text.Wrap
        }
        Item {
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            ListView {
                anchors.fill: parent
                visible: root.texts
                model: root.lines
                ScrollBar.vertical: ScrollBar {}
                delegate: Label {
                    required property var modelData
                    width: ListView.view.width - Theme.spaceL
                    text: modelData.mark + "  " + modelData.line
                    textFormat: Text.PlainText
                    color: modelData.mark === "−" ? Theme.error : modelData.mark === "+" ? Theme.primary : Theme.onSurface
                    font.family: Theme.fontFamily
                    wrapMode: Text.WrapAnywhere
                }
            }
            Image {
                id: front
                objectName: "incomingPreview"
                anchors.fill: parent
                source: root.pictures ? incoming.imageSource : ""
                cache: false
                asynchronous: true
                fillMode: Image.PreserveAspectFit
                opacity: root.blend === 1 ? 0 : 1
            }
            Image {
                id: back
                objectName: "existingPreview"
                anchors.fill: parent
                source: root.pictures ? existing.imageSource : ""
                cache: false
                asynchronous: true
                fillMode: Image.PreserveAspectFit
                opacity: root.blend
            }
            Label {
                anchors.centerIn: parent
                visible: root.pictures && (front.status === Image.Error || back.status === Image.Error)
                color: Theme.error
                text: qsTr("No safe preview for this pair.")
            }
        }
        Flow {
            Layout.fillWidth: true
            Layout.preferredHeight: implicitHeight
            ToolbarButton {
                onClicked: root.blend = 0
                objectName: "showIncoming"
                visible: root.pictures
                checked: root.blend === 0
                text: qsTr("Incoming")
            }
            ToolbarButton {
                onClicked: root.blend = 0.5
                objectName: "showOverlay"
                visible: root.pictures
                checked: root.blend === 0.5
                text: qsTr("Overlay")
            }
            ToolbarButton {
                onClicked: root.blend = 1
                objectName: "showExisting"
                visible: root.pictures
                checked: root.blend === 1
                text: qsTr("Existing")
            }
            ToolbarButton {
                id: dismiss
                Keys.onEscapePressed: event => {
                    event.accepted = true;
                    root.close();
                }
                onClicked: root.close()
                objectName: "closeDifferences"
                text: qsTr("Close")
            }
        }
    }
    Shortcut {
        onActivated: root.close()
        sequence: "Escape"
        autoRepeat: false
        enabled: root.opened
    }
    PreviewModel { id: incoming }
    PreviewModel { id: existing }
}
