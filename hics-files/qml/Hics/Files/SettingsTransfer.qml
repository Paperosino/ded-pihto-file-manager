pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

Dialog {
    id: panel
    required property SettingsCenter catalog
    objectName: "settingsTransfer"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(680), parent.width - Theme.space3XL)
    height: Math.min(implicitHeight, Theme.scaled(640), parent.height - Theme.space3XL)
    padding: Theme.spaceL
    modal: true
    closePolicy: Popup.CloseOnEscape
    readonly property int mask: (viewButton.checked ? 1 : 0) + (interaction.checked ? 2 : 0)
                               + (access.checked ? 4 : 0)
    readonly property bool available: hicsPreferences.ready && !hicsPreferences.busy
    property string preview: ""
    property string status: ""
    property bool backup: false
    property bool failed: false
    // Keep the original JSON intact for the backend's compare-before-apply check.
    function changes(): var {
        const result = [];
        for (const [field, before, after] of JSON.parse(preview || "[]")) {
            const name = field.split(".")[1];
            const key = name === "autoscroll_max_px_s" ? "scrollLimit" :
                        name.replace(/_([a-z])/g, (_, c) => c.toUpperCase());
            const rules = key === "rowRules";
            for (const id of rules ? ["age", "large", "executable"] : [key]) {
                const row = catalog.rows.find(r => r.key === id);
                const mask = rules ? catalog.bits(id) : 0;
                const from = describe(row, before, mask);
                const to = describe(row, after, mask);
                if (!rules || from !== to)
                    result.push({title: row?.title || field, from, to});
            }
        }
        return result;
    }
    function describe(row, raw, mask): string {
        if (raw == null)
            return qsTr("Default");
        if (raw === "true" || raw === "false")
            return raw === "true" ? qsTr("On") : qsTr("Off");
        const value = mask ? Number(raw) & mask : raw.startsWith('"') ? raw.slice(1, -1) : Number(raw);
        const index = row?.values?.indexOf(value) ?? -1;
        return index >= 0 && row.names ? row.names[index] : String(value);
    }
    function clearReview() {
        failed = false;
        preview = "";
        status = "";
    }
    function run(op) {
        const previous = preview;
        clearReview();
        hicsPreferences.transferSettings(op, mask, previous);
    }
    onMaskChanged: clearReview()
    onAboutToShow: clearReview()
    onOpened: viewButton.forceActiveFocus()
    onClosed: parent.Window.window.activeFileView.focusContent()
    Connections {
        target: hicsPreferences
        function onTransferFinished(operation, ok, result) {
            if (operation.startsWith("window"))
                return;
            panel.failed = !ok;
            if (!ok) {
                panel.status = result === "version" ? qsTr("Unsupported settings version")
                    : result === "missing" ? qsTr("Settings file not found")
                    : result === "empty" ? qsTr("No selected section in this file")
                    : result === "stale" ? qsTr("Settings changed. Preview again.")
                    : result === "io" ? qsTr("Could not read or write settings")
                    : qsTr("Invalid settings file");
            } else if (operation === "export") {
                //: %1 is the absolute path to the exported settings file.
                panel.status = qsTr("Exported to %1").arg(result);
            } else if (operation === "preview" || operation === "previewBackup") {
                panel.backup = operation === "previewBackup";
                if (result === "[]")
                    panel.status = qsTr("No differences");
                else
                    panel.preview = result;
            } else {
                panel.status = qsTr("Settings applied. Previous values saved for rollback.");
            }
        }
    }
    component Note: Label {
        color: Theme.mOnSurface
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontBodyMedium
        wrapMode: Text.Wrap
        textFormat: Text.PlainText
    }
    component ChangeRow: RowLayout {
        required property string title
        required property string before
        required property string after
        property bool heading: false
        spacing: Theme.spaceS
        width: body.width
        Note {
            Layout.preferredWidth: (body.width - 2 * Theme.spaceS) * 0.44
            text: parent.title
            font.weight: Font.DemiBold
        }
        Note {
            Layout.preferredWidth: (body.width - 2 * Theme.spaceS) * 0.28
            text: parent.before
            color: Theme.mOnSurfaceVariant
        }
        Note {
            Layout.preferredWidth: (body.width - 2 * Theme.spaceS) * 0.28
            text: parent.after
            font.weight: Font.DemiBold
            color: parent.heading ? Theme.mOnSurface : Theme.primary
        }
    }
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusDialog
        border.color: Theme.outline
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceS
        Note {
            Layout.fillWidth: true
            font.pixelSize: Theme.fontHeadline
            text: qsTr("Transfer settings")
        }
        ScrollView {
            id: scroll
            Layout.preferredHeight: body.implicitHeight
            Layout.fillHeight: true
            Layout.fillWidth: true
            clip: true
            contentWidth: availableWidth
            Column {
                FormFocus { viewport: scroll.contentItem }
                id: body
                width: scroll.availableWidth
                spacing: Theme.spaceS
                Note {
                    width: parent.width
                    text: qsTr("Copy settings-export.toml between configuration folders. Export replaces this file. History, servers, secrets and extension permissions are excluded.")
                }
                Flow {
                    width: parent.width
                    spacing: Theme.spaceXS
                    enabled: panel.available
                    ToolbarButton {
                        id: viewButton
                        text: qsTr("View")
                        checkable: true
                        checked: true
                    }
                    ToolbarButton {
                        id: interaction
                        text: qsTr("Interaction")
                        checkable: true
                        checked: true
                    }
                    ToolbarButton {
                        id: access
                        text: qsTr("Accessibility")
                        checkable: true
                        checked: true
                    }
                }
                Flow {
                    width: parent.width
                    spacing: Theme.spaceXS
                    enabled: panel.available && panel.mask > 0
                    ToolbarButton {
                        objectName: "profileExport"
                        text: qsTr("Export")
                        onClicked: panel.run("export")
                    }
                    ToolbarButton {
                        objectName: "profilePreview"
                        text: qsTr("Preview import")
                        onClicked: panel.run("preview")
                    }
                    ToolbarButton {
                        objectName: "profileBackup"
                        text: qsTr("Preview rollback")
                        onClicked: panel.run("previewBackup")
                    }
                }
                Note {
                    objectName: "profileStatus"
                    width: parent.width
                    text: panel.status
                    visible: text.length > 0
                    padding: Theme.spaceM
                    color: panel.failed ? Theme.onErrorContainer : Theme.onPrimaryContainer
                    Accessible.role: panel.failed ? Accessible.AlertMessage : Accessible.StaticText
                    background: Rectangle {
                        radius: Theme.radiusMedium
                        color: panel.failed ? Theme.errorContainer : Theme.primaryContainer
                    }
                }
                ChangeRow {
                    visible: !!panel.preview
                    heading: true
                    title: qsTr("Setting")
                    before: qsTr("Current")
                    after: panel.backup ? qsTr("After rollback") : qsTr("After import")
                }
                Repeater {
                    model: panel.changes()
                    delegate: ChangeRow {
                        required property var modelData
                        required property int index
                        objectName: "profileChange" + index
                        title: modelData.title
                        before: modelData.from
                        after: modelData.to
                    }
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            Item {
                Layout.fillWidth: true
            }
            ToolbarButton {
                text: qsTr("Close")
                onClicked: panel.close()
            }
            ToolbarButton {
                objectName: "profileApply"
                highlighted: true
                visible: panel.preview.length > 0
                enabled: panel.available
                text: panel.backup ? qsTr("Roll back") : qsTr("Apply")
                onClicked: panel.run(panel.backup ? "rollback" : "apply")
            }
        }
    }
}
