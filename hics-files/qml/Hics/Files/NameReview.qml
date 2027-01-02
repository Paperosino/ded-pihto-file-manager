pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

ColumnLayout {
    id: review
    readonly property var report: worker.nameReview ? JSON.parse(worker.nameReview) : null
    readonly property bool ready: !!report && !worker.savingMap
    function inspect(snapshot: string, profile: string): void {
        worker.reviewNames(snapshot, profile)
    }
    function reasons(keys: string): string {
        const labels = []
        if (keys.includes("collision")) labels.push(qsTr("Case or spelling"))
        if (keys.includes("length")) labels.push(qsTr("Length"))
        if (keys.includes("character")) labels.push(qsTr("Restricted name"))
        if (keys.includes("encoding")) labels.push(qsTr("Encoding"))
        return labels.join(" · ")
    }
    spacing: Theme.spaceXS
    CopyJob {
        id: worker
    }
    Label {
        objectName: "nameReviewSummary"
        Layout.fillWidth: true
        text: !review.report ? qsTr("Checking names…") : review.report.failed
            ? qsTr("Could not check names. The receiving system may reject them.")
            : review.report.uncertain
              //: %1 is the number of selected names at risk.
              ? qsTr("Target rules may vary. Names at risk: %1. No automatic changes.").arg(Format.number(review.report.affected))
              //: %1 is the number of selected names at risk.
              : qsTr("Names at risk: %1. No automatic changes.").arg(Format.number(review.report.affected))
        wrapMode: Text.Wrap
        color: Theme.onSurface
    }
    ReviewList {
        markCurrent: true
        id: warnings
        objectName: "nameReviewRows"
        Layout.fillWidth: true
        Layout.preferredHeight: Math.min(contentHeight, Theme.scaled(100))
        visible: count > 0
        clip: true
        model: review.report?.rows || []
        activeFocusOnTab: true
        ScrollBar.vertical: ScrollBar {}
        delegate: Label {
            required property var modelData
            objectName: "nameRiskRow"
            width: warnings.width - Theme.spaceL
            //: %1 is a filename, %2 lists portability risks.
            text: Format.pair(qsTr("%1 — %2"), "\u2068" + modelData.original + "\u2069", review.reasons(modelData.issues.join(",")))
            textFormat: Text.PlainText
            wrapMode: Text.WrapAnywhere
            color: Theme.primary
            padding: Theme.spaceXS
        }
    }
    Label {
        Layout.fillWidth: true
        visible: !!review.report && review.report.affected > warnings.count
        text: qsTr("First 100 shown. Save the map for all entries.")
        wrapMode: Text.Wrap
        color: Theme.onSurfaceVariant
    }
    ToolbarButton {
        onClicked: worker.saveNameMap()
        objectName: "saveNameMap"
        visible: !!review.report && !review.report.failed
        enabled: review.ready
        Layout.maximumWidth: review.width
        text: qsTr("Save suggested names")
        symbol: "save"
        wrapText: true
    }
    Label {
        objectName: "nameMapStatus"
        Layout.fillWidth: true
        visible: !!worker.mapStatus
        text: worker.mapStatus
        textFormat: Text.PlainText
        wrapMode: Text.WrapAnywhere
        color: Theme.onSurface
    }
}
