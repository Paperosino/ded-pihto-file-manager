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
    property Item returnFocusItem
    property bool acceptedChoice: false
    // REQ-A11Y-016: a conflict asks for a decision, so it is named as an alert.
    readonly property string accessibleName: qsTr("Choose an application")
    signal choose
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
    header: Label {
        text: qsTr("Choose an application")
        font.pixelSize: Theme.fontDialogTitle
        color: Theme.mOnSurface
        padding: Theme.dialogInset
        bottomPadding: Theme.padM
    }
    contentItem: Label {
        //: %1 is a displayed file or folder name.
        text: dialog.foreignOwner ? qsTr(
                                        "The file \"%1\" belongs to another user (UID %2). Open it in an application you trust only after confirming with the owner.").arg(
                                        Format.displayName(dialog.fileName)).arg(dialog.ownerId) :
                                    //: %1 is a displayed file or folder name.
                                    qsTr("The file \"%1\" may contain commands. Open it in an application you trust.").arg(
                                        Format.displayName(dialog.fileName))
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
        color: Theme.mOnSurface
    }
    footer: Item {
        implicitHeight: Theme.scaled(64)
        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: Theme.dialogInset
            anchors.rightMargin: Theme.dialogInset
            anchors.topMargin: Theme.padM
            anchors.bottomMargin: Theme.padM
            spacing: Theme.small
            Item {
                Layout.fillWidth: true
            }
            ToolbarButton {
                id: cancelButton
                onClicked: dialog.close()
                text: qsTr("Cancel")
            }
            ToolbarButton {
                onClicked: {
                    dialog.acceptedChoice = true;
                    dialog.choose();
                    dialog.close();
                }
                objectName: "riskChooseButton"
                text: qsTr("Choose")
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
