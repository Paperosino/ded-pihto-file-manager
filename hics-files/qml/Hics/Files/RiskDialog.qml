pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

Dialog {
    id: dialog
    property string fileName
    property bool foreignOwner: false
    property string ownerId
    property bool execChoice: false
    property bool launchOnly: false
    property Item returnFocusItem
    property bool acceptedChoice: false
    // REQ-A11Y-016: a conflict asks for a decision, so it is named as an alert.
    readonly property string accessibleName: dialog.executionChoice ? qsTr("Executable file") : qsTr(
                                                                          "Choose an application")
    readonly property bool executionChoice: dialog.execChoice || dialog.launchOnly
    signal choose
    signal openDocument
    signal dismiss
    onOpened: {
        acceptedChoice = false;
        cancelButton.forceActiveFocus();
    }
    onClosed: {
        if (!acceptedChoice)
            dismiss();
        if (returnFocusItem)
            returnFocusItem.forceActiveFocus();
    }
    objectName: "riskDialog"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(520, parent ? parent.width - 32 : 520)
    // While detached, wrapped labels have no final width. Size the popup
    // from its own three sections once it is attached to the overlay.
    implicitHeight: visible ? implicitHeaderHeight + implicitContentHeight + implicitFooterHeight
                              + topPadding + bottomPadding + 2 * spacing : 0
    padding: Theme.dialogInset
    modal: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    font.family: Theme.fontFamily
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusDialog
        border.width: 1
        border.color: Theme.outline
    }
    function message() {
        if (executionChoice && foreignOwner) {
            //: %1 is a displayed file or folder name, %2 is the owner UID.
            return qsTr(
                        "The file \"%1\" belongs to another user (UID %2). Launching it runs code on your behalf. Confirm with the owner before launching.").arg(
                        Format.displayName(fileName)).arg(ownerId);
        }
        if (executionChoice) {
            //: %1 is a displayed file or folder name.
            return qsTr(
                        "The file \"%1\" is executable. Launch it or open it as a document? The choice is remembered for this session.").arg(
                        Format.displayName(fileName));
        }
        if (foreignOwner) {
            //: %1 is a displayed file or folder name, %2 is the owner UID.
            return qsTr(
                        "The file \"%1\" belongs to another user (UID %2). Open it in an application you trust only after confirming with the owner.").arg(
                        Format.displayName(fileName)).arg(ownerId);
        }
        //: %1 is a displayed file or folder name.
        return qsTr(
                    "The file \"%1\" may contain commands. Open it in an application you trust.").arg(
                    Format.displayName(fileName));
    }
    header: Label {
        text: dialog.executionChoice ? qsTr("Executable file") : qsTr("Choose an application")
        wrapMode: Text.Wrap
        font.pixelSize: Theme.fontDialogTitle
        color: Theme.mOnSurface
        padding: Theme.dialogInset
        bottomPadding: Theme.padM
    }
    contentItem: Label {
        text: dialog.message()
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
        color: Theme.mOnSurface
    }
    footer: Item {
        implicitHeight: Math.max(Theme.scaled(64), actions.implicitHeight + 2 * Theme.padM)
        RowLayout {
            id: actions
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            anchors.leftMargin: Theme.dialogInset
            anchors.rightMargin: Theme.dialogInset
            spacing: Theme.small
            Item {
                Layout.fillWidth: true
            }
            DialogActionButton {
                id: cancelButton
                onClicked: dialog.close()
                text: qsTr("Cancel")
            }
            DialogActionButton {
                visible: dialog.execChoice
                onClicked: {
                    dialog.acceptedChoice = true;
                    dialog.openDocument();
                    dialog.close();
                }
                objectName: "riskOpenButton"
                text: qsTr("Open")
            }
            DialogActionButton {
                onClicked: {
                    dialog.acceptedChoice = true;
                    dialog.choose();
                    dialog.close();
                }
                objectName: "riskChooseButton"
                text: dialog.executionChoice ? qsTr("Launch") : qsTr("Choose")
            }
        }
    }
    enter: Transition {
        NumberAnimation {
            property: "opacity"
            from: 0
            to: 1
            duration: Motion.popupEffectsDuration
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Motion.popupEffectsCurve
        }
    }
    exit: Transition {
        NumberAnimation {
            property: "opacity"
            from: 1
            to: 0
            duration: Motion.popupEffectsDuration
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Motion.popupEffectsCurve
        }
    }
}
