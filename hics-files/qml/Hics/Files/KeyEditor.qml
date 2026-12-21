pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

Dialog {
    id: editor
    objectName: "keyEditor"
    required property var entries
    required property var current
    readonly property var actions: entries.filter(a => a.binding)
    readonly property var schemes: ["default", "dolphin", "nautilus", "mc", "orthodox", "vim"]
    property string recording: ""
    property string message: ""
    property string conflict: ""
    property string proposed: ""
    property string target: ""
    property var preview: null
    readonly property string scheme: current._scheme || "default"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(720), parent.width - Theme.space3XL)
    height: Math.min(Theme.scaled(660), parent.height - Theme.space3XL)
    padding: Theme.spaceL
    modal: true
    closePolicy: Popup.CloseOnEscape
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusDialog
        border.color: Theme.outline
    }
    function sheetRows() {
        return entries.filter(a => a.keys.length).map(a => ({code:a.code, title:a.title, keys:a.keys}))
    }
    function schemeKeys(name, id, defaults) {
        if (name === "orthodox" && id === "refresh") return ["Ctrl+R"]
        if (name === "orthodox" && id === "copyOther") return ["F5"]
        if (name === "dolphin" && id === "split") return ["F3", "Ctrl+Alt+E"]
        if (name === "nautilus" && id === "search") return ["Ctrl+F", "Ctrl+Shift+F"]
        if (name === "nautilus" && id === "filter") return ["Ctrl+Alt+F"]
        if (name === "mc" && id === "view.rename") return ["Shift+F6", "Ctrl+Alt+R"]
        if (name === "mc" && id === "focusPrevious") return ["Ctrl+Alt+PgUp"]
        if (name === "vim" && id === "filter") return ["Ctrl+/", "Ctrl+F"]
        return defaults
    }
    function profile() {
        const bindings = Object.assign({}, current)
        delete bindings._scheme
        return {version:1, scheme:scheme, bindings:bindings}
    }
    function resetState() {
        recording = ""
        conflict = ""
        proposed = ""
        target = ""
        preview = null
        message = ""
    }
    function request(op, data) {
        if (!hicsPreferences.ready || hicsPreferences.busy) return
        hicsPreferences.keyboardRequest(op, data)
    }
    function issue(p) {
        if (!p || p.version !== 1 || !schemes.includes(p.scheme) || !p.bindings) return qsTr("Invalid shortcut profile")
        const used = new Map()
        for (const a of entries) {
            const keys = !a.binding ? a.keys : p.bindings[a.binding] || schemeKeys(p.scheme, a.binding, a.defaults)
            if (!Array.isArray(keys) || (a.binding && Format.portableKeys(keys, []).length !== keys.length)) return qsTr("Invalid shortcut profile")
            for (const key of keys) {
                if (a.binding && ["Esc","Tab","Backtab","Return","Space","Delete","Shift+Delete","Alt+Return","Menu"].includes(key))
                    return qsTr("Reserved shortcut")
                if (used.has(key)) return used.get(key) + " · " + a.title + " · " + key
                used.set(key, a.title)
            }
        }
        for (const id of Object.keys(p.bindings)) {
            const list = p.bindings[id]
            if (!Array.isArray(list) || Format.portableKeys(list, []).length !== list.length) return qsTr("Invalid shortcut profile")
            if (!actions.some(a => a.binding === id) && list.some(k => used.has(k))) return qsTr("Reserved shortcut")
        }
        return ""
    }
    function apply(p) {
        resetState()
        message = issue(p)
        if (!message) request("apply", JSON.stringify(p))
    }
    function assign(id, key) {
        resetState()
        const owner = entries.find(a => a.binding !== id && a.keys.includes(key))
        if (owner) {
            //: %1 is the command, %2 the shortcut.
            message = qsTr("Already assigned · %1 · %2").arg(owner.title).arg(key)
            if (owner.binding) {
                target = id
                proposed = key
                conflict = owner.binding
                replaceButton.forceActiveFocus()
            }
            return
        }
        const p = profile()
        p.bindings[id] = [key]
        apply(p)
    }
    function capture(event) {
        if (event.key === Qt.Key_Escape) { resetState(); list.forceActiveFocus(); return }
        const key = Format.chord(event.key, event.modifiers)
        if (!key || event.isAutoRepeat) return
        if (!(event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier)) &&
            !(event.key >= Qt.Key_F1 && event.key <= Qt.Key_F35)) {
            message = qsTr("Use a modifier or a function key")
            return
        }
        assign(recording, key)
    }
    onOpened: { resetState(); list.currentIndex = 0; list.forceActiveFocus() }
    onClosed: { resetState(); if (editor.parent.Window.window) editor.parent.Window.window.activeFileView.forceActiveFocus() }
    Connections {
        target: hicsPreferences
        function onKeyboardFinished(operation, ok, result) {
            if (!editor.visible) return
            editor.resetState()
            if (!ok) { editor.message = qsTr("Could not read or save shortcuts"); return }
            if (operation === "import") {
                const p = JSON.parse(result)
                editor.message = editor.issue(p)
                if (!editor.message) { editor.preview = p; confirmImport.forceActiveFocus() }
            } else editor.message = operation === "apply" ? qsTr("Saved") : result
        }
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceS
        Label {
            text: qsTr("Edit shortcuts")
            color: Theme.mOnSurface
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontHeadline
        }
        Flow {
            Layout.fillWidth: true
            spacing: Theme.spaceXS
            Repeater {
                model: editor.schemes
                delegate: ToolbarButton {
                    required property string modelData
                    text: modelData === "default" ? qsTr("Default") : modelData === "orthodox" ? qsTr("Orthodox") : modelData
                    objectName: "scheme-" + modelData
                    checked: editor.scheme === modelData
                    onClicked: {
                        const p = editor.profile()
                        p.scheme = modelData
                        editor.apply(p)
                    }
                }
            }
        }
        ListView {
            id: list
            objectName: "shortcutList"
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            spacing: Theme.spaceXS
            activeFocusOnTab: true
            model: editor.actions
            ScrollBar.vertical: ScrollBar {}
            Keys.onPressed: event => {
                if (editor.recording) { event.accepted = true; editor.capture(event) }
                else if (currentItem && [Qt.Key_Return,Qt.Key_Enter,Qt.Key_Space].includes(event.key)) {
                    event.accepted = true
                    currentItem.click()
                }
            }
            delegate: ToolbarButton {
                required property var modelData
                required property int index
                objectName: "binding-" + modelData.code
                width: list.width - Theme.spaceL
                activeFocusOnTab: ListView.isCurrentItem
                checked: ListView.isCurrentItem
                wrapText: true
                textAlignment: Text.AlignLeft
                text: modelData.title + "    " + (modelData.keys.join("  ·  ") || "—")
                onClicked: {
                    editor.resetState()
                    list.currentIndex = index
                    editor.recording = modelData.binding
                    list.forceActiveFocus()
                }
            }
        }
        Label {
            Layout.fillWidth: true
            objectName: "shortcutStatus"
            wrapMode: Text.WrapAnywhere
            textFormat: Text.PlainText
            color: editor.conflict ? Theme.error : Theme.onSurfaceVariant
            font.family: Theme.fontFamily
            text: editor.message || (editor.recording ? qsTr("Press a shortcut or Escape to cancel") : qsTr("Select a command to change its shortcut"))
            Accessible.role: Accessible.StaticText
        }
        Flow {
            Layout.fillWidth: true
            spacing: Theme.spaceXS
            visible: !!editor.conflict || !!editor.preview
            ToolbarButton {
                id: replaceButton
                objectName: "replaceShortcut"
                visible: !!editor.conflict
                text: qsTr("Reassign")
                onClicked: {
                    const p = editor.profile()
                    p.bindings[editor.conflict] = editor.actions.find(a => a.binding === editor.conflict).keys.filter(k => k !== editor.proposed)
                    p.bindings[editor.target] = [editor.proposed]
                    editor.apply(p)
                    list.forceActiveFocus()
                }
            }
            ToolbarButton {
                id: confirmImport
                visible: !!editor.preview
                objectName: "applyKeyImport"
                text: qsTr("Apply imported shortcuts")
                onClicked: { editor.apply(editor.preview); list.forceActiveFocus() }
            }
            ToolbarButton { text: qsTr("Cancel"); onClicked: { editor.resetState(); list.forceActiveFocus() } }
        }
        Flow {
            Layout.fillWidth: true
            spacing: Theme.spaceXS
            ToolbarButton {
                text: qsTr("Reset selected")
                objectName: "keyReset"
                onClicked: {
                    const p = editor.profile()
                    delete p.bindings[editor.actions[list.currentIndex].binding]
                    editor.apply(p)
                }
            }
            ToolbarButton { text: qsTr("Reset all"); objectName: "keyResetAll"; onClicked: editor.apply({version:1, scheme:"default", bindings:{}}) }
            ToolbarButton { text: qsTr("Export"); objectName: "keyExport"; onClicked: editor.request("export", JSON.stringify(editor.profile())) }
            ToolbarButton { text: qsTr("Import"); objectName: "keyImport"; onClicked: editor.request("import", "") }
            ToolbarButton { text: qsTr("PDF"); objectName: "keyPdf"; onClicked: editor.request("print", Format.shortcutSheet(editor.sheetRows())) }
            ToolbarButton { text: qsTr("Close"); onClicked: editor.close() }
        }
    }
}
