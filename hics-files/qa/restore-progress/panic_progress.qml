import QtQuick
import Hics.Files

Window {
    id: root
    width: 160
    height: 80
    visible: true
    property int phase: 0
    property int finished: 0

    FolderModel {
        id: folder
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
        visible: folder.trashing || trash.busy || details.saving || details.aclSaving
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
                Qt.exit(0)
            }
        }
    }
    Component.onCompleted: {
        folder.openDirectory(Qt.resolvedUrl("inputs").toString())
        details.inspect(Qt.resolvedUrl("Progress.qml").toString(), "Progress.qml")
    }
}
