pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQml.Models
import Hics.Files 1.0
import Hics.Native

Dialog {
    id: editor
    property var owner: null
    property var rows: []
    property var presets: []
    property var chosen: null
    property var review: null
    property string payload: ""
    property string status: ""
    property string actionOutput: ""
    property bool busy: false
    property bool importing: false
    property string scheme: ""
    property int count: 0
    readonly property bool inspecting: !!review || actionOutput.length > 0

    function invalidate(): void {
        if (owner)
            owner.actionBuilder(-1, "")
        busy = false
        review = null
        actionOutput = ""
        status = ""
    }
    function request(mode: int): void {
        if (busy || !owner)
            return
        review = null
        status = ""
        actionOutput = ""
        closeAction.forceActiveFocus()
        busy = owner.actionBuilder(mode, payload)
        if (!busy)
            status = qsTr("Select 1–256 available items and reopen the editor.")
    }
    function showEditor(model: var): void {
        owner = model
        presets = JSON.parse(owner.actionPresets() || "null") || []
        rows = []
        chosen = null
        importing = false
        raw.text = ""
        titleField.text = ""
        mime.text = ""
        minimum.text = "1"
        maximum.text = "256"
        scheme = ""
        count = 0
        payload = ""
        invalidate()
        open()
        request(0)
    }
    function selectPreset(p: var): void {
        invalidate()
        importing = false
        chosen = rows.find(row => row.plugin === p.plugin && row.action === p.action) || null
        titleField.text = p.name
        mime.text = p.filter.mime || ""
        minimum.text = String(p.filter.minimum ?? 1)
        maximum.text = String(p.filter.maximum ?? 256)
        scheme = p.filter.scheme || ""
        if (!chosen)
            status = qsTr("Action unavailable for this selection.")
    }
    function checkDraft(): void {
        if (importing) {
            payload = raw.text
        } else {
            if (!chosen || !minimum.acceptableInput || !maximum.acceptableInput || !titleField.text.trim())
                return
            payload = JSON.stringify({name: titleField.text.trim(), plugin: chosen.plugin, action: chosen.action,
                filter: {mime: mime.text.trim() || null, scheme: scheme || null,
                         minimum: Number(minimum.text), maximum: Number(maximum.text)}})
        }
        request(1)
    }
    function persist(next: var): void {
        if (owner.saveActionPresets(JSON.stringify(next))) {
            presets = next
            status = qsTr("Saved actions updated.")
        } else {
            status = qsTr("Check the name and preset limits.")
        }
    }
    function respond(data: var): void {
        busy = false
        if (data.rows) {
            rows = data.rows
            count = data.count
            chosen = rows.find(row => !row.disabled) || null
            titleField.text = chosen?.title ?? ""
            if (!chosen)
                status = qsTr("Action unavailable for this selection.")
            else if (data.issues.length)
                status = qsTr("Some plugins failed verification.")
        } else if (data.entry) {
            review = data
            scroll.contentItem.contentY = 0
        } else if (data.output !== undefined) {
            closeAction.forceActiveFocus()
            actionOutput = data.output || qsTr("Completed without output.")
            scroll.contentItem.contentY = 0
        } else {
            status = qsTr("Check the selection, filters, permissions and plugin.")
        }
    }

    onClosed: {
        for (const field of [titleField, mime, minimum, maximum, raw])
            field.policy.invalidateScope()
        invalidate()
        owner = null
        payload = ""
        raw.text = ""
    }
    objectName: "actionBuilderDialog"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(680), parent ? parent.width - Theme.spaceL : Theme.scaled(680))
    height: Math.min(Theme.scaled(670), parent ? parent.height - Theme.spaceL : Theme.scaled(670))
    padding: Theme.dialogInset
    modal: true
    focus: true
    closePolicy: Popup.CloseOnEscape
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusDialog
        border.color: Theme.outline
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceS
        Caption {
            //: %1 is the number of selected objects.
            text: qsTr("Custom actions · %1").arg(editor.count)
            font.pixelSize: Theme.iconStandard
        }
        RowLayout {
            ToolbarButton {
                onClicked: saved.popup()
                objectName: "builderSaved"
                text: qsTr("Saved actions")
                symbol: "folder_open"
                enabled: !editor.busy && editor.presets.length > 0
                HicsMenu {
                    id: saved
                    exitFocusTarget: closeAction
                    Instantiator {
                        onObjectAdded: (index, object) => saved.insertAction(index, object)
                        onObjectRemoved: (index, object) => saved.removeAction(object)
                        model: editor.presets
                        delegate: Action {
                            required property var modelData
                            onTriggered: editor.selectPreset(modelData)
                            text: modelData.name
                        }
                    }
                }
            }
            ToolbarButton {
                onClicked: {
                    editor.invalidate()
                    editor.importing = !editor.importing
                }
                objectName: "builderImport"
                text: qsTr("Import JSON")
                checked: editor.importing
                enabled: !editor.busy
            }
        }
        Caption {
            visible: editor.busy || editor.status.length > 0
            text: editor.busy ? qsTr("Working…") : editor.status
            Accessible.role: Accessible.AlertMessage
        }
        ScrollView {
            id: scroll
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumHeight: 0
            clip: true
            contentWidth: availableWidth
            ColumnLayout {
                FormFocus { viewport: scroll.contentItem }
                width: scroll.availableWidth - Theme.spaceM
                spacing: Theme.spaceS
                Caption {
                    visible: !!editor.actionOutput
                    objectName: "builderOutput"
                    text: editor.actionOutput
                }
                Caption {
                    visible: !!editor.review
                    objectName: "builderReview"
                    text: {
                        const r = editor.review
                        if (!r)
                            return ""
                        const e = r.entry
                        //: %1 is the list of required permission identifiers.
                        const access = qsTr("Permissions · %1").arg(r.permissions.join(", "))
                        //: %1 is the number of separate arguments.
                        const args = qsTr("Arguments · %1").arg(r.arguments.length)
                        const preset = JSON.parse(editor.payload)
                        const filter = preset.filter ?? {}
                        const location = filter.scheme === "file" ? qsTr("Local") : filter.scheme === "archive" ? qsTr("Archive") : qsTr("Any")
                        //: %1 location, %2 MIME filter, %3 minimum and %4 maximum number of selected items.
                        const scope = qsTr("Scope · %1 · %2 · Items: %3–%4").arg(location).arg(filter.mime || "*/*")
                                .arg(filter.minimum ?? 1).arg(filter.maximum ?? 256)
                        return preset.name + "\n" + e.name + " · " + e.version + " · " + e.author
                                + " · " + e.source + "\n" + scope + "\n" + access
                                + "\n" + r.program + "\n" + args
                                + "\n" + r.arguments.map((value, i) => "[" + (i + 1) + "] " + value).join("\n")
                    }
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    visible: editor.importing && !editor.inspecting
                    Caption { text: qsTr("Imported actions stay disabled until checked. Only references to installed actions are accepted.") }
                    Field {
                        id: raw
                        objectName: "builderJson"
                        placeholderText: qsTr("Paste preset JSON")
                        maximumLength: 4096
                        enabled: !editor.busy
                    }
                    TextPasteStatus { policy: raw.policy }
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    visible: !editor.importing && !editor.inspecting
                    enabled: !editor.busy
                    Caption { text: qsTr("Application and action") }
                    ToolbarButton {
                        onClicked: choices.popup()
                        objectName: "builderChoose"
                        Layout.fillWidth: true
                        text: editor.chosen ? editor.chosen.program + " · " + editor.chosen.title : qsTr("Select action")
                        symbol: "expand_more"
                        enabled: editor.rows.length > 0
                        HicsMenu {
                            id: choices
                            exitFocusTarget: closeAction
                            Instantiator {
                                onObjectAdded: (index, object) => choices.insertAction(index, object)
                                onObjectRemoved: (index, object) => choices.removeAction(object)
                                model: editor.rows
                                delegate: Action {
                                    required property var modelData
                                    onTriggered: {
                                        editor.invalidate()
                                        editor.chosen = modelData
                                        titleField.text = modelData.title
                                    }
                                    text: modelData.program + " · " + modelData.title + " · " + modelData.name
                                    enabled: !modelData.disabled
                                }
                            }
                        }
                    }
                    Field { id: titleField; objectName: "builderName"; placeholderText: qsTr("Action name") }
                    Caption { text: qsTr("MIME filter and number of items") }
                    Field { id: mime; objectName: "builderMime"; placeholderText: qsTr("Any supported MIME type") }
                    RowLayout {
                        Field { id: minimum; objectName: "builderMin"; placeholderText: qsTr("Minimum"); validator: IntValidator { bottom: 1; top: 256 } }
                        Label { text: "–"; color: Theme.onSurface }
                        Field { id: maximum; objectName: "builderMax"; placeholderText: qsTr("Maximum"); validator: IntValidator { bottom: 1; top: 256 } }
                    }
                    TextPasteStatus {
                        busy: [titleField, mime, minimum, maximum].some(f => f.policy.busy)
                        failed: [titleField, mime, minimum, maximum].some(f => f.policy.pasteRejected || f.policy.readError.length > 0)
                    }
                    Caption { text: qsTr("Location") }
                    Flow {
                        Layout.fillWidth: true
                        spacing: Theme.spaceS
                        ToolbarButton {
                            onClicked: {
                                editor.invalidate()
                                editor.scheme = ""
                            }
                            objectName: "builderPlace-"
                            text: qsTr("Any")
                            checked: editor.scheme === ""
                        }
                        ToolbarButton {
                            onClicked: {
                                editor.invalidate()
                                editor.scheme = "file"
                            }
                            objectName: "builderPlace-file"
                            text: qsTr("Local")
                            checked: editor.scheme === "file"
                        }
                        ToolbarButton {
                            onClicked: {
                                editor.invalidate()
                                editor.scheme = "archive"
                            }
                            objectName: "builderPlace-archive"
                            text: qsTr("Archive")
                            checked: editor.scheme === "archive"
                        }

                    }
                }
            }
        }
        Flow {
            Layout.fillWidth: true
            spacing: Theme.spaceS
            ToolbarButton {
                id: closeAction
                onClicked: editor.reject()
                text: qsTr("Close")
            }
            ToolbarButton {
                onClicked: editor.persist(editor.presets.filter(p => p.name !== titleField.text))
                visible: !editor.inspecting && !editor.importing && editor.presets.some(p => p.name === titleField.text)
                enabled: !editor.busy
                text: qsTr("Remove preset")
            }
            ToolbarButton {
                onClicked: editor.invalidate()
                objectName: "builderBack"
                visible: editor.inspecting
                text: qsTr("Edit")
                symbol: "edit"
            }
            ToolbarButton {
                id: checkButton
                onClicked: editor.checkDraft()
                visible: !editor.inspecting
                objectName: "builderCheck"
                enabled: !editor.busy && (editor.importing ? [raw] : [titleField, mime, minimum, maximum])
                         .every(f => !f.inputMethodComposing && !f.policy.confirmationBlocked)
                         && (editor.importing ? !!raw.text : !!editor.chosen && !!titleField.text.trim() && minimum.acceptableInput && maximum.acceptableInput)
                text: qsTr("Check")
            }
            ToolbarButton {
                onClicked: {
                    const p = JSON.parse(editor.payload)
                    editor.persist(editor.presets.filter(old => old.name !== p.name).concat([p]))
                }
                objectName: "builderSave"
                visible: !!editor.review
                enabled: !!editor.review
                text: qsTr("Save")
            }
            ToolbarButton {
                onClicked: editor.request(2)
                objectName: "builderRun"
                visible: !!editor.review
                text: qsTr("Allow and run once")
                enabled: !!editor.review
                checked: enabled
            }
        }
    }
    Connections {
        function onActionBuilderResult(payload) {
            editor.respond(JSON.parse(payload))
        }
        target: editor.owner
    }

    component Caption: Label {
        Layout.fillWidth: true
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
        color: Theme.onSurface
    }
    component Field: TextField {
        id: field
        readonly property alias policy: pastePolicy
        onAccepted: {
            if (inputMethodComposing || policy.confirmationBlocked)
                return;
            const next = field === titleField ? mime : field === mime ? minimum :
                         field === minimum ? maximum : null;
            if (next) {
                next.forceActiveFocus(Qt.TabFocusReason);
                next.selectAll();
            } else if (checkButton.enabled && checkButton.visible) {
                checkButton.forceActiveFocus(Qt.TabFocusReason);
            }
        }
        onTextChanged: if (editor.review) editor.invalidate()
        Layout.fillWidth: true
        Layout.minimumWidth: 0
        maximumLength: 256
        Accessible.name: placeholderText
        color: Theme.onSurface
        placeholderTextColor: Theme.onSurfaceVariant
        leftPadding: Theme.padM
        rightPadding: Theme.padM
        background: Rectangle {
            implicitHeight: Theme.rowHeights[3]
            radius: Theme.radiusMedium
            color: Theme.surfaceContainerLow
            border.width: field.activeFocus ? Theme.focusStrokeWidth : 1
            border.color: field.activeFocus ? Theme.focusRingColor : Theme.outline
        }
        ContextMenu.menu: TextPasteMenu { editor: field; policy: pastePolicy }
        FilenamePastePolicy { id: pastePolicy; target: field; plainText: true }
    }
}
