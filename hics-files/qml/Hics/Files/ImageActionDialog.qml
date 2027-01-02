pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

Dialog {
    id: dialog
    required property var owner
    property var destination: null
    property string location: ""
    property bool saving: false
    property var pages: []
    property string format: "png"
    property int angle: 0
    property int edge: 0
    readonly property bool ready: pages.length > 0 && pages.length <= 64
    readonly property bool sameFolder: !!destination && destination === owner && location === owner.location
    readonly property int privacy: destination?.privacyMask ?? -2
    function flag(bit: int): string {
        return (privacy & bit) ? qsTr("Detected") : qsTr("Not detected");
    }
    function prepare(snapshot: string): void {
        destination = owner;
        location = owner.location;
        destination.clearCreationError();
        const names = JSON.parse(owner.sourceNamesJson(snapshot) || "[]");
        const entries = JSON.parse(snapshot || "[]");
        pages = names.length === entries.length && names.length <= 64
              ? names.map((name, i) => ({ name: name, source: entries[i] })) : [];
        if (pages.length === 1)
            owner.inspectPrivacy(snapshot);
        angle = 0;
        edge = 0;
        format = pages.length === 1 ? "png" : "pdf";
        field.text = qsTr("Image copy");
        open();
    }
    function movePage(i: int, step: int): void {
        if (saving || i < 0 || i >= pages.length || i + step < 0 || i + step >= pages.length)
            return;
        const next = pages.slice();
        next.splice(i + step, 0, next.splice(i, 1)[0]);
        pages = next;
        list.currentIndex = i + step;
        list.forceActiveFocus();
        list.positionViewAtIndex(i + step, ListView.Contain);
    }
    onOpened: {
        field.forceActiveFocus();
        field.selectAll();
    }
    onClosed: {
        paste.invalidateScope();
        if (destination && pages.length === 1)
            destination.inspectPrivacy("");
        destination = null;
        pages = [];
        parent.Window.window.activeFileView.focusContent();
    }
    objectName: "imageActionDialog"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(620), parent.width - Theme.spaceL)
    padding: Theme.spaceL
    modal: true
    closePolicy: saving ? Popup.NoAutoClose : Popup.CloseOnEscape
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusDialog
        border.color: Theme.outline
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceM
        component Note: Label {
            Layout.fillWidth: true
            color: Theme.mOnSurface
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontBodyLarge
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
        }
        Note {
            text: qsTr("Image actions")
            font.pixelSize: Theme.fontHeadline
        }
        Note {
            text: dialog.ready ? qsTr("Originals stay unchanged. PDF pages follow the order below.")
                               : qsTr("Select 1–64 local PNG or JPEG files.")
        }
        Note {
            objectName: "imagePrivacy"
            visible: dialog.pages.length === 1 && dialog.privacy !== -3
            color: Theme.primary
            text: dialog.privacy === -1 ? qsTr("Checking JPEG EXIF…") :
                  dialog.privacy < 0 ? qsTr("JPEG EXIF was not checked.") :
                  //: %1, %2 and %3 indicate presence of EXIF GPS, artist and camera fields.
                  qsTr("GPS %1 · Author %2 · Device %3").arg(dialog.flag(1)).arg(dialog.flag(2)).arg(dialog.flag(4))
        }
        Note {
            visible: dialog.ready
            text: dialog.pages.length > 1 || dialog.privacy === -3 ? qsTr("Source metadata, including GPS, is not copied.") :
                  qsTr("First 256 KiB of JPEG only. The copy uses pixels without source EXIF. Visible details remain.")
        }
        ListView {
            id: list
            objectName: "imagePages"
            activeFocusOnTab: count > 1
            Keys.onPressed: event => {
                if (event.modifiers === Qt.AltModifier && (event.key === Qt.Key_Up || event.key === Qt.Key_Down)) {
                    event.accepted = true;
                    dialog.movePage(currentIndex, event.key === Qt.Key_Up ? -1 : 1);
                }
            }
            highlightMoveDuration: 0
            highlightResizeDuration: 0
            highlight: Rectangle {
                visible: list.activeFocus
                color: Theme.primaryContainer
                radius: Theme.radiusSmall
            }
            Layout.fillWidth: true
            Layout.preferredHeight: Math.min(3, count) * Theme.touchTargetSize
            model: dialog.pages
            clip: true
            enabled: !dialog.saving
            ScrollBar.vertical: ScrollBar {}
            delegate: RowLayout {
                required property int index
                required property var modelData
                width: list.width - Theme.spaceM
                height: Theme.touchTargetSize
                Label {
                    Layout.fillWidth: true
                    color: list.activeFocus && list.currentIndex === parent.index ? Theme.onPrimaryContainer : Theme.onSurface
                    textFormat: Text.PlainText
                    text: (parent.index + 1) + ". " + parent.modelData.name
                    elide: Text.ElideMiddle
                    FullTextHint {}
                }
                ToolbarButton {
                    onClicked: dialog.movePage(parent.index, -1)
                    visible: list.count > 1
                    text: "↑"
                    Accessible.name: qsTr("Move page up")
                    enabled: parent.index > 0
                }
                ToolbarButton {
                    onClicked: dialog.movePage(parent.index, 1)
                    visible: list.count > 1
                    text: "↓"
                    objectName: "moveImageDown" + parent.index
                    Accessible.name: qsTr("Move page down")
                    enabled: parent.index < list.count - 1
                }
            }
        }
        Flow {
            Layout.fillWidth: true
            spacing: Theme.spaceS
            enabled: dialog.ready && !dialog.saving
            Repeater {
                model: ["png", "jpeg", "pdf"]
                ToolbarButton {
                    required property string modelData
                    onClicked: dialog.format = modelData
                    text: modelData.toUpperCase()
                    enabled: dialog.pages.length === 1 || modelData === "pdf"
                    checked: dialog.format === modelData
                }
            }
            ToolbarButton {
                onClicked: dialog.angle = (dialog.angle + 90) % 360
                objectName: "imageRotate"
                //: %1 is the clockwise angle in degrees.
                text: qsTr("Rotate %1°").arg(dialog.angle)
            }
            ToolbarButton {
                onClicked: {
                    const sizes = [0, 2048, 1600, 1024, 800, 640, 320];
                    dialog.edge = sizes[(sizes.indexOf(dialog.edge) + 1) % sizes.length];
                }
                objectName: "imageResize"
                //: %1 is the maximum length of the longer edge in pixels.
                text: dialog.edge ? qsTr("Max. %1 px").arg(dialog.edge) : qsTr("Original size")
            }
        }
        Note {
            objectName: "imageOutputSummary"
            text: {
                //: %1 is the full output filename including the extension.
                const name = qsTr("Output file: %1").arg(field.text + "." + dialog.format);
                if (dialog.format === "pdf")
                    return name;
                const rotated = dialog.angle % 180 !== 0;
                const width = rotated ? dialog.destination?.exportHeight : dialog.destination?.exportWidth;
                const height = rotated ? dialog.destination?.exportWidth : dialog.destination?.exportHeight;
                const scale = dialog.edge && width && height ? Math.min(1, dialog.edge / Math.max(width, height)) : 1;
                //: %1 is the estimated output width and %2 the height in pixels.
                const size = width && height ? qsTr("%1 × %2 px").arg(Math.max(1, Math.floor(width * scale)))
                                              .arg(Math.max(1, Math.floor(height * scale)))
                                           : qsTr("Output dimensions unavailable");
                //: %1 is the output filename label and %2 the output dimensions.
                const jpeg = qsTr("%1 · %2\nTransparent areas will become white.");
                //: %1 is the output filename label and %2 the output dimensions.
                return Format.pair(dialog.format === "jpeg" ? jpeg : qsTr("%1 · %2"), name, size);
            }
        }
        TextField {
            id: field
            onAccepted: if (save.enabled) save.click()
            objectName: "imageActionName"
            Layout.fillWidth: true
            Layout.preferredHeight: Math.max(Theme.touchTargetSize, Theme.scaled(44))
            visible: dialog.ready
            readOnly: dialog.saving
            maximumLength: 255
            Accessible.name: qsTr("File name")
            color: Theme.onSurface
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontBodyLarge
            leftPadding: Theme.spaceL
            rightPadding: Theme.spaceL
            ContextMenu.menu: TextPasteMenu {
                editor: field
                policy: paste
            }
            background: Rectangle {
                radius: Theme.spaceM
                color: Theme.surfaceContainerHighest
                border.color: field.activeFocus ? Theme.focusRingColor : Theme.outline
                border.width: field.activeFocus ? Theme.focusStrokeWidth : 1
            }
        }
        TextPasteStatus {
            policy: paste
        }
        CopyableMessage {
            Layout.fillWidth: true
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontBodyLarge
            visible: text.length > 0
            text: dialog.destination?.creationError ?? ""
            color: Theme.error
        }
        Flow {
            Layout.fillWidth: true
            spacing: Theme.spaceS
            ToolbarButton {
                onClicked: {
                    if (dialog.saving)
                        dialog.destination.cancelNamespaceEdit();
                    else
                        dialog.close();
                }
                objectName: "imageActionCancel"
                text: qsTr("Cancel")
            }
            ToolbarButton {
                id: save
                onClicked: {
                    dialog.saving = true;
                    dialog.destination.createImageDocument(field.text + "." + dialog.format,
                        JSON.stringify(dialog.pages.map(page => page.source)), dialog.format,
                        dialog.angle, dialog.edge);
                    if (!dialog.destination.creatingDirectory)
                        dialog.saving = false;
                }
                objectName: "imageActionSave"
                text: qsTr("Save")
                checked: true
                enabled: (dialog.pages.length !== 1 || dialog.privacy !== -1) && dialog.ready && dialog.sameFolder && !dialog.saving &&
                         !dialog.destination.busy && !dialog.destination.creatingDirectory &&
                         !dialog.destination.volumeReadOnly && !paste.confirmationBlocked &&
                         !field.inputMethodComposing && field.text.length > 0 &&
                         !field.text.includes("/") && ![".", ".."].includes(field.text)
            }
        }
    }
    Connections {
        function onCreatingDirectoryChanged() {
            if (!dialog.saving || dialog.destination.creatingDirectory)
                return;
            dialog.saving = false;
            if (!dialog.destination.creationError.length)
                dialog.close();
        }
        target: dialog.destination
    }
    FilenamePastePolicy {
        id: paste
        target: field
        plainText: true
    }
}
