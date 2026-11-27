pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
Dialog {
    id: dialog
    objectName: "copyDialog"
    title: qsTr("Копировать в каталог")
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(720, parent ? parent.width - 32 : 720)
    padding: 24
    modal: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    property Item returnFocusItem
    property string sourcesJson: "[]"
    property bool cancelling: false
    property alias reportJob: job
    signal reportRequested()
    signal directoryChanged(string directory)
    property bool pathEdited: false
    property bool creatingTarget: false
    readonly property bool canBrowse: choosingTarget && report.phase !== 6
    readonly property bool choosingTarget: !job.busy && !destination.creatingDirectory && !creatingTarget
    readonly property var report: job.snapshot.length ? JSON.parse(job.snapshot) : ({checkedSources: 0, pauseStatus: "running", currentSpeedBps: null, currentEtaSeconds: null, currentStalled: false, currentBytes: "0", currentTotalBytes: null, currentStage: "preparing", requiredBytes: null, availableBytes: null, spaceWarning: "", phase: 0, total: 0, processed: 0, copied: 0, failed: 0, warnings: 0, bytes: "0", current: "", error: "", rows: [], truncated: false})
    function speedText(bytesPerSecond) {
        if (!isFinite(bytesPerSecond) || bytesPerSecond <= 0) return qsTr("неизвестно")
        if (bytesPerSecond >= 1048576) return qsTr("%1 МиБ/с").arg((bytesPerSecond / 1048576).toLocaleString(Qt.locale(), "f", 1))
        if (bytesPerSecond >= 1024) return qsTr("%1 КиБ/с").arg((bytesPerSecond / 1024).toLocaleString(Qt.locale(), "f", 1))
        return qsTr("%1 Б/с").arg(bytesPerSecond.toLocaleString(Qt.locale(), "f", 1))
    }
    function setWatchActivity(state) { if (destination) destination.setWatchActivity(state) }
    function showFor(sources, initialTarget) {
        if (!job.busy && !destination.creatingDirectory) {
            creatingTarget = false; keepBoth.checked = false; destination.clearCreationError()
            job.reset(); cancelling = false; sourcesJson = sources
            pathEdited = false; path.text = initialTarget; destination.openDirectory(initialTarget)
        }
        open()
    }
    onOpened: path.forceActiveFocus()
    onClosed: { creatingTarget = false; destination.stopWatching(); job.cancel(); if (returnFocusItem) returnFocusItem.forceActiveFocus() }
    CopyJob { id: job; objectName: "copyJob"; onDirectoryChanged: directory => dialog.directoryChanged(directory) }
    FolderModel {
        id: destination
        objectName: "copyDestinationModel"
        onLocationChanged: if (!dialog.pathEdited) path.text = location
        onCreatingDirectoryChanged: {
            if (!creatingDirectory && dialog.visible && dialog.creatingTarget && creationError.length)
                Qt.callLater(() => {
                    if (!destination.creatingDirectory && dialog.visible && dialog.creatingTarget && destination.creationError.length)
                        targetName.forceActiveFocus()
                })
        }
        onDirectoryCreated: row => {
            if (dialog.visible && dialog.creatingTarget) {
                dialog.creatingTarget = false; dialog.pathEdited = false
                destination.openRow(row); path.forceActiveFocus()
            }
        }
    }
    background: Rectangle { color: Theme.surfaceContainerHigh; radius: 28; border.color: Theme.outlineVariant; border.width: 1 }
    header: Label { text: dialog.title; font.family: Theme.fontFamily; font.pixelSize: 24; color: Theme.mOnSurface; padding: 24; bottomPadding: 12 }
    contentItem: ScrollView {
        id: scroll
        objectName: "copyScroll"
        implicitHeight: Math.min(contents.implicitHeight, Math.max(80, dialog.parent ? dialog.parent.height - (dialog.header ? dialog.header.implicitHeight : 0) - (dialog.footer ? dialog.footer.implicitHeight : 0) - dialog.topPadding - dialog.bottomPadding - 32 : 460))
        contentWidth: availableWidth
        clip: true
        ColumnLayout {
            id: contents
            width: scroll.availableWidth
            spacing: Theme.small
            Label { Layout.fillWidth: true; text: qsTr("Выделено: %1").arg(dialog.sourcesJson.length ? JSON.parse(dialog.sourcesJson).length : 0); color: Theme.mOnSurface; wrapMode: Text.Wrap }
            Label { Layout.fillWidth: true; visible: !dialog.sourcesJson.length; text: qsTr("Не удалось зафиксировать выделение. Обновите каталог или уменьшите число выбранных элементов: не более 10 000 элементов и 4 МиБ данных за запуск."); color: Theme.error; wrapMode: Text.Wrap }
            Label { Layout.fillWidth: true; visible: dialog.report.phase === 0; text: qsTr("Копируются файлы, папки и символические ссылки. Существующие объекты не перезаписываются."); color: Theme.mOnSurfaceVariant; wrapMode: Text.Wrap }
            Label { text: qsTr("Каталог назначения"); color: Theme.mOnSurfaceVariant }
            RowLayout {
                Layout.fillWidth: true
                TextField {
                    id: path
                    objectName: "copyDestinationPath"
                    Layout.fillWidth: true
                    Layout.minimumWidth: 80
                    enabled: dialog.canBrowse
                    selectByMouse: true
                    color: Theme.mOnSurface
                    selectionColor: Theme.primaryContainer
                    selectedTextColor: Theme.mOnPrimaryContainer
                    Accessible.name: qsTr("Каталог назначения")
                    onTextEdited: dialog.pathEdited = true
                    background: Rectangle { color: Theme.surfaceContainer; radius: Theme.radiusSmall; border.width: path.activeFocus ? 2 : 1; border.color: path.activeFocus ? Theme.primary : Theme.outlineVariant }
                    onAccepted: if (!inputMethodComposing) { dialog.pathEdited = false; destination.openDirectory(text) }
                }
                ToolbarButton { text: qsTr("Перейти"); symbol: "arrow_forward"; compact: true; enabled: dialog.canBrowse && path.text.length > 0; onClicked: { dialog.pathEdited = false; destination.openDirectory(path.text) } }
                ToolbarButton { text: qsTr("На уровень выше"); symbol: "arrow_upward"; compact: true; enabled: dialog.canBrowse && !destination.busy; onClicked: { dialog.pathEdited = false; destination.goUp() } }
                ToolbarButton { text: qsTr("Домашний каталог"); symbol: "home"; compact: true; enabled: dialog.canBrowse; onClicked: { dialog.pathEdited = false; destination.goHome() } }
            }
            Flow {
                Layout.fillWidth: true
                spacing: Theme.small
                ToolbarButton {
                    objectName: "copyNewFolder"
                    text: qsTr("Создать папку здесь")
                    symbol: "create_new_folder"
                    visible: dialog.report.phase < 2
                    enabled: dialog.canBrowse && !destination.busy && !dialog.pathEdited && !destination.error.length
                    onClicked: { destination.clearCreationError(); targetName.clear(); dialog.creatingTarget = true; targetName.forceActiveFocus() }
                }
                ToolbarButton {
                    id: keepBoth
                    objectName: "copyKeepBoth"
                    text: qsTr("Сохранять оба")
                    symbol: checked ? "check" : ""
                    checkable: true
                    enabled: dialog.choosingTarget && dialog.report.phase !== 6
                    visible: dialog.report.phase !== 6
                    Accessible.description: qsTr("При совпадении имени добавлять номер перед расширением для всех файлов этого задания. Существующие файлы не изменяются.")
                }
            }
            ColumnLayout {
                Layout.fillWidth: true
                visible: dialog.creatingTarget
                Label { Layout.fillWidth: true; text: qsTr("Новая папка в %1").arg(destination.location); textFormat: Text.PlainText; wrapMode: Text.Wrap; color: Theme.mOnSurfaceVariant }
                TextField {
                    id: targetName
                    objectName: "copyNewFolderName"
                    Layout.fillWidth: true
                    enabled: !destination.creatingDirectory && !destination.busy
                    selectByMouse: true
                    placeholderText: qsTr("Имя новой папки")
                    Accessible.name: placeholderText
                    color: Theme.mOnSurface
                    selectionColor: Theme.primaryContainer
                    selectedTextColor: Theme.mOnPrimaryContainer
                    background: Rectangle { color: Theme.surfaceContainer; radius: Theme.radiusSmall; border.width: targetName.activeFocus ? 2 : 1; border.color: targetName.activeFocus ? Theme.primary : Theme.outlineVariant }
                    onAccepted: if (!inputMethodComposing && !destination.busy && !destination.creatingDirectory) destination.createDirectory(text)
                    Keys.onEscapePressed: event => {
                        if (!inputMethodComposing && !destination.creatingDirectory) {
                            dialog.creatingTarget = false; destination.clearCreationError(); path.forceActiveFocus()
                        }
                        event.accepted = true
                    }
                }
                RowLayout {
                    ToolbarButton { objectName: "copyCreateFolder"; text: destination.creatingDirectory ? qsTr("Создание…") : qsTr("Создать"); enabled: !destination.creatingDirectory && !destination.busy && !targetName.inputMethodComposing; onClicked: destination.createDirectory(targetName.text) }
                    ToolbarButton { text: qsTr("Отменить ввод"); enabled: !destination.creatingDirectory; onClicked: { dialog.creatingTarget = false; destination.clearCreationError(); path.forceActiveFocus() } }
                }
                Label { Layout.fillWidth: true; visible: destination.creationError.length > 0; text: destination.creationError; textFormat: Text.PlainText; wrapMode: Text.Wrap; color: Theme.error; Accessible.role: Accessible.AlertMessage }
            }
            Label { Layout.fillWidth: true; visible: destination.watchMechanism === "polling"; text: qsTr("Автообновление каталога: опрос"); color: Theme.mOnSurfaceVariant; textFormat: Text.PlainText }
            Label { Layout.fillWidth: true; visible: destination.watchError.length > 0; text: destination.watchError; textFormat: Text.PlainText; color: Theme.error; wrapMode: Text.Wrap; Accessible.role: Accessible.AlertMessage }
            Label { Layout.fillWidth: true; visible: destination.error.length > 0; text: destination.error; textFormat: Text.PlainText; color: Theme.error; wrapMode: Text.Wrap }
            ListView {
                id: folders
                objectName: "copyFolderList"
                Layout.fillWidth: true
                Layout.preferredHeight: 140
                visible: !job.busy && dialog.report.phase < 2
                clip: true
                model: destination
                ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                delegate: ItemDelegate {
                    id: entry
                    required property int index
                    objectName: "copyDestinationRow-" + index
                    required property string name
                    required property string entryUri
                    required property bool isDirectory
                    width: folders.width
                    height: 40
                    enabled: isDirectory && !destination.busy && dialog.canBrowse
                    Accessible.name: name
                    onClicked: { dialog.pathEdited = false; destination.openDirectory(entryUri) }
                    background: Rectangle { color: entry.down ? Theme.primaryContainer : entry.hovered ? Theme.surfaceContainerHighest : "transparent"; radius: Theme.radiusSmall; border.width: entry.activeFocus ? 2 : 0; border.color: Theme.primary }
                    contentItem: RowLayout {
                        MaterialIcon { symbol: entry.isDirectory ? "folder" : "draft"; opacity: entry.enabled ? 1 : 0.38 }
                        Text { Layout.fillWidth: true; text: entry.name; textFormat: Text.PlainText; elide: Text.ElideRight; color: Theme.mOnSurface; opacity: entry.enabled ? 1 : 0.38; font.family: Theme.fontFamily }
                    }
                }
            }
            Label {
                Layout.fillWidth: true
                visible: dialog.report.phase > 0
                objectName: "copyPhaseLabel"
                text: dialog.cancelling && job.busy ? qsTr("Отмена…") : job.busy && job.pauseRequested ? (dialog.report.pauseStatus === "paused" ? qsTr("Приостановлено") : qsTr("Приостановка… Текущий шаг завершается.")) : ["", qsTr("Проверка источников и назначения…"), qsTr("Копирование…"), dialog.report.failed > 0 ? qsTr("Завершено с ошибками") : qsTr("Копирование завершено"), qsTr("Отменено. Завершённые копии сохранены."), qsTr("Операции остановлены"), qsTr("Ожидается подтверждение")][dialog.report.phase]
                color: dialog.report.failed > 0 || dialog.report.phase === 5 ? Theme.error : Theme.mOnSurface
                wrapMode: Text.Wrap
                Accessible.role: Accessible.StaticText
            }
            Rectangle {
                Layout.fillWidth: true; height: 4; radius: 2; color: Theme.surfaceContainer
                visible: job.busy
                Rectangle { height: parent.height; radius: 2; color: Theme.primary; width: parent.width * (dialog.report.phase === 1 ? (dialog.report.checkedSources || 0) : dialog.report.processed) / Math.max(1, dialog.report.total) }
            }
            Label { objectName: "copyPreflightProgress"; Layout.fillWidth: true; visible: job.busy && dialog.report.phase === 1; text: qsTr("Проверено источников: %1 из %2").arg(dialog.report.checkedSources || 0).arg(dialog.report.total); color: Theme.mOnSurfaceVariant; wrapMode: Text.Wrap }
            Label { Layout.fillWidth: true; visible: dialog.report.phase > 0 && dialog.report.phase !== 1 && dialog.report.phase !== 6; text: qsTr("Обработано %1 из %2 · Скопировано %3 · Ошибок %4 · Предупреждений %5 · %6 байт").arg(dialog.report.processed).arg(dialog.report.total).arg(dialog.report.copied).arg(dialog.report.failed).arg(dialog.report.warnings).arg(dialog.report.bytes); color: Theme.mOnSurfaceVariant; wrapMode: Text.Wrap }
            Label {
                objectName: "copyTransferProgress"
                Layout.fillWidth: true
                visible: job.busy && dialog.report.phase === 2
                text: dialog.report.currentIsTree ? qsTr("Копирование содержимого папки и сохранение метаданных… Подробный прогресс дерева пока недоступен.") : dialog.report.currentStage === "finalizing"
                    ? qsTr("Данные подготовлены · Проверка и сохранение результата…")
                    : dialog.report.currentTotalBytes !== null && dialog.report.currentTotalBytes !== undefined
                        ? qsTr("Текущий файл: подготовлено %1 из %2 байт").arg(dialog.report.currentBytes || "0").arg(dialog.report.currentTotalBytes)
                        : qsTr("Подготовка текущего файла…")
                color: Theme.mOnSurfaceVariant
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
            }
            Rectangle {
                objectName: "copyTransferBar"
                Layout.fillWidth: true
                height: 4
                radius: 2
                color: Theme.surfaceContainer
                visible: job.busy && dialog.report.phase === 2 && dialog.report.currentStage === "data" && Number(dialog.report.currentTotalBytes) > 0
                Rectangle {
                    height: parent.height
                    radius: parent.radius
                    color: Theme.primary
                    width: parent.width * (Number(dialog.report.currentTotalBytes) > 0 ? Math.max(0, Math.min(1, Number(dialog.report.currentBytes || "0") / Number(dialog.report.currentTotalBytes))) : 0)
                }
            }
            Label {
                id: estimateLabel
                objectName: "copyTransferEstimate"
                Layout.fillWidth: true
                visible: job.busy && !dialog.cancelling && !job.pauseRequested && dialog.report.pauseStatus !== "paused" && dialog.report.phase === 2 && dialog.report.currentStage === "data"
                    && (dialog.report.currentStalled || Number(dialog.report.currentSpeedBps) > 0)
                text: dialog.report.currentStalled ? qsTr("Ожидание данных… Оценка времени недоступна.")
                    : qsTr("Темп подготовки: %1").arg(dialog.speedText(Number(dialog.report.currentSpeedBps)))
                        + (dialog.report.currentEtaSeconds > 0 ? qsTr(" · Текущий файл: ещё около %1 с").arg(Number(dialog.report.currentEtaSeconds).toLocaleString(Qt.locale(), "f", 0)) : "")
                color: Theme.mOnSurfaceVariant
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                HoverHandler { id: estimateHover }
                Accessible.description: estimateTip.text
                ToolTip {
                    id: estimateTip
                    visible: estimateHover.hovered && estimateLabel.visible
                    delay: 700
                    width: Math.max(128, Math.min(480, dialog.width - 48))
                    text: qsTr("Оценка относится к подготовке данных текущего файла, включая разреженные участки. Проверка, сохранение метаданных и фиксация результата могут занять дополнительное время.")
                    contentItem: Label { text: estimateTip.text; textFormat: Text.PlainText; wrapMode: Text.Wrap; color: Theme.mOnSurface; font.family: Theme.fontFamily }
                    background: Rectangle { color: Theme.surfaceContainerHighest; radius: Theme.radiusSmall; border.color: Theme.outlineVariant; border.width: 1 }
                    enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
                    exit: Transition { NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
                }
            }
            Label { Layout.fillWidth: true; visible: job.busy && dialog.report.current.length > 0; text: dialog.report.current; textFormat: Text.PlainText; elide: Text.ElideMiddle; color: Theme.mOnSurfaceVariant }
            Label { Layout.fillWidth: true; visible: !!dialog.report.availableBytes && dialog.report.phase !== 6; text: qsTr("Оценка данных: %1 байт · Доступно пользователю: %2 байт").arg(dialog.report.requiredBytes || qsTr("неизвестно")).arg(dialog.report.availableBytes); color: Theme.mOnSurfaceVariant; wrapMode: Text.Wrap }
            Label { objectName: "copySpaceWarning"; Layout.fillWidth: true; visible: dialog.report.phase === 6; text: dialog.report.spaceWarning || ""; textFormat: Text.PlainText; color: Theme.error; wrapMode: Text.Wrap; Accessible.role: Accessible.AlertMessage }
            Label { Layout.fillWidth: true; visible: dialog.report.error.length > 0; text: dialog.report.error; textFormat: Text.PlainText; color: Theme.error; wrapMode: Text.Wrap; Accessible.role: Accessible.AlertMessage }
            Label { Layout.fillWidth: true; visible: dialog.report.truncated; text: qsTr("Показаны первые 200 результатов. Общие счётчики включают все обработанные элементы."); color: Theme.mOnSurfaceVariant; wrapMode: Text.Wrap }
            ListView {
                id: results
                objectName: "copyResults"
                Layout.fillWidth: true
                Layout.preferredHeight: 150
                visible: dialog.report.rows.length > 0
                model: dialog.report.rows
                clip: true
                spacing: Theme.small
                ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                delegate: Column {
                    id: resultRow
                    required property var modelData
                    width: results.width
                    Label { width: parent.width; text: resultRow.modelData.name; textFormat: Text.PlainText; elide: Text.ElideRight; color: Theme.mOnSurface }
                    Label { width: parent.width; text: resultRow.modelData.detail; textFormat: Text.PlainText; wrapMode: Text.Wrap; color: resultRow.modelData.status === "error" ? Theme.error : Theme.mOnSurfaceVariant }
                }
            }
        }
    }
    footer: Item {
        implicitHeight: copyActions.implicitHeight + 24
        GridLayout {
            id: copyActions
            columns: dialog.width < 500 ? 1 : 3
            columnSpacing: Theme.small
            rowSpacing: Theme.small
            width: Math.min(implicitWidth, parent.width - 48)
            anchors.right: parent.right; anchors.rightMargin: 24; anchors.verticalCenter: parent.verticalCenter
            ToolbarButton { objectName: "copyCompletedReport"; Layout.fillWidth: true; visible: !job.busy && job.hasReport; text: qsTr("Отчёт"); onClicked: dialog.reportRequested() }
            ToolbarButton { objectName: "copyPause"; Layout.fillWidth: true; visible: job.busy && (dialog.report.phase === 1 || dialog.report.phase === 2); text: job.pauseRequested ? qsTr("Возобновить") : qsTr("Пауза"); enabled: !dialog.cancelling; onClicked: job.requestPause(!job.pauseRequested) }
            ToolbarButton { objectName: "copyStart"; Layout.fillWidth: true; text: dialog.report.phase === 6 ? qsTr("Продолжить") : qsTr("Копировать"); symbol: "content_copy"; enabled: dialog.choosingTarget && !destination.busy && path.text.length > 0 && dialog.sourcesJson.length > 2; onClicked: { dialog.cancelling = false; job.start(dialog.sourcesJson, path.text, dialog.report.phase === 6, keepBoth.checked) } }
            ToolbarButton { objectName: "copyCancel"; Layout.fillWidth: true; text: job.busy ? qsTr("Отменить") : qsTr("Закрыть"); enabled: !job.busy || !dialog.cancelling; onClicked: { if (job.busy) { dialog.cancelling = true; job.cancel() } else dialog.close() } }
        }
    }
    enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
    exit: Transition { NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Motion.popupEffectsDuration; easing.type: Easing.BezierSpline; easing.bezierCurve: Motion.popupEffectsCurve } }
}
