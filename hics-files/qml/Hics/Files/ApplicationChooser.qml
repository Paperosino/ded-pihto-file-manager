pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

Dialog {
    id: dialog
    required property FileActivation launcher
    property Item returnFocusItem
    readonly property var catalog: launcher.applications.length ? JSON.parse(launcher.applications) :
                                                                  ({})
    onOpened: {
        remember.checked = false;
        apps.currentIndex = 0;
        if (apps.count)
            apps.forceActiveFocus();
        else
            other.forceActiveFocus();
    }
    onClosed: {
        if (launcher.applications.length)
            launcher.cancel();
        if (returnFocusItem)
            returnFocusItem.forceActiveFocus();
    }
    objectName: "applicationChooser"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(500), parent ? parent.width - Theme.space3XL : 500)
    height: Math.min(Theme.scaled(300) + Math.min(apps.contentHeight, Theme.scaled(240)), parent
                     ? parent.height - Theme.space3XL : 540)
    padding: Theme.spaceL
    modal: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    title: qsTr("Open with…")
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusDialog
        border.color: Theme.outline
        border.width: 1
    }
    header: Label {
        text: dialog.title
        color: Theme.mOnSurface
        padding: Theme.spaceL
        bottomPadding: Theme.spaceXS
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontHeadline
        wrapMode: Text.Wrap
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceS
        Label {
            Layout.fillWidth: true
            color: Theme.mOnSurface
            textFormat: Text.PlainText
            text: Format.displayName(dialog.launcher.displayName) + "  ·  " + (dialog.catalog.mime
                                                                               || "")
            font.family: Theme.fontFamily
            elide: Text.ElideMiddle
            FullTextHint {}
        }
        ReviewList {
            id: apps
            Keys.onReturnPressed: if (currentItem)
                                      currentItem.click()
            Keys.onEnterPressed: if (currentItem)
                                     currentItem.click()
            Keys.onSpacePressed: if (currentItem)
                                     currentItem.click()
            onOtherKey: event => {
                if (currentItem && (event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && (
                                                                      event.modifiers
                                                                      & Qt.ShiftModifier)))) {
                    event.accepted = currentItem.showActions();
                }
            }
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            spacing: Theme.spaceXS
            activeFocusOnTab: true
            keyNavigationEnabled: true
            model: dialog.catalog.rows || []
            ScrollBar.vertical: ScrollBar {}
            delegate: ToolbarButton {
                id: handler
                required property int index
                required property var modelData
                function showActions() {
                    if (!modelData.actions.length)
                        return false;
                    actions.popup(handler, 0, handler.height);
                    return true;
                }
                onClicked: dialog.launcher.chooseApplication(index, remember.checked)
                objectName: "handler-" + modelData.id
                width: apps.width - Theme.spaceL
                textAlignment: Text.AlignLeft
                wrapText: true
                checked: ListView.isCurrentItem
                symbol: modelData.terminal ? "terminal" : "open_in_new"
                //: %1 is the application name.
                text: modelData.defaultApp ? qsTr("%1 (default)").arg(modelData.name) :
                                             modelData.name
                toolTipText: modelData.id
                TapHandler {
                    onTapped: handler.showActions()
                    acceptedButtons: Qt.RightButton
                }
                HicsMenu {
                    id: actions
                    Repeater {
                        model: handler.modelData.actions
                        delegate: MenuOption {
                            required property int index
                            required property string modelData
                            onTriggered: dialog.launcher.chooseAction(handler.index, index)
                            objectName: "desktopAction-" + index
                            text: modelData
                        }
                    }
                }
            }
        }
        ToolbarButton {
            id: remember
            objectName: "rememberHandler"
            Layout.fillWidth: true
            visible: apps.count > 0
            checkable: true
            symbol: checked ? "check" : ""
            wrapText: true
            text: qsTr("Always use the selected application for this type")
        }
        ToolbarButton {
            id: other
            onClicked: dialog.launcher.chooseApplication(-1, false)
            objectName: "otherHandler"
            Layout.fillWidth: true
            symbol: "open_in_new"
            wrapText: true
            text: qsTr("Other application…")
        }
        ToolbarButton {
            onClicked: dialog.close()
            Layout.alignment: Qt.AlignRight
            text: qsTr("Cancel")
        }
    }
}
