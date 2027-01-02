pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

Dialog {
    id: dialog
    property string folder: ""
    property string sources: ""
    readonly property bool running: worker.phase === 1
    readonly property var report: worker.phase === 2 ? JSON.parse(worker.updateRequests()) : null
    readonly property bool ready: !running && !pastePolicy.confirmationBlocked && !field.inputMethodComposing
    function inspect(uri: string, selected: string) {
        folder = uri;
        sources = selected;
        open();
        field.forceActiveFocus();
    }
    function run(mode: int) {
        if (ready)
            worker.checksums(folder, sources, field.text, mode);
    }
    function message(state: string): string {
        switch (state) {
        case "ok": return qsTr("Verified")
        case "missing": return qsTr("File missing")
        case "mismatch": return qsTr("Checksum mismatch")
        case "changed": return qsTr("File changed or unsupported. Check the file and verify again.")
        case "path": return qsTr("Unsafe, duplicate or unsupported file name")
        case "selection": return qsTr("Check the selection in this folder.")
        case "root": return qsTr("Open a local folder.")
        case "limit": return qsTr("Limit: 10,000 files and 1 MiB of text.")
        case "format": return qsTr("Expected SHA-256 or a UTF-8 sha256sum list up to 1 MiB.")
        default: return qsTr("Cannot read file")
        }
    }
    onClosed: {
        worker.cancel();
        pastePolicy.invalidateScope();
        field.text = "";
        sources = "";
        folder = "";
    }
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(780), (parent?.width || 0) - Theme.spaceL)
    height: Math.min(Theme.scaled(560), (parent?.height || 0) - Theme.spaceL)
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
            text: qsTr("SHA-256 checksums")
            font.bold: true
        }
        Label {
            Layout.fillWidth: true
            color: Theme.onSurfaceVariant
            textFormat: Text.PlainText
            text: Format.displayLocation(dialog.folder)
            elide: Text.ElideMiddle
            FullTextHint {}
        }
        TextField {
            id: field
            onTextEdited: if (!dialog.running) worker.cancel()
            onAccepted: if (text.trim().length) dialog.run(1)
            objectName: "shaInput"
            Layout.fillWidth: true
            Layout.minimumWidth: Theme.spaceXL
            implicitHeight: Theme.rowHeights[4]
            enabled: !dialog.running
            color: Theme.onSurface
            placeholderTextColor: Theme.onSurfaceVariant
            placeholderText: qsTr("Paste SHA-256 for one selected file or a checksum list")
            Accessible.name: placeholderText
            font.family: Theme.fontFamily
            background: Rectangle {
                radius: Theme.radiusXS
                color: Theme.surfaceContainerLow
                border.width: parent.activeFocus ? Theme.focusStrokeWidth : 1
                border.color: parent.activeFocus ? Theme.focusRingColor : Theme.outline
            }
            ContextMenu.menu: TextPasteMenu {
                editor: field
                policy: pastePolicy
            }
            FilenamePastePolicy {
                id: pastePolicy
                target: field
                plainText: true
            }
        }
        TextPasteStatus {
            policy: pastePolicy
        }
        Flow {
            Layout.fillWidth: true
            Layout.preferredHeight: implicitHeight
            ToolbarButton {
                onClicked: dialog.run(1)
                objectName: "verifySha"
                enabled: dialog.ready && field.text.trim().length > 0
                text: qsTr("Verify text")
            }
            ToolbarButton {
                onClicked: dialog.run(2)
                objectName: "verifyList"
                enabled: dialog.ready
                text: qsTr("Verify selected list")
            }
            ToolbarButton {
                onClicked: dialog.run(0)
                objectName: "makeList"
                enabled: dialog.ready
                text: qsTr("Create list from selection")
            }
        }
        Label {
            Layout.fillWidth: true
            color: dialog.report && !dialog.report.complete ? Theme.error : Theme.onSurface
            text: dialog.running ? qsTr("Reading files…") : worker.phase === 3 ? qsTr("Cannot read file")
                : !dialog.report ? "" : dialog.report.error ? dialog.message(dialog.report.error)
                //: %1 is the number of successfully processed files.
                : dialog.report.complete ? qsTr("Completed: %1").arg(dialog.report.rows.length)
                : qsTr("Some files failed verification.")
            wrapMode: Text.Wrap
            Accessible.role: Accessible.StaticText
        }
        ReviewList {
            objectName: "checksumRows"
            markCurrent: true
            Layout.fillWidth: true
            Layout.fillHeight: true
            visible: !dialog.report?.manifest
            clip: true
            model: dialog.report?.rows ?? []
            ScrollBar.vertical: ScrollBar {}
            delegate: Label {
                required property var modelData
                width: ListView.view.width - Theme.spaceL
                color: modelData.state === "ok" ? Theme.onSurface : Theme.error
                textFormat: Text.PlainText
                text: dialog.message(modelData.state) + "  —  " + modelData.path
                wrapMode: Text.WrapAnywhere
            }
        }
        DocumentScroll {
            id: outputScroll
            Layout.fillWidth: true
            Layout.fillHeight: true
            visible: !!dialog.report?.manifest
            clip: true
            TextArea {
                id: output
                objectName: "shaList"
                text: dialog.report?.manifest ?? ""
                textFormat: TextEdit.PlainText
                persistentSelection: true
                ContextMenu.menu: ReadOnlyTextMenu { editor: output }
                onTextChanged: {
                    cursorPosition = 0;
                    outputScroll.rewind();
                }
                readOnly: true
                selectByMouse: true
                color: Theme.onSurface
                selectionColor: Theme.primaryContainer
                selectedTextColor: Theme.onPrimaryContainer
                font.family: Theme.fontFamily
                Accessible.name: qsTr("Checksum list")
                background: Rectangle {
                    color: Theme.surfaceContainerLow
                    radius: Theme.radiusXS
                }
            }
        }
        RowLayout {
            DialogActionButton {
                onClicked: {
                    output.selectAll();
                    output.copy();
                }
                visible: !!dialog.report?.manifest
                text: qsTr("Copy list")
            }
            DialogActionButton {
                onClicked: dialog.running ? worker.cancel() : dialog.close()
                objectName: "closeChecksums"
                text: dialog.running ? qsTr("Cancel") : qsTr("Close")
            }
        }
    }
    FolderComparison {
        id: worker
    }
}
