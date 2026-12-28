import QtQuick
import Hics.Files

Window {
    id: root
    width: 160
    height: 80
    visible: true
    property int phase: 0
    property int finished: 0

    property bool extracting: false
    property bool loadingBranch: false
    property bool selecting: false
    StorageModel {
        id: devices
        onBusyChanged: {
            if (root.phase === 19 && !busy) {
                if (failure !== "backendUnavailable" || mountPrompt || waiting || transferRate)
                    return Qt.exit(75)
                root.finished++
            }
        }
    }
    PasteJob {
        id: paste
        onPreparedForRead: {
            if (root.phase !== 20)
                return Qt.exit(76)
            paste.accept(Qt.resolvedUrl("inputs/keep.zip").toString(), false)
        }
        onBusyChanged: {
            if (root.phase === 20 && !busy && snapshot) {
                const state = JSON.parse(snapshot)
                if (state.phase !== 5 || !state.error || prepared
                        || state.error.includes("private payload"))
                    return Qt.exit(77)
                root.finished++
            }
        }
    }
    FileActivation {
        id: activation
        onPreparingChanged: {
            if (root.phase === 17 && !preparing) {
                if (needsChoice || !preparationError.startsWith("Background task interrupted."))
                    return Qt.exit(71)
                root.finished++
            }
        }
    }
    BatchRenameModel {
        id: batch
        onBusyChanged: {
            if (root.phase === 10 && !busy && root.finished === 9) {
                if (canApply || canUndo || canRedo || undoPercent !== -1
                        || !error.startsWith("Background task interrupted."))
                    return Qt.exit(51)
                root.finished++
            }
        }
    }
    FolderModel {
        id: branch
        onTreeRowsChanged: {
            if (!root.loadingBranch)
                return
            const rows = JSON.parse(treeRowsJson())
            if (rows.length !== 1 || rows[0].loading || !rows[0].failed)
                return Qt.exit(52)
            root.loadingBranch = false
            root.finished++
        }
    }
    FolderModel {
        id: pair
        onTrashingChanged: {
            if (trashing || root.phase !== 12)
                return
            if (trashProcessed !== 1 || trashDone !== 1 || trashTotal !== 2
                    || !trashError.endsWith("trash")) {
                console.error("partial", trashProcessed, trashDone, trashTotal, trashError)
                return Qt.exit(53)
            }
            root.finished++
        }
    }
    FolderModel {
        id: folder
        onPatternFinished: status => {
            if (!root.selecting || status !== 2)
                return Qt.exit(78)
            root.selecting = false
            root.finished++
        }
        onRefreshingChanged: {
            if (root.phase === 14 && !refreshing && root.finished === 13) {
                if (manualRefreshActive || listingFailure !== "other" || !error
                        || error.includes("private payload") || totalCount !== 1)
                    return Qt.exit(64)
                root.finished++
            }
        }
        onExtractionUpdate: report => {
            const result = JSON.parse(report)
            if (!root.extracting || result.phase !== "uncertain" || result.folder || result.op)
                return Qt.exit(54)
            root.extracting = false
            root.finished++
        }
        onTrashDoneChanged: if (trashDone !== 0) Qt.exit(44)
        onTrashErrorChanged: if (trashError === "stale") Qt.exit(45)
        onTrashingChanged: {
            if (trashing || root.phase < 5)
                return
            const op = ["trash", "permanent_delete", "move"][root.phase - 5]
            if (!trashError.startsWith("The engine did not confirm the outcome.") || !trashError.endsWith(op)
                    || trashError.includes("private payload") || trashDone !== 0)
                return Qt.exit(30 + root.phase)
            root.finished++
        }
    }
    FolderModel {
        id: broken
        onBusyChanged: {
            if (root.phase === 15 && !busy) {
                if (listingActive || listingFailure !== "other"
                        || !error.startsWith("Background task interrupted."))
                    return Qt.exit(66)
                root.finished++
            }
        }
    }
    TrashModel {
        id: trash
        onRestored: Qt.exit(2)
        onBusyChanged: {
            if (!busy && root.phase > 0) {
                if (error !== "trash_worker_failed" || restoreActive || restoreStopping
                        || restoreCancelled || purgeActive || purgeCancelled)
                    Qt.exit(3)
                else
                    root.finished++
            }
        }
    }
    PropertiesModel {
        id: details
        onAnnotationStatusChanged: {
            if (root.phase === 16 && annotationStatus !== 1) {
                if (annotationStatus !== 6)
                    return Qt.exit(72)
                root.finished++
            }
        }
        onExtensionBusyChanged: {
            if (root.phase === 13 && !extensionBusy) {
                if (extensionResult !== "error" || extensions)
                    return Qt.exit(65)
                root.finished++
            }
        }
        onAclSavingChanged: {
            if (!aclSaving && root.phase === 4) {
                if (stoppingSave || !aclError || aclError.includes("private payload"))
                    Qt.exit(9)
                else
                    root.finished++
            }
        }
        onSavingChanged: {
            if (!saving && root.phase === 3) {
                if (stoppingSave || !modeError || modeError.includes("private payload"))
                    Qt.exit(4)
                else
                    root.finished++
            }
        }
    }
    Rectangle {
        id: indicator
        width: 100
        height: 10
        visible: root.extracting || batch.busy || root.loadingBranch || pair.trashing
                 || root.selecting || devices.busy || paste.busy
                 || activation.preparing || details.annotationStatus === 1
                 || broken.busy || details.extensionBusy || folder.manualRefreshActive
                 || folder.trashing || trash.busy || details.saving || details.aclSaving
    }
    Timer {
        running: true
        interval: 15000
        onTriggered: Qt.exit(10 + root.phase)
    }
    Timer {
        running: true
        repeat: true
        interval: 20
        onTriggered: {
            if (pair.busy || pair.refreshing || branch.busy || branch.refreshing)
                return
            if (root.phase === 9 && root.finished === 8 && !batch.busy) {
                if (!batch.canApply) {
                    console.error("batch", batch.error, batch.previewJson)
                    return Qt.exit(55)
                }
                root.finished++
            }
            if (root.finished !== root.phase || details.busy || folder.busy || folder.refreshing)
                return
            if (indicator.visible)
                return Qt.exit(5)
            switch (++root.phase) {
            case 1:
                trash.restore("arc024-fault", "")
                trash.cancelRestore()
                if (!indicator.visible || !trash.restoreActive || !trash.restoreStopping)
                    Qt.exit(6)
                break
            case 2:
                trash.purge("arc024-fault")
                trash.cancelPurge()
                if (!indicator.visible || !trash.purgeActive || !trash.purgeCancelled)
                    Qt.exit(7)
                break
            case 3:
                details.applyMode(details.mode === 384 ? "640" : "600")
                details.cancelSave()
                if (!indicator.visible || !details.saving || !details.stoppingSave)
                    Qt.exit(8)
                break
            case 4:
                if (!details.aclAvailable || !details.aclAccess)
                    return Qt.exit(20)
                details.applyAcl(details.aclAccess, false)
                details.cancelSave()
                if (!indicator.visible || !details.aclSaving || !details.stoppingSave)
                    Qt.exit(21)
                break
            case 5:
            case 6:
            case 7:
                folder.selectAll()
                if (folder.selectedCount !== 1)
                    return Qt.exit(42)
                if (root.phase === 5)
                    folder.trashSelection()
                else if (root.phase === 6)
                    folder.deleteSelectionPermanently()
                else
                    folder.moveSelectionTo(Qt.resolvedUrl("destination").toString())
                if (!indicator.visible || !folder.trashing || folder.trashError)
                    Qt.exit(43)
                break
            case 8:
                folder.selectAll()
                root.extracting = folder.startExtraction(folder.selectedSourcesJson(), false, "")
                if (!indicator.visible)
                    Qt.exit(56)
                break
            case 9:
                batch.begin(folder.selectedSourcesJson())
                batch.preview(JSON.stringify({pattern: "renamed"}))
                if (!indicator.visible)
                    Qt.exit(57)
                break
            case 10:
                batch.apply()
                if (!indicator.visible)
                    Qt.exit(58)
                break
            case 11: {
                branch.treeReset()
                const rows = JSON.parse(branch.treeRowsJson())
                if (rows.length !== 1 || !branch.treeExpand(rows[0].uri))
                    return Qt.exit(59)
                root.loadingBranch = JSON.parse(branch.treeRowsJson())[0].loading
                branch.treeList(rows[0].uri)
                if (!indicator.visible)
                    Qt.exit(60)
                break
            }
            case 12:
                pair.selectAll()
                pair.trashSelection()
                if (!indicator.visible || pair.trashTotal !== 2)
                    Qt.exit(61)
                break
            case 13:
                if (pair.trashDone !== 1 || pair.trashProcessed !== 1 || !pair.trashError.endsWith("trash"))
                    return Qt.exit(62)
                details.extensionRequest(-1)
                if (!indicator.visible)
                    Qt.exit(67)
                break
            case 14:
                folder.requestManualRefresh()
                if (!indicator.visible)
                    Qt.exit(68)
                break
            case 15:
                broken.openDirectory(Qt.resolvedUrl("broken").toString())
                if (!indicator.visible)
                    Qt.exit(69)
                break
            case 16:
                details.editAnnotation("comment", "not persisted")
                if (!indicator.visible)
                    Qt.exit(73)
                break
            case 17:
                activation.open(Qt.resolvedUrl("inputs/keep.zip").toString(), "keep.zip", false)
                if (!indicator.visible)
                    Qt.exit(74)
                break
            case 18:
                root.selecting = true
                folder.selectPattern("*.zip", 0, false)
                if (!indicator.visible)
                    Qt.exit(79)
                break
            case 19:
                devices.request("list", "")
                if (!indicator.visible)
                    Qt.exit(80)
                break
            case 20:
                paste.begin(Qt.resolvedUrl("destination").toString())
                if (!indicator.visible)
                    Qt.exit(81)
                break
            case 21:
                Qt.exit(0)
            }
        }
    }
    Component.onCompleted: {
        pair.openDirectory(Qt.resolvedUrl("pair").toString())
        branch.openDirectory(Qt.resolvedUrl("tree").toString())
        folder.openDirectory(Qt.resolvedUrl("inputs").toString())
        details.inspect(Qt.resolvedUrl("Progress.qml").toString(), "Progress.qml")
    }
}
