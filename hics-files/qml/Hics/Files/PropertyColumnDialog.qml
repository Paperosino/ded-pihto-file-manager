pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

Dialog {
    id: chooser
    required property var pane
    readonly property string accessibleName: qsTr("Property column")
    property string folder: ""
    property string selected: ""
    readonly property bool custom: selected === "field:" || selected === "user."
    readonly property string key: custom ? selected + input.text : selected
    readonly property bool valid: !key || (pane.activeDirectoryModel
                                           && pane.activeDirectoryModel.propertyClass(key) >= 0)
    property bool failed: false
    function choose(id) {
        paste.invalidateScope();
        input.clear();
        selected = id;
        failed = false;
        if (custom)
            input.forceActiveFocus();
    }
    function apply() {
        if (!valid || folder !== pane.activeLocation || !pane.selectProperty(key)) {
            failed = true;
            return;
        }
        close();
    }
    function reveal(item) {
        const flick = scroll.contentItem;
        const top = item.mapToItem(flick.contentItem, 0, 0).y;
        if (top < flick.contentY)
            flick.contentY = top;
        else if (top + item.height > flick.contentY + flick.height)
            flick.contentY = Math.max(0, top + item.height - flick.height);
    }
    onAboutToShow: {
        folder = pane.activeLocation;
        const current = pane.propertyId;
        choose(current.startsWith("field:") ? "field:" : current.startsWith("user.") ? "user." :
                                                                                       current);
        if (custom)
            input.text = current.slice(selected.length);
    }
    onOpened: cancel.forceActiveFocus()
    onClosed: {
        paste.invalidateScope();
        input.clear();
        pane.forceActiveFocus();
    }
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(620), parent.width - Theme.space2XL)
    height: Math.min(implicitHeight, parent.height - Theme.space2XL)
    padding: Theme.spaceL
    modal: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    font.family: Theme.fontFamily
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusDialog
        border.color: Theme.outline
        border.width: 1
    }
    header: Label {
        text: chooser.accessibleName
        color: Theme.mOnSurface
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontHeadline
        padding: Theme.spaceL
        bottomPadding: Theme.spaceS
        wrapMode: Text.Wrap
    }
    contentItem: ScrollView {
        id: scroll
        clip: true
        contentWidth: availableWidth
        implicitHeight: choices.implicitHeight
        ColumnLayout {
            id: choices
            width: scroll.availableWidth
            spacing: Theme.spaceM
            Label {
                Layout.fillWidth: true
                color: Theme.mOnSurfaceVariant
                font.pixelSize: Theme.fontNormal
                text: qsTr("Choose an extra column for this folder.")
                wrapMode: Text.Wrap
            }
            Flow {
                Layout.fillWidth: true
                spacing: Theme.spaceS
                Repeater {
                    model: [""].concat(Object.keys(chooser.pane.propertyLabels), ["field:",
                                                                                  "user."])
                    delegate: ToolbarButton {
                        id: option
                        required property string modelData
                        onClicked: chooser.choose(modelData)
                        onActiveFocusChanged: if (activeFocus)
                                                  chooser.reveal(option)
                        objectName: "propertyOption-" + modelData
                        width: Math.min(implicitWidth, scroll.availableWidth)
                        font.pixelSize: Theme.fontNormal
                        text: chooser.pane.propertyLabels[modelData] || (modelData === "field:"
                                                                         ? qsTr("Custom field") :
                                                                           modelData === "user."
                                                                           ? qsTr("Extended attribute") :
                                                                             qsTr("Hide column"))
                        checked: chooser.selected === modelData
                    }
                }
            }
            TextField {
                id: input
                onActiveFocusChanged: if (activeFocus)
                                          Qt.callLater(chooser.reveal, input)
                onAccepted: if (applyButton.enabled) applyButton.click()
                objectName: "propertyKey"
                Layout.fillWidth: true
                Layout.preferredHeight: Theme.scaled(Theme.touchTargetSize)
                visible: chooser.custom
                ContextMenu.menu: TextPasteMenu {
                    editor: input
                    policy: paste
                }
                Accessible.name: placeholderText
                placeholderText: chooser.selected === "field:" ? qsTr("Field key, e.g. year") : qsTr(
                                                                     "Name after user., e.g. project")
                placeholderTextColor: Theme.mOnSurfaceVariant
                color: Theme.mOnSurface
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontLarger
                padding: Theme.small
                selectionColor: Theme.primaryContainer
                selectedTextColor: Theme.onSurface
                selectByMouse: true
                background: Rectangle {
                    color: Theme.surfaceContainer
                    radius: Theme.radiusSmall
                    border.width: input.activeFocus ? Theme.focusStrokeWidth : 1
                    border.color: input.activeFocus ? Theme.focusRingColor : Theme.outline
                }
            }
            TextPasteStatus {
                policy: paste
            }
            Label {
                Layout.fillWidth: true
                visible: chooser.failed || (!chooser.valid && input.text.length > 0) || chooser.selected
                         === "resolution"
                text: chooser.failed ? qsTr("Reopen the list and try again.") : chooser.selected
                                       === "resolution" ? qsTr("PNG and GIF headers only.") : qsTr(
                                                              "Invalid property name.")
                wrapMode: Text.Wrap
                color: Theme.mOnSurfaceVariant
            }
        }
    }
    footer: RowLayout {
        Item {
            Layout.fillWidth: true
        }
        DialogActionButton {
            id: cancel
            onClicked: chooser.close()
            Layout.bottomMargin: Theme.spaceM
            text: qsTr("Cancel")
        }
        DialogActionButton {
            id: applyButton
            onClicked: chooser.apply()
            objectName: "propertyApply"
            Layout.rightMargin: Theme.spaceL
            Layout.bottomMargin: Theme.spaceM
            symbol: "check"
            text: qsTr("Apply")
            enabled: chooser.valid && !chooser.pane.activeDirectoryModel.busy
                     && !input.inputMethodComposing && !paste.confirmationBlocked
        }
    }
    FilenamePastePolicy {
        id: paste
        target: input
        plainText: true
        blocked: !chooser.visible
    }
}
