pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
Dialog {
    id: dialog
    objectName: "propertiesDialog"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(560, parent ? parent.width - 32 : 560)
    padding: 24
    font.family: Theme.fontFamily
    property bool showNameBytes: false
    property Item returnFocusItem
    modal: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    function showFor(uri, name) { showNameBytes = false; metadata.inspect(uri, name); open() }
    onClosed: {
        metadata.cancel()
        if (returnFocusItem) returnFocusItem.forceActiveFocus()
    }
    onOpened: closeButton.forceActiveFocus()
    PropertiesModel { id: metadata; objectName: "propertiesModel" }
    background: Rectangle { color: Theme.surfaceContainerHigh; radius: 28; border.color: Theme.outlineVariant; border.width: 1 }
    header: Label {
        text: qsTr("Свойства")
        font.family: Theme.fontFamily
        font.pixelSize: 24
        color: Theme.mOnSurface
        padding: 24
        bottomPadding: 12
    }
    contentItem: ScrollView {
        id: scroll
        objectName: "propertiesScroll"
        implicitHeight: Math.min(fields.implicitHeight, Math.max(120, dialog.parent ? dialog.parent.height - 220 : 420))
        contentWidth: availableWidth
        clip: true
        ColumnLayout {
            id: fields
            width: scroll.availableWidth
            spacing: Theme.medium
            PropertyField { Layout.fillWidth: true; label: qsTr("Имя"); value: metadata.displayName }
            PropertyField { Layout.fillWidth: true; label: qsTr("Расположение"); value: metadata.requestedUri }
            ToolbarButton { objectName: "showNameBytes"; text: dialog.showNameBytes ? qsTr("Скрыть байты имени") : qsTr("Показать байты имени"); checkable: true; checked: dialog.showNameBytes; enabled: metadata.nameBytes.length > 0; onClicked: dialog.showNameBytes = !dialog.showNameBytes }
            PropertyField { objectName: "nameBytesField"; Layout.fillWidth: true; visible: dialog.showNameBytes; label: qsTr("Байты имени (hex)"); value: metadata.nameBytes }

            Label {
                visible: metadata.busy
                text: qsTr("Чтение свойств…")
                color: Theme.mOnSurfaceVariant
                Accessible.role: Accessible.StaticText
            }
            Label {
                Layout.fillWidth: true
                visible: metadata.error.length > 0
                text: metadata.error
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
                color: Theme.error
                Accessible.role: Accessible.AlertMessage
            }
            PropertyField {
                Layout.fillWidth: true
                visible: !metadata.busy && !metadata.error.length
                label: qsTr("Тип")
                value: [qsTr("Неизвестно"), qsTr("Папка"), qsTr("Файл"), qsTr("Символическая ссылка"), qsTr("Специальный файл")][metadata.kind]
            }
            PropertyField { Layout.fillWidth: true; visible: !metadata.busy && !metadata.error.length; label: qsTr("Размер"); value: metadata.size.length ? qsTr("%1 байт").arg(metadata.size) : qsTr("Недоступно") }
            PropertyField { Layout.fillWidth: true; visible: !metadata.busy && !metadata.error.length; label: qsTr("Права доступа"); value: metadata.permissions || qsTr("Недоступно") }
            PropertyField { Layout.fillWidth: true; visible: !metadata.busy && !metadata.error.length; label: qsTr("Владелец"); value: metadata.owner || qsTr("Недоступно") }
            PropertyField {
                Layout.fillWidth: true
                visible: !metadata.busy && !metadata.error.length
                label: qsTr("Изменён")
                value: {
                    if (!metadata.modified.length) return qsTr("Недоступно")
                    const date = new Date(Number(metadata.modified) * 1000)
                    return isNaN(date.getTime()) ? metadata.modified : date.toLocaleString(Qt.locale())
                }
            }
            Label {
                Layout.fillWidth: true
                visible: metadata.kind === 3
                text: qsTr("Показаны свойства самой ссылки, а не её цели.")
                wrapMode: Text.Wrap
                color: Theme.mOnSurfaceVariant
            }
        }
    }
    footer: Item {
        implicitHeight: 64
        ToolbarButton {
            id: closeButton
            text: qsTr("Закрыть")
            anchors.right: parent.right
            anchors.rightMargin: 24
            anchors.verticalCenter: parent.verticalCenter
            onClicked: dialog.close()
        }
    }
    enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
    exit: Transition { NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
}
