pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

Dialog {
    id: dialog
    required property var service
    required property var folder
    readonly property var report: JSON.parse(service.archiveReview || "{}")
    readonly property string phase: report.state || ""
    readonly property bool reviewing: phase === "review"
    property string filename: ""
    property string workingUri: ""
    property bool confirmDiscard: false
    property var owner: null
    function begin(uri: string): void {
        owner = folder;
        confirmDiscard = false;
        filename = "";
        workingUri = "";
        service.archiveCommand("begin", uri);
        open();
    }
    function returned(): void {
        if (visible && !confirmDiscard && !picker.visible && !service.preparing &&
            !service.applications.length && (phase === "edit" || reviewing))
            service.archiveCommand("review", "");
    }
    onPhaseChanged: {
        if (phase === "edit") {
            filename = report.name;
            workingUri = report.uri;
            service.open(workingUri, filename, true);
        } else if (["discard", "commit", "export"].includes(phase)) {
            if (phase === "commit" && owner)
                owner.refresh();
            close();
        }
    }
    objectName: "archiveWork"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(780), parent.width - Theme.spaceL)
    height: Math.min(Theme.scaled(reviewing ? 510 : 300), parent.height - Theme.spaceL)
    padding: Theme.spaceL
    modal: true
    closePolicy: Popup.NoAutoClose
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        border.color: Theme.outline
        radius: Theme.radiusDialog
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceM
        Label {
            Layout.fillWidth: true
            color: Theme.onSurface
            font.pixelSize: Theme.fontHeadline
            textFormat: Text.PlainText
            elide: Text.ElideMiddle
            FullTextHint {}
            text: dialog.filename || qsTr("Edit ZIP member")
        }
        Label {
            objectName: "archiveWorkingNotice"
            Layout.fillWidth: true
            visible: !!dialog.workingUri
            color: Theme.primary
            font.bold: true
            wrapMode: Text.Wrap
            text: qsTr("Working copy · Changes are not in the ZIP yet")
        }
        Label {
            objectName: "archiveEditStatus"
            Layout.fillWidth: true
            color: Theme.onSurface
            wrapMode: Text.Wrap
            text: dialog.confirmDiscard ? qsTr("Discard the working copy and all unsaved changes?") :
                  dialog.phase === "busy" ? qsTr("Processing the private copy…") :
                  dialog.phase === "error" ? qsTr("Cannot edit this entry. Choose a regular file in a supported local ZIP.") :
                  dialog.phase === "retry" ? qsTr("Cannot read the working copy. Finish saving in the editor and try again.") :
                  dialog.report.exportFailed ? qsTr("Cannot save here. Choose another folder. Existing files are not replaced.") :
                  dialog.report.conflict ? qsTr("The archive changed. Save a separate copy to keep your edits.") :
                  dialog.report.failed ? qsTr("Replacement failed. Check the latest changes or save a separate copy.") :
                  !dialog.reviewing ? qsTr("Save in the external editor, then return here to review changes.") :
                  !dialog.report.changed ? qsTr("No changes to the working copy.") :
                  //: %1 and %2 are byte counts. %3 is a zero-based byte offset.
                  qsTr("Before %1 bytes · After %2 bytes · Preview around first difference at byte %3").arg(dialog.report.old).arg(dialog.report.new).arg(dialog.report.offset)
        }
        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            visible: dialog.reviewing && !dialog.confirmDiscard
            Repeater {
                model: [qsTr("Original"), qsTr("Edited copy")]
                delegate: ColumnLayout {
                    id: pane
                    required property int index
                    required property string modelData
                    Layout.fillWidth: true
                    Layout.preferredWidth: 1
                    Layout.fillHeight: true
                    Label {
                        text: pane.modelData
                        color: Theme.primary
                    }
                    Rectangle {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        color: Theme.surface
                        radius: Theme.radiusDialog
                        Flickable {
                            id: preview
                            anchors.fill: parent
                            anchors.margins: Theme.spaceM
                            clip: true
                            contentHeight: snippet.height
                            contentWidth: width
                            ScrollBar.vertical: ScrollBar {}
                            Label {
                                id: snippet
                                onTextChanged: {
                                    preview.cancelFlick();
                                    preview.contentY = preview.originY;
                                }
                                objectName: pane.index ? "archiveAfter" : "archiveBefore"
                                width: preview.width
                                color: Theme.onSurface
                                wrapMode: Text.WrapAnywhere
                                textFormat: Text.PlainText
                                text: (pane.index ? dialog.report.after : dialog.report.before) || ""
                            }
                        }
                    }
                }
            }
        }
        Item { Layout.fillHeight: true; visible: !dialog.reviewing || dialog.confirmDiscard }
        Flow {
            Layout.fillWidth: true
            spacing: Theme.spaceXS
            enabled: dialog.phase !== "busy"
            ToolbarButton {
                onClicked: {
                    if (dialog.phase === "error")
                        dialog.close();
                    else if (dialog.confirmDiscard)
                        dialog.service.archiveCommand("discard", "");
                    else
                        dialog.confirmDiscard = true;
                }
                destructive: dialog.confirmDiscard
                text: dialog.phase === "error" ? qsTr("Close") : qsTr("Discard copy")
            }
            ToolbarButton {
                onClicked: dialog.confirmDiscard = false
                visible: dialog.confirmDiscard
                text: qsTr("Back")
            }
            ToolbarButton {
                onClicked: dialog.service.open(dialog.workingUri, dialog.filename, true)
                visible: !dialog.confirmDiscard && !!dialog.workingUri
                text: qsTr("Open editor…")
            }
            ToolbarButton {
                onClicked: dialog.service.archiveCommand("review", "")
                objectName: "archiveReviewChanges"
                visible: !dialog.confirmDiscard && !!dialog.workingUri
                text: qsTr("Review changes")
            }
            ToolbarButton {
                onClicked: {
                    picker.startDirectory = dialog.folder.homeLocation();
                    picker.open();
                }
                objectName: "archiveSaveCopy"
                visible: dialog.reviewing && !dialog.confirmDiscard
                text: qsTr("Save a copy…")
            }
            ToolbarButton {
                onClicked: dialog.service.archiveCommand("commit", "")
                objectName: "archiveCommitEdit"
                highlighted: true
                visible: dialog.reviewing && !dialog.confirmDiscard && !!dialog.report.changed && !dialog.report.conflict
                text: qsTr("Replace in ZIP")
                symbol: "save"
            }
        }
    }
    FilePicker {
        id: picker
        onPicked: (uris, sources) => dialog.service.archiveCommand("export", uris[0])
        controlPrefix: "archiveCopy"
        localOnly: true
        mode: FilePicker.SelectFolder
        accessibleName: qsTr("Save a copy…")
        confirmText: qsTr("Save here")
    }
}
