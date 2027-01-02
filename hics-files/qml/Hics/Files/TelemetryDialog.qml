pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

Dialog {
    id: dialog

    property bool failed: false
    property bool dismissed: false
    readonly property bool invited: !dismissed && hicsPreferences.ready && !hicsPreferences.busy
                                    && hicsPreferences.offerTelemetry &&
                                    !hicsPreferences.telemetryDecided &&
                                    !hicsPreferences.error.length
    readonly property string disclosure: qsTr(
                                             "This version sends nothing. Local crash logging works independently of consent.\nExample local report: app version, crash site hash and uptime. The last Rust panic and last native crash are stored separately in $XDG_STATE_HOME/hics-fm/crashes (normally ~/.local/state/hics-fm/crashes) until replaced or deleted.")
    property FileView returnFocusItem
    property bool saving: false

    anchors.centerIn: parent
    closePolicy: Popup.CloseOnEscape
    height: Math.min(parent.height - Theme.spaceXL, titleLabel.implicitHeight + body.implicitHeight
                     + actions.implicitHeight + choice.implicitHeight + (failed
                                                                         ? errorLabel.implicitHeight
                                                                           + Theme.spaceM : 0)
                     + Theme.spaceM + 2 * padding + 2 * Theme.spaceM + Theme.spaceXS)
    modal: true
    objectName: "telemetryDialog"
    padding: Theme.spaceL
    parent: Overlay.overlay
    width: Math.min(Theme.scaled(620), parent.width - Theme.spaceXL)

    background: Rectangle {
        border.color: Theme.outline
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusDialog
    }
    contentItem: ColumnLayout {
        Accessible.name: titleLabel.text
        Accessible.role: Accessible.Grouping
        spacing: Theme.spaceM

        Label {
            id: titleLabel

            Layout.fillWidth: true
            color: Theme.mOnSurface
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontHeadline
            text: qsTr("Telemetry")
            wrapMode: Text.Wrap
        }
        Flickable {
            id: viewport

            Layout.fillHeight: true
            Layout.fillWidth: true
            activeFocusOnTab: contentHeight > height
            boundsBehavior: Flickable.StopAtBounds
            clip: true
            contentHeight: body.implicitHeight
            contentWidth: width
            objectName: "telemetryViewport"

            ScrollBar.vertical: ScrollBar {
                policy: viewport.contentHeight > viewport.height ? ScrollBar.AlwaysOn :
                                                                   ScrollBar.AlwaysOff
            }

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

            ColumnLayout {
                id: body

                spacing: Theme.spaceL
                width: viewport.width - Theme.spaceL

                Label {
                    Layout.fillWidth: true
                    color: Theme.mOnSurfaceVariant
                    font.family: Theme.fontFamily
                    font.pixelSize: Theme.fontBodyLarge
                    text: dialog.disclosure
                    wrapMode: Text.Wrap
                }
                Label {
                    Layout.fillWidth: true
                    color: Theme.mOnSurfaceVariant
                    font.family: Theme.fontFamily
                    font.pixelSize: Theme.fontBodyMedium
                    text: qsTr(
                              "Optional data includes a crash signature, app version, Linux distribution, kernel, Qt, compositor, display scale, locale and session duration. Paths, file names, sizes, contents, user and host names are excluded.")
                    wrapMode: Text.Wrap
                }
                Label {
                    Layout.fillWidth: true
                    color: Theme.mOnSurfaceVariant
                    font.family: Theme.fontFamily
                    font.pixelSize: Theme.fontBodyMedium
                    objectName: "telemetryRoute"
                    text: qsTr(
                              "To change your choice, open the current view menu (e.g. List) → View options → Telemetry.")
                    wrapMode: Text.Wrap
                }
            }
        }
        CheckBox {
            id: choice

            Keys.forwardTo: [viewport]
            Layout.fillWidth: true
            enabled: !dialog.saving
            focusPolicy: Qt.StrongFocus
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontBodyLarge
            implicitHeight: Math.max(Theme.touchTargetSize, contentItem.implicitHeight + topPadding
                                     + bottomPadding)
            implicitWidth: Math.max(Theme.touchTargetSize, contentItem.implicitWidth + leftPadding
                                    + rightPadding)
            objectName: "telemetryChoice"
            spacing: Theme.spaceS
            text: qsTr("Allow crash telemetry")

            contentItem: Text {
                color: choice.activeFocus || choice.hovered ? Theme.primary : Theme.onSurface
                font: choice.font
                leftPadding: choice.mirrored ? 0 : choice.indicator.width + choice.spacing
                rightPadding: choice.mirrored ? choice.indicator.width + choice.spacing : 0
                text: choice.text
                verticalAlignment: Text.AlignVCenter
                wrapMode: Text.Wrap
            }
            indicator: Rectangle {
                anchors.verticalCenter: parent.verticalCenter
                border.color: choice.activeFocus ? Theme.focusRingColor : choice.checked
                                                   || choice.hovered ? Theme.primary : Theme.outline
                border.width: choice.activeFocus ? Theme.focusStrokeWidth : 1
                color: choice.checked ? Theme.primary : Theme.surfaceContainerLow
                implicitHeight: Theme.spaceXL
                implicitWidth: Theme.spaceXL
                radius: Theme.radiusXS
                x: choice.mirrored ? choice.width - width - choice.rightPadding : choice.leftPadding

                MaterialIcon {
                    anchors.centerIn: parent
                    color: Theme.onPrimary
                    font.pixelSize: Theme.spaceXL
                    symbol: "check"
                    visible: choice.checked
                }
            }
        }
        Label {
            id: errorLabel
            Layout.fillWidth: true
            color: Theme.error
            text: qsTr("Could not save your choice. Check preferences and try again.")
            visible: dialog.failed
            wrapMode: Text.Wrap
        }
        RowLayout {
            id: actions

            Layout.alignment: Qt.AlignRight
            spacing: Theme.spaceS

            ToolbarButton {
                enabled: !dialog.saving
                objectName: "cancelTelemetry"
                text: qsTr("Cancel")

                onClicked: dialog.close()
            }
            ToolbarButton {
                enabled: !hicsPreferences.busy && !dialog.saving
                objectName: "saveTelemetry"
                text: qsTr("Save")

                onClicked: {
                    dialog.failed = false;
                    dialog.saving = true;
                    hicsPreferences.requestTelemetry(choice.checked);
                }
            }
        }
    }

    onAboutToShow: {
        dismissed = true;
        choice.checked = hicsPreferences.telemetryEnabled;
        failed = false;
        viewport.contentY = 0;
    }
    onClosed: Qt.callLater(() => {
        if (!visible && returnFocusItem && returnFocusItem.visible && returnFocusItem.enabled &&
                !returnFocusItem.externalModalOpen)
            returnFocusItem.forceActiveFocus(Qt.TabFocusReason);
    })
    onOpened: choice.forceActiveFocus(Qt.TabFocusReason)

    Connections {
        function onBusyChanged() {
            if (hicsPreferences.busy)
                return;
            if (dialog.saving) {
                dialog.saving = false;
                if (hicsPreferences.error.length) {
                    dialog.failed = true;
                    choice.checked = hicsPreferences.telemetryEnabled;
                } else {
                    dialog.close();
                }
            }
        }

        target: hicsPreferences
    }
}
