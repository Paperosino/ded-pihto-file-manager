pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

Dialog {
    id: dialog
    property string fileName
    property Item returnFocusItem
    signal choose
    signal dismiss
    property bool acceptedChoice: false
    objectName: "riskDialog"
    // REQ-A11Y-016: a conflict asks for a decision, so it is named as an alert.
    readonly property string accessibleName: qsTr("Choose an application")
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(520, parent ? parent.width - 32 : 520)
    padding: Theme.dialogInset
    modal: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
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
        text: qsTr("The file \"%1\" may contain commands. Open it in an application you trust.").arg(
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
                text: qsTr("Cancel")
                onClicked: dialog.close()
            }
            ToolbarButton {
                objectName: "riskChooseButton"
                text: qsTr("Choose")
                onClicked: {
                    dialog.acceptedChoice = true;
                    dialog.choose();
                    dialog.close();
                }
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
