pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

Dialog {
    id: root
    required property var pair
    property int pictureMode: 0
    property real split: 0.5
    property real zoom: 1
    function overlay(alpha) {
        pictureMode = 0;
        blend = alpha;
    }
    function facts(side, image) {
        if (!side || image.status !== Image.Ready)
            return "—";
        return image.sourceSize.width + " × " + image.sourceSize.height + " · "
            + Format.dataSizeText(side.size) + " · "
            + (side.seconds ? Format.exactTimeText(side.seconds, side.nanos) : "—");
    }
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
    readonly property var aligned: align(lines)
    property int change: -1
    function align(script) {
        const rows = [];
        const starts = [];
        let left = 1;
        let right = 1;
        for (let i = 0; i < script.length;) {
            if (script[i].mark === " ") {
                const value = script[i++].line;
                rows.push({a: value, b: value, l: left++, r: right++, group: -1});
                continue;
            }
            const minus = [];
            const plus = [];
            starts.push(rows.length);
            while (i < script.length && script[i].mark !== " ") {
                const op = script[i++];
                (op.mark === "−" ? minus : plus).push(op.line);
            }
            for (let k = 0; k < Math.max(minus.length, plus.length); ++k)
                rows.push({a: minus[k] ?? "", b: plus[k] ?? "",
                           l: k < minus.length ? left++ : 0, r: k < plus.length ? right++ : 0,
                           group: starts.length - 1});
        }
        return {rows, starts};
    }
    function escaped(value) {
        return value.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
                    .replace(/ /g, "&nbsp;").replace(/\t/g, "&nbsp;&nbsp;&nbsp;&nbsp;");
    }
    function marked(value, peer) {
        if (value === peer || !peer.length)
            return escaped(value);
        const a = Array.from(value);
        const b = Array.from(peer);
        const limit = Math.min(a.length, b.length);
        let prefix = 0;
        let suffix = 0;
        while (prefix < limit && a[prefix] === b[prefix])
            ++prefix;
        while (suffix < limit - prefix && a[a.length - suffix - 1] === b[b.length - suffix - 1])
            ++suffix;
        const end = a.length - suffix;
        return escaped(a.slice(0, prefix).join("")) + "<b><u>" +
               escaped(a.slice(prefix, end).join("")) + "</u></b>" + escaped(a.slice(end).join(""));
    }
    function jump(delta) {
        const count = aligned.starts.length;
        if (!count)
            return;
        change = change < 0 ? (delta > 0 ? 0 : count - 1) : (change + delta + count) % count;
        diff.positionViewAtIndex(aligned.starts[change], ListView.Beginning);
    }
    component PreviewSlider: Slider {
        id: slider
        required property string caption
        Layout.fillWidth: true
        Layout.preferredWidth: 1
        Layout.minimumWidth: Theme.touchTargetSize
        implicitHeight: Theme.touchTargetSize + heading.implicitHeight
        topPadding: heading.implicitHeight
        bottomPadding: 0
        horizontalPadding: Theme.spaceM
        Accessible.name: caption
        background: Rectangle {
            anchors.fill: parent
            color: Theme.surfaceContainer
            radius: Theme.radiusSmall
            RowLayout {
                id: heading
                x: slider.leftPadding
                width: slider.availableWidth
                Label {
                    Layout.fillWidth: true
                    topPadding: Theme.spaceS
                    text: slider.caption
                    color: Theme.onSurface
                    elide: Text.ElideRight
                }
                Label {
                    objectName: slider.objectName + "Value"
                    topPadding: Theme.spaceS
                    text: Math.round(slider.value * 100) + "%"
                    color: Theme.primary
                    font.bold: true
                }
            }
            Rectangle {
                x: slider.leftPadding
                y: slider.topPadding + (slider.availableHeight - height) / 2
                width: slider.availableWidth
                height: Theme.scaled(5)
                radius: height / 2
                color: Theme.surfaceContainerHighest
                Rectangle {
                    x: slider.mirrored ? parent.width - width : 0
                    width: parent.width * slider.position
                    height: parent.height
                    radius: parent.radius
                    color: Theme.primary
                }
            }
        }
        handle: Rectangle {
            x: slider.leftPadding + slider.visualPosition * (slider.availableWidth - width)
            y: slider.topPadding + (slider.availableHeight - height) / 2
            width: Theme.scaled(20)
            height: width
            radius: width / 2
            color: Theme.primary
            border.color: slider.visualFocus ? Theme.focusRingColor : Theme.surface
            border.width: slider.visualFocus ? Theme.focusStrokeWidth : 1
        }
    }
    component Side: Rectangle {
        required property var entry
        required property bool leftSide
        readonly property int number: leftSide ? entry.l : entry.r
        readonly property bool changed: entry.group >= 0 && number > 0
        implicitHeight: Math.max(numberLabel.implicitHeight, content.implicitHeight) + Theme.spaceM
        color: !changed ? Theme.surfaceContainer : leftSide ? Theme.errorContainer : Theme.successContainer
        border.width: changed && entry.group === root.change ? 2 : 0
        border.color: content.color
        Label {
            id: numberLabel
            anchors.left: parent.left
            anchors.top: parent.top
            padding: Theme.spaceS
            width: Theme.scaled(54)
            text: parent.number ? (parent.changed ? (parent.leftSide ? "−" : "+") : "") + parent.number : ""
            color: content.color
            horizontalAlignment: Text.AlignRight
        }
        Label {
            id: content
            anchors.left: numberLabel.right
            anchors.right: parent.right
            anchors.top: parent.top
            padding: Theme.spaceS
            textFormat: Text.StyledText
            wrapMode: Text.WrapAnywhere
            text: parent.leftSide ? root.marked(parent.entry.a, parent.entry.b)
                                  : root.marked(parent.entry.b, parent.entry.a)
            color: !parent.changed ? Theme.onSurface : parent.leftSide ? Theme.onErrorContainer : Theme.onSuccessContainer
        }
    }
    onPairChanged: if (visible) close()
    onOpened: dismiss.forceActiveFocus()
    onAboutToShow: {
        change = -1;
        overlay(0.5);
        split = 0.5;
        zoom = 1;
        viewport.contentX = 0;
        viewport.contentY = 0;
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
            visible: !root.texts
            text: root.loading ? qsTr("Loading previews…") : root.pictures ? (root.pictureMode === 2 ? qsTr("Preview difference · Black means equal, white includes missing pixels") : qsTr("Preview dimensions · File size · Modified")) : qsTr("No safe preview for this pair.")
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
        Row {
            visible: root.texts
            Layout.fillWidth: true
            Repeater {
                model: [qsTr("Incoming"), qsTr("Existing")]
                delegate: Label {
                    required property string modelData
                    width: (diff.width - Theme.spaceL) / 2
                    text: modelData
                    font.bold: true
                    color: Theme.onSurface
                }
            }
        }
        Label {
            Layout.fillWidth: true
            visible: root.pictures
            textFormat: Text.PlainText
            color: Theme.onSurface
            objectName: "imageFacts"
            //: %1 and %2 are preview dimensions, size and timestamp of each version.
            text: !visible ? "" : qsTr("Incoming   %1\nExisting   %2").arg(root.facts(root.pair?.left, front)).arg(root.facts(root.pair?.right, back))
            wrapMode: Text.Wrap
        }
        Item {
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            ListView {
                id: diff
                anchors.fill: parent
                visible: root.texts
                model: root.aligned.rows
                ScrollBar.vertical: ScrollBar {}
                delegate: Row {
                    required property var modelData
                    required property int index
                    width: diff.width - Theme.spaceL
                    height: Math.max(leftCell.implicitHeight, rightCell.implicitHeight)
                    spacing: Theme.spaceXS
                    Side {
                        id: leftCell
                        objectName: "incomingLine" + parent.index
                        width: (parent.width - parent.spacing) / 2
                        height: parent.height
                        leftSide: true
                        entry: parent.modelData
                    }
                    Side {
                        id: rightCell
                        objectName: "existingLine" + parent.index
                        width: leftCell.width
                        height: parent.height
                        leftSide: false
                        entry: parent.modelData
                    }
                }
            }
            Flickable {
                id: viewport
                objectName: "imageViewport"
                visible: root.pictures
                anchors.fill: parent
                contentWidth: width * root.zoom
                contentHeight: height * root.zoom
                boundsBehavior: Flickable.StopAtBounds
                clip: true
                Item {
                    width: root.pictureMode === 1 ? viewport.contentX + viewport.width * root.split : viewport.contentWidth
                    height: viewport.contentHeight
                    clip: true
                    visible: root.pictureMode !== 2
                    opacity: root.pictureMode === 0 && root.blend === 1 ? 0 : 1
                    Image {
                        id: front
                        objectName: "incomingPreview"
                        width: viewport.contentWidth
                        height: viewport.contentHeight
                        source: root.pictures ? incoming.imageSource : ""
                        cache: false
                        asynchronous: true
                        fillMode: Image.PreserveAspectFit
                    }
                }
                Item {
                    x: root.pictureMode === 1 ? viewport.contentX + viewport.width * root.split : 0
                    width: Math.max(0, viewport.contentWidth - x)
                    height: viewport.contentHeight
                    clip: true
                    visible: root.pictureMode !== 2
                    Image {
                        id: back
                        objectName: "existingPreview"
                        x: -parent.x
                        width: viewport.contentWidth
                        height: viewport.contentHeight
                        source: root.pictures ? existing.imageSource : ""
                        cache: false
                        asynchronous: true
                        fillMode: Image.PreserveAspectFit
                        opacity: root.pictureMode === 1 ? 1 : root.blend
                    }
                }
                Image {
                    id: delta
                    objectName: "differencePreview"
                    width: viewport.contentWidth
                    height: viewport.contentHeight
                    visible: root.pictureMode === 2
                    source: visible && root.pictures ? "image://hics/diff/" +
                        incoming.imageSource.split("/").pop() + "/" + existing.imageSource.split("/").pop() : ""
                    cache: false
                    asynchronous: true
                    smooth: false
                    fillMode: Image.PreserveAspectFit
                }
            }
            Rectangle {
                visible: root.pictures && root.pictureMode === 1
                x: parent.width * root.split - width / 2
                width: 2
                height: parent.height
                color: Theme.onSurface
            }
            Label {
                anchors.centerIn: parent
                visible: root.pictures && (front.status === Image.Error || back.status === Image.Error || delta.status === Image.Error)
                color: Theme.error
                text: qsTr("No safe preview for this pair.")
            }
        }
        RowLayout {
            Layout.fillWidth: true
            visible: root.pictures
            spacing: Theme.spaceL
            PreviewSlider {
                objectName: "imageMix"
                visible: root.pictureMode !== 2
                caption: root.pictureMode === 1 ? qsTr("Divider") : qsTr("Opacity")
                value: root.pictureMode === 1 ? root.split : root.blend
                onMoved: {
                    if (root.pictureMode === 1)
                        root.split = value;
                    else
                        root.blend = value;
                }
            }
            PreviewSlider {
                objectName: "imageZoom"
                from: 1
                to: 4
                caption: qsTr("Zoom both images")
                Keys.onPressed: event => {
                    if (event.key === Qt.Key_Home) {
                        viewport.cancelFlick();
                        root.zoom = 1;
                        viewport.contentX = 0;
                        viewport.contentY = 0;
                        event.accepted = true;
                    }
                }
                value: root.zoom
                onMoved: {
                    const x = (viewport.contentX + viewport.width / 2) / viewport.contentWidth;
                    const y = (viewport.contentY + viewport.height / 2) / viewport.contentHeight;
                    root.zoom = value;
                    viewport.contentX = x * viewport.contentWidth - viewport.width / 2;
                    viewport.contentY = y * viewport.contentHeight - viewport.height / 2;
                    viewport.returnToBounds();
                }
            }
        }
        Flow {
            Layout.fillWidth: true
            Layout.preferredHeight: implicitHeight
            ToolbarButton {
                onClicked: root.overlay(0)
                objectName: "showIncoming"
                visible: root.pictures
                checked: root.pictureMode === 0 && root.blend === 0
                text: qsTr("Incoming")
            }
            ToolbarButton {
                onClicked: root.overlay(0.5)
                objectName: "showOverlay"
                visible: root.pictures
                checked: root.pictureMode === 0 && root.blend === 0.5
                text: qsTr("Overlay")
            }
            ToolbarButton {
                onClicked: root.overlay(1)
                objectName: "showExisting"
                visible: root.pictures
                checked: root.pictureMode === 0 && root.blend === 1
                text: qsTr("Existing")
            }
            ToolbarButton {
                onClicked: root.pictureMode = 1
                visible: root.pictures
                objectName: "showSplit"
                checked: root.pictureMode === 1
                text: qsTr("Divider")
            }
            ToolbarButton {
                onClicked: root.pictureMode = 2
                visible: root.pictures
                objectName: "showDelta"
                checked: root.pictureMode === 2
                text: qsTr("Difference")
            }
            ToolbarButton {
                visible: root.texts
                enabled: root.aligned.starts.length > 0
                objectName: "previousDifference"
                text: qsTr("Previous change")
                onClicked: root.jump(-1)
            }
            ToolbarButton {
                visible: root.texts
                enabled: root.aligned.starts.length > 0
                objectName: "nextDifference"
                text: qsTr("Next change")
                onClicked: root.jump(1)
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
