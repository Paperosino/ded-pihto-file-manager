pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native
import Hics.Motion 1.0 as HM

Dialog {
    id: center
    required property CopyDialog primary
    required property HM.MotionHost motionStage
    required property Item pane
    required property string peer
    required property var locations
    required property string places
    property var records: []
    property int serial: 0
    property int selected: 0
    property int pending: 0
    property var suspended: []
    readonly property bool extraModal: records.some(row => row.dialog !== primary && (
                                                               row.dialog.visible
                                                               || row.dialog.reportVisible))
    readonly property bool checkpointReady: records.every(row => !row.dialog.reportJob.busy
                                                                 || row.dialog.report.pauseStatus
                                                                 === "paused")
    readonly property HM.MotionValue expansion: HM.MotionValue {
        target: center.visible && !center.selected ? 1 : 0
        profile: HM.MotionProfile.Compact
    }
    readonly property HM.MotionValue entrance: HM.MotionValue {
        target: center.visible ? 1 : 0
        profile: HM.MotionProfile.Compact
    }
    readonly property Component factory: Component {
        CopyDialog {
            id: extra
            readonly property bool reportVisible: details.visible
            property bool review: false
            property int conflictsAtClose: 0
            onDirectoryChanged: directory => center.published(directory)
            onRevealPublished: (directory, sources) => {
                if (center.pane.navigateTo(directory)) {
                    close();
                    center.pane.stagePublished(directory, sources);
                }
            }
            onReportRequested: {
                review = true;
                close();
            }
            onAboutToHide: conflictsAtClose = report.phase === 0 ? Math.max(0, conflictsLeft) : 0
            onClosed: {
                if (review) {
                    review = false;
                    details.open();
                } else if (!reportJob.busy && report.phase === 0 && !conflictsAtClose) {
                    center.forget(extra);
                    destroy();
                }
            }
            objectName: "parallelCopyDialog"
            peerLocation: center.peer
            openLocations: center.locations
            placeEntries: center.places
            Connections {
                function onBusyChanged() {
                    if (extra.reportJob.busy) {
                        extra.conflictsAtClose = 0;
                        center.registerJob(extra);
                    }
                }
                target: extra.reportJob
            }
            CopyReportDialog {
                id: details
                onShowDirectory: directory => {
                    close();
                    center.pane.navigateTo(directory);
                }
                copyJob: extra.reportJob
                returnFocusItem: center.pane
            }
        }
    }
    signal published(string directory)
    // A ticket names one attempt, not a row, URL or reusable controller.
    function registerJob(dialog) {
        const previous = records.find(row => row.dialog === dialog);
        const ticket = {
            key: ++serial,
            dialog
        };
        records = records.filter(row => row !== previous).concat([ticket]);
        if (previous && selected === previous.key)
            selected = ticket.key;
    }
    function lookup(key) {
        return records.find(row => row.key === key)?.dialog ?? null;
    }
    function forget(dialog) {
        records = records.filter(row => row.dialog !== dialog);
        if (!records.length)
            close();
    }
    function present() {
        if (!records.length)
            return;
        selected = records[records.length - 1].key;
        open();
    }
    function startFor(view, sources, target, createCopies = false) {
        if (!primary.reportJob.busy && !primary.minimized) {
            primary.returnFocusItem = view;
            primary.showFor(sources, target, false, createCopies);
            return;
        }
        // Never evict a running job, a conflict draft or an unread report.
        if (records.filter(row => row.dialog !== primary).length >= 4) {
            selected = 0;
            open();
            return;
        }
        const extra = factory.createObject(center, {
                                               returnFocusItem: view
                                           });
        if (!extra)
            return;
        registerJob(extra);
        extra.showFor(sources, target, false, createCopies);
    }
    function dispatch(key, command) {
        const dialog = lookup(key);
        if (!dialog)
            return false;
        const job = dialog.reportJob;
        if (command === "details") {
            pending = key;
            close();
        } else if (command === "dismiss" && !job.busy && !dialog.visible) {
            forget(dialog);
            if (dialog !== primary)
                dialog.destroy();
            else
                dialog.minimized = false;
            selected = 0;
        } else if (!job.busy || dialog.cancelling)
            return false;
        else if (command === "cancel") {
            dialog.cancelling = true;
            job.cancel();
        } else if (command === "pause" || command === "resume")
            job.requestPause(command === "pause");
        else
            return false;
        return true;
    }
    function suspendExtras() {
        suspended = records.filter(row => row.dialog !== primary && row.dialog.reportJob.busy &&
                                          !row.dialog.reportJob.pauseRequested).map(row => row.key);
        suspended.forEach(key => dispatch(key, "pause"));
    }
    function resumeExtras() {
        suspended.forEach(key => dispatch(key, "resume"));
        suspended = [];
    }
    Component.onCompleted: {
        motionStage.track(entrance);
        motionStage.track(expansion);
    }
    onClosed: {
        const dialog = lookup(pending);
        pending = 0;
        if (dialog) {
            dialog.returnFocusItem = pane;
            dialog.open();
        }
    }
    objectName: "operationCenter"
    parent: Overlay.overlay
    anchors.centerIn: parent
    modal: true
    width: Math.min(640, parent.width - Theme.spaceM * 2)
    height: Math.min(parent.height - Theme.spaceM * 2, 280 + 320 * expansion.value)
    title: qsTranslate("HicsFileManager", "File operations")
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.blobLargeRadius
        border.color: Theme.outline
    }
    header: Label {
        padding: Theme.spaceM
        color: Theme.onSurface
        text: center.title
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontNormal
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceXS
        transform: Translate {
            y: Theme.spaceM * (1 - center.entrance.value)
        }
        ListView {
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            spacing: Theme.spaceXS
            model: center.visible ? center.records.filter(row => !center.selected || row.key
                                                                 === center.selected) : []
            ScrollBar.vertical: ScrollBar {}
            delegate: Rectangle {
                id: card
                required property var modelData
                readonly property int ticket: modelData.key
                readonly property var owner: modelData.dialog
                readonly property bool running: !!owner?.reportJob.busy
                readonly property bool retry: !!owner && !running && (owner.report.failed > 0
                                                                      || owner.report.phase === 5)
                objectName: "operationCard" + ticket
                width: ListView.view.width
                height: body.implicitHeight + 2 * Theme.spaceS
                color: Theme.surfaceContainerLow
                radius: Theme.radiusMedium
                ColumnLayout {
                    id: body
                    anchors.fill: parent
                    anchors.margins: Theme.spaceS
                    Label {
                        Layout.fillWidth: true
                        textFormat: Text.PlainText
                        color: Theme.onSurface
                        wrapMode: Text.Wrap
                        text: "#" + card.ticket + " · " + (card.owner?.conflictsAtClose ? qsTranslate(
                                                                                              "CopyDialog",
                                                                                              "Name conflicts if copied now: %n",
                                                                                              "", card.owner.conflictsAtClose) :
                                                                                          card.owner
                                                                                          ?.phaseText
                                                                                          || qsTranslate(
                                                                                              "HicsFileManager",
                                                                                              "Copy"))
                    }
                    Label {
                        Layout.fillWidth: true
                        textFormat: Text.PlainText
                        color: Theme.onSurfaceVariant
                        elide: Text.ElideMiddle
                        text: card.owner?.report.current || card.owner?.report.error || ""
                        visible: text.length > 0
                    }
                    Flow {
                        Layout.fillWidth: true
                        spacing: Theme.spaceXS
                        ToolbarButton {
                            onClicked: center.dispatch(card.ticket, "details")
                            objectName: "operationDetails" + card.ticket
                            text: card.retry ? qsTranslate("HicsFileManager", "Retry") : qsTranslate(
                                                   "HicsFileManager", "Show details")
                            symbol: card.retry ? "refresh" : "info"
                        }
                        ToolbarButton {
                            readonly property bool requested: !!card.owner?.reportJob.pauseRequested
                            onClicked: center.dispatch(card.ticket, requested ? "resume" : "pause")
                            objectName: "operationPause" + card.ticket
                            visible: card.running
                            enabled: !card.owner?.cancelling
                            text: requested ? qsTranslate("CopyDialog", "Resume") : qsTranslate(
                                                  "CopyDialog", "Pause")
                            symbol: requested ? "play_arrow" : "pause"
                        }
                        ToolbarButton {
                            onClicked: center.dispatch(card.ticket, card.running ? "cancel" :
                                                                                   "dismiss")
                            objectName: "operationCancel" + card.ticket
                            enabled: !card.running || !card.owner?.cancelling
                            text: card.running ? qsTranslate("CopyDialog", "Cancel") : qsTranslate(
                                                     "CopyDialog", "Close")
                            symbol: "close"
                        }
                    }
                }
            }
        }
        RowLayout {
            ToolbarButton {
                onClicked: center.selected = 0
                objectName: "operationExpand"
                visible: !!center.selected
                text: Format.pair(qsTranslate("HicsFileManager", "%1: %2"), center.title,
                                  Format.number(center.records.length))
                symbol: "list"
            }
            ToolbarButton {
                onClicked: center.close()
                text: qsTranslate("HicsFileManager", "Close")
                symbol: "close"
            }
        }
    }
    Connections {
        function onBusyChanged() {
            if (center.primary.reportJob.busy)
                center.registerJob(center.primary);
        }
        function onSnapshotChanged() {
            if (!center.primary.reportJob.snapshot.length && !center.primary.reportJob.busy)
                center.forget(center.primary);
        }
        target: center.primary.reportJob
    }
}
