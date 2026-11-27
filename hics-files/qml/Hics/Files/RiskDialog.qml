pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
Dialog {
    id: dialog
    property string fileName
    property Item returnFocusItem
    signal choose()
    signal dismiss()
    property bool acceptedChoice: false
    objectName: "riskDialog"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(520, parent ? parent.width - 32 : 520)
    padding: 24
    modal: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    onOpened: { acceptedChoice = false; cancelButton.forceActiveFocus() }
    onClosed: {
        if (!acceptedChoice) dismiss()
        if (returnFocusItem) returnFocusItem.forceActiveFocus()
    }
    font.family: Theme.fontFamily
    background: Rectangle { color: Theme.surfaceContainerHigh; radius: 28; border.width: 1; border.color: Theme.outlineVariant }
    header: Label { text: qsTr("Выберите приложение"); font.pixelSize: 22; color: Theme.mOnSurface; padding: 24; bottomPadding: 12 }
    contentItem: Label {
        text: qsTr("Файл «%1» может содержать команды. Откройте его в приложении, которому доверяете.").arg(dialog.fileName)
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
        color: Theme.mOnSurface
    }
    footer: Item {
        implicitHeight: 64
        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 24
            anchors.rightMargin: 24
            anchors.topMargin: 12
            anchors.bottomMargin: 12
            spacing: Theme.small
            Item { Layout.fillWidth: true }
            ToolbarButton { id: cancelButton; text: qsTr("Отмена"); onClicked: dialog.close() }
            ToolbarButton {
                objectName: "riskChooseButton"
                text: qsTr("Выбрать")
                onClicked: { dialog.acceptedChoice = true; dialog.choose(); dialog.close() }
            }
        }
    }
    enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
    exit: Transition { NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
}
