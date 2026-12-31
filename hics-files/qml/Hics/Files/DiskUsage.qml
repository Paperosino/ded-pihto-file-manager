pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls
import Hics.Files 1.0
import Hics.Native

Dialog {
    id: dialog
    property Item ownerPane
    property int folderIndex: 0
    property int sortIndex: 0
    property bool reversed: false
    property int offset: 0
    property var pendingHit: null
    readonly property var pageData: scanner.phase === 2 ? JSON.parse(
        scanner.usagePage(folderIndex, sortIndex, reversed, offset)) : null
    readonly property var selected: pageData?.rows[list.currentIndex] ?? null
    signal reveal(Item pane, var hit)
    function inspect(pane, root) {
        ownerPane = pane;
        folderIndex = 0;
        sortIndex = 0;
        reversed = false;
        offset = 0;
        open();
        scanner.usage(root);
    }
    function openSubtree(index) {
        folderIndex = index;
        offset = 0;
        list.forceActiveFocus();
    }
    function showSelected() {
        if (!selected?.snapshot)
            return;
        pendingHit = {parentUri: pageData.uri, snapshot: selected.snapshot};
        close();
    }
    onClosed: {
        scanner.cancel();
        if (pendingHit)
            reveal(ownerPane, pendingHit);
        pendingHit = null;
        ownerPane = null;
    }
    onPageDataChanged: {
        list.currentIndex = pageData?.rows.length ? 0 : -1;
        list.positionViewAtBeginning();
    }
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(880), (parent?.width || 0) - Theme.spaceL)
    height: Math.min(Theme.scaled(680), (parent?.height || 0) - Theme.spaceL)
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
            text: qsTr("Disk usage")
            font.bold: true
        }
        Label {
            Layout.fillWidth: true
            color: Theme.onSurface
            textFormat: Text.PlainText
            text: dialog.pageData?.uri ?? (scanner.phase === 3 ? qsTr("Cannot scan this location") : qsTr("Scanning…"))
            elide: Text.ElideMiddle
        }
        Label {
            Layout.fillWidth: true
            objectName: "usageTotals"
            color: Theme.onSurface
            //: %1 is logical size, %2 is the number of bytes allocated on disk.
            text: dialog.pageData ? qsTr("Logical %1 · On disk %2").arg(Format.dataSizeText(
                     dialog.pageData.logical)).arg(Format.dataSizeText(dialog.pageData.allocated)) : ""
            wrapMode: Text.Wrap
        }
        Label {
            Layout.fillWidth: true
            objectName: "usageWarning"
            visible: !!dialog.pageData?.missing
            color: Theme.error
            text: qsTr("Incomplete totals. Some entries could not be measured.")
            wrapMode: Text.Wrap
            Accessible.role: Accessible.AlertMessage
        }
        Label {
            Layout.fillWidth: true
            color: Theme.onSurface
            text: qsTr("File data only. Hard links count once. Shared blocks may not be freed.")
            wrapMode: Text.Wrap
        }
        RowLayout {
            Layout.fillWidth: true
            ToolbarButton {
                onClicked: dialog.openSubtree(dialog.pageData.parent)
                objectName: "usageUp"
                enabled: dialog.folderIndex > 0
                symbol: "arrow_upward"
                toolTipText: qsTr("Parent folder")
                Accessible.name: toolTipText
            }
            Repeater {
                model: [qsTr("Name"), qsTr("Logical"), qsTr("On disk")]
                delegate: ToolbarButton {
                    required property int index
                    required property string modelData
                    onClicked: {
                        dialog.reversed = checked && !dialog.reversed;
                        dialog.sortIndex = 2 - index;
                        dialog.offset = 0;
                    }
                    Layout.fillWidth: true
                    Layout.preferredWidth: index === 0 ? list.width * 0.52 - Theme.touchTargetSize : list.width * 0.24
                    objectName: "usageSort" + (2 - index)
                    checked: dialog.sortIndex === 2 - index
                    text: modelData
                    trailingSymbol: !checked ? "" : (index === 0) !== dialog.reversed ? "arrow_upward" : "arrow_downward"
                    Accessible.name: text
                }
            }
        }
        ListView {
            id: list
            Keys.onReturnPressed: {
                if (dialog.selected?.child != null)
                    dialog.openSubtree(dialog.selected.child);
                else
                    dialog.showSelected();
            }
            Keys.onPressed: event => {
                if (event.key === Qt.Key_Backspace && dialog.folderIndex > 0) {
                    event.accepted = true;
                    dialog.openSubtree(dialog.pageData.parent);
                }
            }
            Layout.fillHeight: true
            Layout.fillWidth: true
            objectName: "usageRows"
            clip: true
            activeFocusOnTab: true
            model: dialog.pageData?.rows ?? []
            Accessible.role: Accessible.List
            Accessible.name: qsTr("Disk usage")
            ScrollBar.vertical: ScrollBar {}
            delegate: ItemDelegate {
                id: row
                required property int index
                required property var modelData
                readonly property string logical: modelData.missing && modelData.logical === "0" ? "—" : Format.dataSizeText(modelData.logical)
                readonly property string allocated: modelData.missing && modelData.allocated === "0" ? "—" : Format.dataSizeText(modelData.allocated)
                //: %1 is the entry name.
                readonly property string caption: modelData.shared ? qsTr("%1 · Already counted").arg(modelData.name)
                    //: %1 is the entry name.
                    : modelData.missing ? qsTr("%1 · Incomplete").arg(modelData.name) : modelData.name
                onClicked: {
                    list.currentIndex = index;
                    list.forceActiveFocus();
                }
                onDoubleClicked: if (modelData.child != null) dialog.openSubtree(modelData.child)
                objectName: "usageRow" + index
                width: list.width
                height: Theme.touchTargetSize
                padding: 0
                highlighted: ListView.isCurrentItem
                Accessible.role: Accessible.ListItem
                //: %1 is the entry name, %2 its logical size, %3 the allocated size.
                Accessible.name: qsTr("%1 · Logical %2 · On disk %3").arg(caption).arg(logical).arg(allocated)
                Accessible.selected: highlighted
                background: Rectangle {
                    color: row.highlighted ? Theme.primaryContainer : "transparent"
                    radius: Theme.radiusSmall
                    border.width: row.highlighted && list.activeFocus ? 2 : 0
                    border.color: Theme.primary
                }
                contentItem: RowLayout {
                    Item {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        Label {
                            anchors.centerIn: parent
                            width: parent.width - Theme.spaceM
                            color: row.highlighted ? Theme.onPrimaryContainer : Theme.onSurface
                            textFormat: Text.PlainText
                            text: (row.modelData.child != null ? "› " : "") + row.caption
                            elide: Text.ElideMiddle
                        }
                        Rectangle {
                            anchors.left: parent.left
                            anchors.bottom: parent.bottom
                            anchors.bottomMargin: Theme.spaceXS
                            objectName: "usageBar" + row.index
                            width: parent.width * row.modelData.fraction
                            height: Theme.scaled(4)
                            color: Theme.primary
                        }
                    }
                    Repeater {
                        model: [row.logical, row.allocated]
                        delegate: Label {
                            required property string modelData
                            Layout.preferredWidth: list.width * 0.24
                            color: row.highlighted ? Theme.onPrimaryContainer : Theme.onSurface
                            text: modelData
                            horizontalAlignment: Text.AlignHCenter
                            elide: Text.ElideRight
                        }
                    }
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            visible: (dialog.pageData?.total ?? 0) > 100
            ToolbarButton {
                onClicked: dialog.offset -= 100
                enabled: dialog.offset > 0
                text: qsTr("Previous")
            }
            Label {
                color: Theme.onSurface
                text: (dialog.offset + 1) + " / " + (dialog.pageData?.total ?? 0)
            }
            ToolbarButton {
                onClicked: dialog.offset += 100
                enabled: dialog.offset + 100 < (dialog.pageData?.total ?? 0)
                text: qsTr("Next")
            }
        }
        Flow {
            Layout.fillWidth: true
            ToolbarButton {
                onClicked: dialog.openSubtree(dialog.selected.child)
                objectName: "usageEnter"
                enabled: dialog.selected?.child != null
                text: qsTr("Explore folder")
            }
            ToolbarButton {
                onClicked: dialog.showSelected()
                objectName: "usageReveal"
                enabled: !!dialog.selected?.snapshot
                text: qsTr("Show in folder")
            }
            ToolbarButton {
                onClicked: dialog.close()
                objectName: "usageClose"
                text: scanner.phase === 1 ? qsTr("Cancel") : qsTr("Close")
            }
        }
    }
    FolderComparison {
        id: scanner
    }
}
