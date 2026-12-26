pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

Dialog {
    id: dialog

    property Item returnFocusItem
    property bool loading: false
    property string rustRecord: ""
    property string nativeRecord: ""

    function describe(record: string): string {
        if (loading)
            return qsTr("Reading…");
        if (record === "!")
            return qsTr("Cannot safely display this report.");
        return record || qsTr("No report saved.");
    }
    onOpened: {
        viewport.contentY = 0;
        dismiss.forceActiveFocus(Qt.TabFocusReason);
        hicsPreferences.readCrashReports();
    }
    onAboutToShow: loading = true
    onClosed: {
        if (returnFocusItem && returnFocusItem.visible && returnFocusItem.enabled)
            returnFocusItem.forceActiveFocus(Qt.TabFocusReason);
        rustRecord = "";
        nativeRecord = "";
    }

    objectName: "crashReportsDialog"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(620), parent.width - Theme.spaceXL)
    height: Math.min(parent.height - Theme.spaceXL, titleLabel.implicitHeight + body.implicitHeight
                     + dismiss.implicitHeight + 2 * padding + 2 * Theme.spaceM + Theme.spaceXS)
    padding: Theme.spaceL
    modal: true
    closePolicy: Popup.CloseOnEscape
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusDialog
        border.color: Theme.outline
    }
    contentItem: ColumnLayout {
        Accessible.role: Accessible.Grouping
        Accessible.name: titleLabel.text
        spacing: Theme.spaceM
        Label {
            id: titleLabel
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            text: qsTr("Crash reports")
            color: Theme.mOnSurface
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontHeadline
        }
        Flickable {
            id: viewport
            Keys.onPressed: event => {
                const end = Math.max(0, contentHeight - height);
                switch (event.key) {
                case Qt.Key_Home:
                    contentY = 0;
                    break;
                case Qt.Key_End:
                    contentY = end;
                    break;
                case Qt.Key_PageDown:
                    contentY = Math.min(end, contentY + height);
                    break;
                case Qt.Key_PageUp:
                    contentY = Math.max(0, contentY - height);
                    break;
                default:
                    return;
                }
                event.accepted = true;
            }
            objectName: "reportViewport"
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            activeFocusOnTab: contentHeight > height
            contentWidth: width
            contentHeight: body.implicitHeight
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: ScrollBar {}
            ColumnLayout {
                id: body
                width: viewport.width - Theme.spaceL
                spacing: Theme.spaceL
                Label {
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    text: qsTr(
                              "Reports stay on this device. Nothing is sent. Review the data before sharing it yourself.")
                    color: Theme.mOnSurfaceVariant
                    font.family: Theme.fontFamily
                    font.pixelSize: Theme.fontBodyLarge
                }
                PropertyField {
                    onActiveFocusChanged: if (activeFocus)
                                              viewport.contentY = 0
                    objectName: "rustCrashReport"
                    Layout.fillWidth: true
                    label: qsTr("Last Rust panic")
                    value: dialog.describe(dialog.rustRecord)
                }
                PropertyField {
                    onActiveFocusChanged: if (activeFocus)
                                              viewport.contentY = Math.max(0,
                                                                           viewport.contentHeight
                                                                           - viewport.height)
                    objectName: "nativeCrashReport"
                    Layout.fillWidth: true
                    label: qsTr("Last native crash")
                    value: dialog.describe(dialog.nativeRecord)
                }
            }
        }
        ToolbarButton {
            id: dismiss
            onClicked: dialog.close()
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontBodyMedium
            Keys.forwardTo: [viewport]
            objectName: "closeCrashReports"
            Layout.alignment: Qt.AlignRight
            text: qsTr("Close")
        }
    }
    Connections {
        function onCrashReportsReady(rustReport, nativeReport) {
            if (!dialog.visible)
                return;
            dialog.rustRecord = rustReport;
            dialog.nativeRecord = nativeReport;
            dialog.loading = false;
        }
        target: hicsPreferences
    }
}
