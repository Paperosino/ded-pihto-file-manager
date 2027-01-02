pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

Dialog {
    id: dialog
    required property var view
    property var owner: null
    property string location: ""
    property var groups: []
    property int expanded: -1
    property bool stale: false
    signal filterRequested()
    signal confirmed(var capturedView, string snapshot, string location, bool rename)
    function refresh(): void {
        owner = view.activeDirectoryModel;
        location = owner.location;
        expanded = -1;
        const text = owner.projectFilesJson();
        stale = !text.length;
        groups = JSON.parse(text || "[]");
    }
    function apply(index: int, rename: bool): void {
        if (index !== expanded || stale)
            return;
        const group = groups[index];
        const fresh = owner === view.activeDirectoryModel && owner.location === location
                    ? owner.projectFilesJson() : "";
        if (!fresh || !JSON.parse(fresh).some(row => row.snapshot === group.snapshot)) {
            stale = true;
            return;
        }
        const target = view;
        const base = location;
        close();
        confirmed(target, group.snapshot, base, rename);
    }
    onOpened: refresh()
    onClosed: {
        groups = [];
        expanded = -1;
        owner = null;
    }
    objectName: "projectFiles"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(640), parent.width - Theme.spaceL)
    height: Math.min(Theme.scaled(570), parent.height - Theme.spaceL)
    padding: Theme.spaceL
    modal: true
    closePolicy: Popup.CloseOnEscape
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        border.color: Theme.outline
        radius: Theme.radiusDialog
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceM
        Label {
            Layout.fillWidth: true
            text: qsTr("Photo project groups")
            font.pixelSize: Theme.fontHeadline
            color: Theme.onSurface
            wrapMode: Text.Wrap
        }
        Label {
            Layout.fillWidth: true
            text: dialog.stale ? qsTr("Refresh the folder or filter it to at most 10,000 files.") :
                  dialog.groups.length ? qsTr("Expand a group to review its files. The folder selection stays unchanged.")
                                       : qsTr("No visible RAW, JPEG or XMP files share a base name.")
            wrapMode: Text.Wrap
            color: dialog.stale ? Theme.error : Theme.onSurfaceVariant
        }
        ListView {
            id: list
            objectName: "projectGroups"
            Layout.fillHeight: true
            Layout.fillWidth: true
            clip: true
            spacing: Theme.spaceM
            model: dialog.groups
            ScrollBar.vertical: ScrollBar {}
            delegate: Rectangle {
                id: card
                required property int index
                required property var modelData
                readonly property bool opened: dialog.expanded === index
                width: list.width - Theme.spaceM
                height: contents.implicitHeight + 2 * Theme.spaceS
                color: Theme.surfaceContainerHighest
                radius: Theme.spaceM
                ColumnLayout {
                    id: contents
                    x: Theme.spaceS
                    y: Theme.spaceS
                    width: parent.width - 2 * x
                    spacing: Theme.spaceS
                    ItemDelegate {
                        id: heading
                        onClicked: {
                            dialog.expanded = card.opened ? -1 : card.index;
                            Qt.callLater(() => list.positionViewAtIndex(card.index, ListView.Contain));
                        }
                        objectName: "projectHeading" + card.index
                        Layout.fillWidth: true
                        Layout.preferredHeight: Theme.touchTargetSize
                        text: card.modelData.label + "  ·  " + card.modelData.names.length
                        Accessible.name: text
                        Accessible.expandable: true
                        Accessible.expanded: card.opened
                        background: Rectangle {
                            color: heading.hovered || card.opened ? Theme.surface : "transparent"
                            radius: Theme.spaceM
                            border.color: heading.visualFocus ? Theme.focusRingColor : "transparent"
                        }
                        contentItem: RowLayout {
                            MaterialIcon {
                                symbol: card.opened ? "expand_more" : "chevron_right"
                                color: Theme.primary
                            }
                            Label {
                                Layout.fillWidth: true
                                text: heading.text
                                textFormat: Text.PlainText
                                elide: Text.ElideMiddle
                                FullTextHint {}
                                color: Theme.onSurface
                                font.pixelSize: Theme.fontBodyLarge
                            }
                        }
                    }
                    Label {
                        objectName: "projectMembers" + card.index
                        Layout.fillWidth: true
                        visible: card.opened
                        text: card.opened ? card.modelData.names.join("\n") : ""
                        textFormat: Text.PlainText
                        wrapMode: Text.WrapAnywhere
                        color: Theme.onSurface
                        font.pixelSize: Theme.fontBodyLarge
                    }
                    Flow {
                        Layout.fillWidth: true
                        visible: card.opened
                        enabled: !dialog.stale
                        spacing: Theme.spaceS
                        ToolbarButton {
                            onClicked: dialog.apply(card.index, false)
                            objectName: "projectCopy" + card.index
                            text: qsTr("Copy to…")
                            symbol: "file_copy"
                        }
                        ToolbarButton {
                            onClicked: dialog.apply(card.index, true)
                            objectName: "projectRename" + card.index
                            text: qsTr("Batch rename…")
                            enabled: dialog.view.writableLocation
                            symbol: "edit"
                        }
                    }
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            DialogActionButton {
                onClicked: dialog.refresh()
                text: qsTr("Refresh")
            }
            DialogActionButton {
                onClicked: {
                    dialog.close();
                    dialog.filterRequested();
                }
                objectName: "projectFilter"
                visible: dialog.stale
                symbol: "filter_list"
                text: qsTr("Filter folder")
                tonal: true
            }
            Item { Layout.fillWidth: true }
            DialogActionButton {
                onClicked: dialog.close()
                text: qsTr("Close")
            }
        }
    }
}
