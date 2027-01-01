pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

Dialog {
    id: dialog
    required property var owner
    property var records: []
    property var names: []
    property int candidate: 1
    property bool stacked: false
    property int activeSlot: 0
    property bool nativePixels: false
    property int horizontal: 5000
    property int vertical: 5000
    readonly property bool pending: left.pending || right.pending
    function prepare(snapshot: string): void {
        const input = JSON.parse(snapshot || "[]");
        const labels = JSON.parse(owner.sourceNamesJson(snapshot) || "[]");
        if (input.length < 2 || input.length > 128 || labels.length !== input.length)
            return;
        names = labels;
        records = input;
        candidate = 1;
        activeSlot = 0;
        stacked = width < Theme.scaled(760);
        nativePixels = false;
        horizontal = vertical = 5000;
        open();
    }
    function reload(): void {
        left.load();
        right.load();
    }
    function step(delta: int): void {
        if (pending || candidate + delta < 1 || candidate + delta >= records.length)
            return;
        candidate += delta;
        activeSlot = candidate;
        right.selectPhoto();
    }
    onOpened: {
        left.selectPhoto();
        right.selectPhoto();
    }
    onClosed: {
        left.stop();
        right.stop();
        records = [];
        names = [];
        parent.Window.window.activeFileView.focusContent();
    }
    objectName: "photoReview"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: parent.width - Theme.spaceL
    height: parent.height - Theme.spaceL
    padding: Theme.spaceM
    modal: true
    closePolicy: pending ? Popup.NoAutoClose : Popup.CloseOnEscape
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusDialog
        border.color: Theme.outline
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceM
        Flow {
            Layout.fillWidth: true
            spacing: Theme.spaceS
            ToolbarButton {
                onClicked: {
                    dialog.nativePixels = !dialog.nativePixels;
                    dialog.reload();
                }
                objectName: "photoZoom"
                text: dialog.nativePixels ? qsTr("Both: 1:1") : qsTr("Both: fit")
                toolTipText: dialog.nativePixels ? qsTr("Fit both photos") : qsTr("Actual pixels on both sides")
                checked: dialog.nativePixels
                Accessible.name: text + " · " + toolTipText
            }
            ToolbarButton {
                onClicked: dialog.stacked = !dialog.stacked
                objectName: "photoDirection"
                text: dialog.stacked ? qsTr("Place side by side") : qsTr("Stack vertically")
            }
            ToolbarButton {
                onClicked: dialog.step(-1)
                text: qsTr("Previous")
                enabled: !dialog.pending && dialog.candidate > 1
            }
            ToolbarButton {
                onClicked: dialog.step(1)
                objectName: "photoNext"
                text: qsTr("Next")
                enabled: !dialog.pending && dialog.candidate + 1 < dialog.records.length
            }
            ToolbarButton {
                onClicked: dialog.close()
                objectName: "photoClose"
                text: qsTr("Close")
                enabled: !dialog.pending
            }
        }
        GridLayout {
            columns: dialog.stacked ? 1 : 2
            rowSpacing: Theme.spaceS
            columnSpacing: Theme.spaceS
            Layout.fillHeight: true
            Layout.fillWidth: true
            PaneView {
                id: left
                slot: 0
            }
            PaneView {
                id: right
                slot: dialog.candidate
            }
        }
        RowLayout {
            visible: dialog.nativePixels
            Repeater {
                model: [qsTr("Horizontal"), qsTr("Vertical")]
                RowLayout {
                    id: axis
                    required property int index
                    required property string modelData
                    Layout.fillWidth: true
                    Label {
                        text: axis.modelData
                        color: Theme.onSurface
                    }
                    Slider {
                        id: slider
                        onMoved: {
                            if (axis.index === 0)
                                dialog.horizontal = Math.round(value);
                            else
                                dialog.vertical = Math.round(value);
                            if (!pressed)
                                dialog.reload();
                        }
                        onPressedChanged: if (!pressed) dialog.reload()
                        Layout.fillWidth: true
                        Accessible.name: axis.modelData
                        implicitHeight: Theme.touchTargetSize
                        leftPadding: Theme.spaceM
                        rightPadding: Theme.spaceM
                        background: Rectangle {
                            x: slider.leftPadding
                            y: (slider.height - height) / 2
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
                        handle: Rectangle {
                            x: slider.leftPadding + slider.visualPosition * (slider.availableWidth - width)
                            y: (slider.height - height) / 2
                            width: Theme.scaled(20)
                            height: width
                            radius: width / 2
                            color: Theme.primary
                            border.color: slider.visualFocus ? Theme.focusRingColor : Theme.surface
                            border.width: slider.visualFocus ? Theme.focusStrokeWidth : 1
                        }
                        from: 0
                        to: 10000
                        value: axis.index === 0 ? dialog.horizontal : dialog.vertical
                    }
                }
            }
        }
    }
    component PaneView: ColumnLayout {
        id: pane
        required property int slot
        readonly property bool activeSide: dialog.activeSlot === slot
        readonly property string uri: dialog.records[slot]?.uri ?? ""
        readonly property string label: dialog.names[slot] ?? ""
        readonly property var values: metadata.inspection ? JSON.parse(metadata.inspection)?.own?.values ?? ({}) : ({})
        readonly property bool picked: (values.tags || []).includes("DPFM-Pick")
        readonly property bool pending: metadata.annotationStatus === 1
        readonly property real ratio: Screen.devicePixelRatio || 1
        readonly property bool ready: preview.kind === "image" && preview.requestedUri === uri &&
                                      !preview.busy && picture.status === Image.Ready
        property bool changed: false
        function stop(): void {
            preview.cancel();
        }
        function load(): void {
            stop();
            if (!dialog.opened || !uri)
                return;
            if (dialog.nativePixels)
                preview.inspectRegion(uri, Math.max(1, Math.min(1600, Math.floor(surface.width * ratio))),
                                      Math.max(1, Math.min(1200, Math.floor(surface.height * ratio))),
                                      dialog.horizontal, dialog.vertical);
            else
                preview.inspect(uri);
        }
        function selectPhoto(): void {
            changed = false;
            metadata.inspect(uri, label);
            load();
        }
        function edit(action: string, value: string): void {
            dialog.activeSlot = slot;
            if (dialog.owner.rowForSourceSnapshot(JSON.stringify([dialog.records[slot]])) < 0) {
                changed = true;
                return;
            }
            metadata.editAnnotation(action, value);
        }
        Layout.fillWidth: true
        Layout.preferredWidth: 1
        Layout.fillHeight: true
        Layout.minimumWidth: 0
        Layout.preferredHeight: 1
        ToolbarButton {
            onClicked: dialog.activeSlot = pane.slot
            objectName: "photoHeader" + pane.slot
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            checked: pane.activeSide
            text: (pane.slot + 1) + "/" + dialog.records.length + "  " + pane.label
            //: %1 is the photo counter and file name.
            Accessible.name: pane.activeSide ? qsTr("Active photo · %1").arg(text) : text
            contentItem: Label {
                text: parent.Accessible.name
                textFormat: Text.PlainText
                elide: Text.ElideMiddle
                verticalAlignment: Text.AlignVCenter
                font.pixelSize: Theme.fontBodyLarge
                font.bold: pane.activeSide
                color: parent.contentColor
            }
        }
        Rectangle {
            id: surface
            onWidthChanged: if (dialog.opened && dialog.nativePixels) pane.load()
            onHeightChanged: if (dialog.opened && dialog.nativePixels) pane.load()
            Layout.fillWidth: true
            Layout.fillHeight: true
            color: Theme.surface
            radius: Theme.spaceM
            clip: true
            TapHandler {
                onTapped: dialog.activeSlot = pane.slot
            }
            Image {
                id: picture
                objectName: "photoPixels" + pane.slot
                anchors.centerIn: parent
                width: dialog.nativePixels ? sourceSize.width / pane.ratio : parent.width
                height: dialog.nativePixels ? sourceSize.height / pane.ratio : parent.height
                source: preview.requestedUri === pane.uri ? preview.imageSource : ""
                visible: pane.ready
                smooth: !dialog.nativePixels
                fillMode: Image.PreserveAspectFit
                cache: false
            }
            Label {
                anchors.centerIn: parent
                width: parent.width - Theme.spaceM
                wrapMode: Text.Wrap
                horizontalAlignment: Text.AlignHCenter
                visible: !pane.ready
                color: Theme.onSurfaceVariant
                text: preview.busy ? qsTr("Loading…") : qsTr("Photo unavailable at this scale")
            }
        }
        Label {
            Layout.fillWidth: true
            visible: pane.changed || metadata.annotationStatus >= 3 || !!metadata.error
            text: qsTr("Check the file and its permissions before saving a rating or flag.")
            wrapMode: Text.Wrap
            color: Theme.error
        }
        Flow {
            Layout.fillWidth: true
            spacing: Theme.spaceS
            enabled: pane.ready && !pane.changed && !dialog.pending && !metadata.busy &&
                     metadata.requestedUri === pane.uri && !metadata.error
            ToolbarButton {
                onClicked: pane.edit(pane.picked ? "tag-remove" : "tag-add", "DPFM-Pick")
                objectName: "photoPick" + pane.slot
                text: qsTr("Pick")
                checked: pane.picked
            }
            Repeater {
                model: 5
                ToolbarButton {
                    required property int index
                    onClicked: pane.edit("rating", String(index + 1))
                    objectName: "photoRating" + pane.slot + "_" + (index + 1)
                    text: String(index + 1)
                    checked: Number(pane.values.rating) === index + 1
                    //: %1 is the chosen number of stars, from one to five.
                    Accessible.name: qsTr("Rate %1 out of 5").arg(index + 1)
                }
            }
        }
        PreviewModel {
            id: preview
            objectName: "photoPreview" + pane.slot
        }
        PropertiesModel {
            id: metadata
            objectName: "photoMetadata" + pane.slot
        }
    }
}
