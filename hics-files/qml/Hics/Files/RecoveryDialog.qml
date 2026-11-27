pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
Dialog {
    id: dialog
    property bool hasCopyReport: false
    property bool restoringCopyReport: false
    property bool canLoadCopyReport: true
    property string copyReportLoadStatus: ""
    property bool copyReportLoadError: false
    signal loadCopyReportRequested()
    signal copyReportRequested()
    property Item returnFocusItem
    property string confirmId: ""
    function warningText(flags) {
        const reasons = []
        if (flags.xattrs_unsupported) reasons.push(qsTr("Часть расширенных атрибутов не сохранена: файловая система их не поддерживает."))
        if (flags.selinux_denied) reasons.push(qsTr("Не удалось сохранить SELinux-контекст: недостаточно прав."))
        if (flags.capabilities_denied) reasons.push(qsTr("Не удалось сохранить capabilities файла: недостаточно прав."))
        return reasons.join("\n")
    }
    objectName: "recoveryDialog"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(700, parent ? parent.width - 32 : 700)
    height: Math.min(640, parent ? parent.height - 32 : 640)
    padding: 24
    modal: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    onOpened: { confirmId = ""; recovery.refresh(); closeButton.forceActiveFocus() }
    onClosed: if (returnFocusItem) returnFocusItem.forceActiveFocus()
    font.family: Theme.fontFamily
    background: Rectangle { color: Theme.surfaceContainerHigh; radius: 28; border.width: 1; border.color: Theme.outlineVariant }
    header: Label { text: qsTr("Журнал операций"); font.pixelSize: 22; color: Theme.mOnSurface; padding: 24; bottomPadding: 12 }
    RecoveryModel { id: recovery; objectName: "recoveryModel" }
    contentItem: ColumnLayout {
        spacing: 12
        ToolbarButton { objectName: "lastCopyReportButton"; visible: dialog.hasCopyReport; text: qsTr("Отчёт о последнем копировании"); onClicked: dialog.copyReportRequested() }
        ToolbarButton { objectName: "loadSavedCopyReportButton"; visible: !dialog.hasCopyReport; enabled: dialog.canLoadCopyReport && !dialog.restoringCopyReport; text: dialog.restoringCopyReport ? qsTr("Чтение отчёта…") : qsTr("Загрузить сохранённый отчёт"); onClicked: dialog.loadCopyReportRequested() }
        Label { objectName: "savedCopyReportLoadStatus"; Layout.fillWidth: true; visible: dialog.copyReportLoadStatus.length > 0; text: dialog.copyReportLoadStatus; color: dialog.copyReportLoadError ? Theme.error : Theme.mOnSurfaceVariant; textFormat: Text.PlainText; wrapMode: Text.Wrap; maximumLineCount: 4; elide: Text.ElideRight; Accessible.name: text }
        Label { Layout.fillWidth: true; text: recovery.entries === "[]" && recovery.warnings === "[]" ? qsTr("Здесь отображаются незавершённые операции и предупреждения о сохранении метаданных.") : recovery.entries === "[]" ? qsTr("Предупреждения сохранены в истории. Проверьте перечисленные метаданные; повторного подтверждения завершённой операции не требуется.") : qsTr("Проверьте файлы самостоятельно. Подтверждение снимает блокировку операции, сохраняет историю и не означает успешное завершение. Файлы не изменяются; отмена операции не создаётся."); wrapMode: Text.Wrap; color: Theme.mOnSurface; textFormat: Text.PlainText }
        Label { Layout.fillWidth: true; visible: recovery.error.length > 0; text: recovery.error; wrapMode: Text.Wrap; color: Theme.mError; textFormat: Text.PlainText }
        Label { visible: recovery.busy; text: qsTr("Чтение и запись журнала…"); color: Theme.mOnSurface }
        ScrollView {
            id: recoveryScroll
            objectName: "recoveryScroll"
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            contentWidth: availableWidth
            ColumnLayout {
                width: recoveryScroll.availableWidth
                Repeater {
                    model: recovery.entries.length ? JSON.parse(recovery.entries) : []
                    delegate: Frame {
                        id: row
                        required property var modelData
                        Layout.fillWidth: true
                        padding: 12
                        background: Rectangle { color: Theme.surfaceContainer; radius: 12 }
                        ColumnLayout {
                            width: parent.width
                            Label { Layout.fillWidth: true; text: row.modelData.kind === "mkdir" ? qsTr("Создание папки") : row.modelData.kind === "copy" ? qsTr("Копирование файла") : row.modelData.kind === "hardlink" ? qsTr("Жёсткая ссылка") : row.modelData.kind === "directory_metadata" ? qsTr("Метаданные папки") : row.modelData.kind === "copy_symlink" ? qsTr("Копирование символической ссылки") : qsTr("Переименование"); wrapMode: Text.Wrap; color: Theme.mOnSurface; font.bold: true }
                            Label { Layout.fillWidth: true; text: row.modelData.op + "\n" + row.modelData.started + "\n" + (row.modelData.source ? row.modelData.source + "\n→ " : "") + row.modelData.target; wrapMode: Text.WrapAnywhere; textFormat: Text.PlainText; color: Theme.mOnSurface }
                            Label { Layout.fillWidth: true; text: qsTr("Записано шагов: %1. Исход не подтверждён.").arg(row.modelData.completed_steps); wrapMode: Text.Wrap; color: Theme.mOnSurfaceVariant }
                            ToolbarButton { objectName: "reviewOperationButton"; text: dialog.confirmId === row.modelData.op ? qsTr("Подтвердить проверку") : qsTr("Я проверил результат…"); enabled: !recovery.busy; onClicked: { if (dialog.confirmId === row.modelData.op) { dialog.confirmId = ""; recovery.acknowledge(row.modelData.op) } else dialog.confirmId = row.modelData.op } }
                        }
                    }
                }
                Repeater {
                    model: recovery.warnings.length ? JSON.parse(recovery.warnings) : []
                    delegate: Frame {
                        id: warningRow
                        required property var modelData
                        objectName: "copyWarningRow"
                        Layout.fillWidth: true
                        padding: 12
                        background: Rectangle { color: Theme.surfaceContainer; radius: 12 }
                        ColumnLayout {
                            width: parent.width
                            Label { Layout.fillWidth: true; text: warningRow.modelData.kind === "directory_metadata" ? qsTr("Метаданные папки сохранены с предупреждениями") : warningRow.modelData.kind === "copy_symlink" ? qsTr("Ссылка скопирована с предупреждениями") : qsTr("Скопировано с предупреждениями"); font.bold: true; wrapMode: Text.Wrap; color: Theme.mOnSurface }
                            Label { Layout.fillWidth: true; text: warningRow.modelData.target + "\n" + warningRow.modelData.completed; textFormat: Text.PlainText; wrapMode: Text.WrapAnywhere; color: Theme.mOnSurface }
                            Label { objectName: "copyWarningReasons"; Layout.fillWidth: true; text: dialog.warningText(warningRow.modelData.warnings); textFormat: Text.PlainText; wrapMode: Text.Wrap; color: Theme.mOnSurfaceVariant }
                            Label { Layout.fillWidth: true; text: warningRow.modelData.kind === "directory_metadata" ? qsTr("Операция завершена; перечисленные метаданные требуют проверки.") : warningRow.modelData.kind === "copy_symlink" ? qsTr("Текст ссылки сохранён; перечисленные метаданные требуют проверки.") : qsTr("Данные скопированы; перечисленные метаданные требуют проверки."); wrapMode: Text.Wrap; color: Theme.mOnSurface }
                        }
                    }
                }
                Label { visible: !recovery.busy && !recovery.error.length && recovery.entries === "[]" && recovery.warnings === "[]"; text: qsTr("Незавершённых операций и предупреждений нет"); color: Theme.mOnSurface }
            }
        }
    }
    footer: Item {
        implicitHeight: 64
        RowLayout {
            anchors.fill: parent; anchors.margins: 12
            ToolbarButton { text: qsTr("Обновить"); enabled: !recovery.busy; onClicked: { dialog.confirmId = ""; recovery.refresh() } }
            Item { Layout.fillWidth: true }
            ToolbarButton { id: closeButton; text: qsTr("Закрыть"); onClicked: dialog.close() }
        }
    }
    enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
    exit: Transition { NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
}
