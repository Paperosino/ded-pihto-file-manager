pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import "TerminalKeys.js" as TerminalKeys

Dialog {
    id: editor
    required property var entries
    required property var current
    property var dispatcher: null
    readonly property bool confirmingReset: resetConfirm.visible
    // Keep the first action stable when the selection/navigation group is populated.
    readonly property var actions: entries.filter(a => a.binding === "fullscreen").concat(entries.filter(
                                                                                              a => a.binding
                                                                                                   && a.binding
                                                                                                   !== "fullscreen"))
    readonly property var schemes: ["default", "dolphin", "nautilus", "mc", "orthodox", "vim"]
    property string recording: ""
    property string message: ""
    property string conflict: ""
    property string proposed: ""
    property string target: ""
    property var preview: null
    readonly property string scheme: current._scheme || "default"
    function sheetRows() {
        const rows = [];
        for (const action of entries) {
            if (action.keys.length)
                rows.push({
                              code: action.code,
                              title: action.title,
                              keys: action.keys
                          });
        }
        return rows;
    }
    function schemeKeys(name, id, defaults) {
        if (name === "orthodox" && id === "refresh")
            return ["Ctrl+R"];
        if (name === "orthodox" && id === "copyOther")
            return ["F5"];
        if (name === "dolphin" && id === "split")
            return ["F3", "Ctrl+Alt+E"];
        if (name === "nautilus" && id === "search")
            return ["Ctrl+F", "Ctrl+Shift+F"];
        if (name === "nautilus" && id === "filter")
            return ["Ctrl+Alt+F"];
        if (name === "mc" && id === "view.rename")
            return ["Shift+F6", "Ctrl+Alt+R"];
        if (name === "mc" && id === "focusPrevious")
            return ["Ctrl+Alt+PgUp"];
        if (name === "vim" && id === "filter")
            return ["Ctrl+/", "Ctrl+F"];
        return defaults;
    }
    function profile() {
        const bindings = Object.assign({}, current);
        delete bindings._scheme;
        return {
            version: 1,
            scheme: scheme,
            bindings: bindings
        };
    }
    function resetState() {
        recording = "";
        conflict = "";
        proposed = "";
        target = "";
        preview = null;
        message = "";
    }
    function request(op, data) {
        if (!hicsPreferences.ready || hicsPreferences.busy)
            return;
        hicsPreferences.keyboardRequest(op, data);
    }
    function ensureOpen() {
        if (!visible)
            open();
    }
    function exportProfile() {
        ensureOpen();
        request("export", JSON.stringify(profile()));
    }
    function importProfile() {
        ensureOpen();
        request("import", "");
    }
    function printSheet() {
        ensureOpen();
        request("print", Format.shortcutSheet(sheetRows()));
    }
    function resetProfile() {
        if (!hicsPreferences.ready || hicsPreferences.busy)
            return;
        ensureOpen();
        resetConfirm.open();
    }
    function confirmReset() {
        resetConfirm.close();
        apply({
                  version: 1,
                  scheme: "default",
                  bindings: {}
              });
    }
    // Qt's portable representation canonicalizes spellings and modifier order.
    // The dispatcher accepts both Return and keypad Enter for the same action.
    function identity(key) {
        return key.replace(/(^|\+)Return$/, "$1Enter").replace(/(^|\+)(Shift\+)?Backtab$/,
                                                               "$1Shift+Tab");
    }
    function normalized(keys) {
        if (!Array.isArray(keys) || keys.some(k => typeof k !== "string"))
            return null;
        const portable = Array.from(Format.portableKeys(keys, []));
        return portable.length === keys.length ? portable : null;
    }
    function reserved(key) {
        return ["Esc", "Tab", "Shift+Tab"].includes(identity(key));
    }
    function issue(p) {
        if (!p || p.version !== 1 || !schemes.includes(p.scheme) || !p.bindings || typeof p.bindings
                !== "object" || Array.isArray(p.bindings))
            return qsTr("Invalid shortcut profile");

        // Validate the effective profile, including defaults not listed in an import.
        // Preserve disabled commands ([]) and unknown IDs for round-trip compatibility.
        const used = new Map();
        const owners = new Map();
        for (const id of Object.keys(p.bindings)) {
            const keys = normalized(p.bindings[id]);
            if (!keys)
                return qsTr("Invalid shortcut profile");
            p.bindings[id] = keys;
        }
        TerminalKeys.migrate(p.bindings, Format);
        for (const action of entries) {
            if (action.binding)
                owners.set(action.binding, action);
            const keys = action.binding ? (p.bindings[action.binding] ?? schemeKeys(p.scheme, action.binding,
                                                                                    action.defaults)) :
                                          action.keys;
            // Older profiles may explicitly assign the former rename alias.
            if (action.binding === "refreshThumbnails" && !("refreshThumbnails" in p.bindings)
                    && Object.values(p.bindings).some(list => list.includes("Ctrl+Alt+R")))
                continue;
            for (const key of keys) {
                if (action.binding && reserved(key))
                    return qsTr("Reserved shortcut");
                const token = identity(key);
                if (used.has(token))
                    return used.get(token) + " · " + action.title + " · " + key;
                used.set(token, action.title);
            }
        }
        for (const id of Object.keys(p.bindings)) {
            if (owners.has(id))
                continue;
            for (const key of p.bindings[id]) {
                const token = identity(key);
                if (reserved(key) || used.has(token))
                    return qsTr("Reserved shortcut");
                used.set(token, id);
            }
        }
        return "";
    }
    function apply(p) {
        resetState();
        // An edit to the external command must not look like a legacy import.
        if (p.bindings["view.terminal"] !== undefined && p.bindings.terminalPanel === undefined)
            p.bindings.terminalPanel = ["Ctrl+Alt+T"];
        message = issue(p);
        if (!message)
            request("apply", JSON.stringify(p));
    }
    function assign(id, key) {
        resetState();
        const keys = normalized([key]);
        if (!keys || reserved(keys[0])) {
            message = qsTr("Reserved shortcut");
            return;
        }
        const token = identity(keys[0]);
        const owner = entries.find(a => a.binding !== id && a.keys.some(k => identity(k)
                                                                             === token));
        if (owner) {
            //: %1 is the command, %2 the shortcut.
            message = qsTr("Already assigned · %1 · %2").arg(owner.title).arg(keys[0]);
            if (owner.binding) {
                target = id;
                proposed = keys[0];
                conflict = owner.binding;
                replaceButton.forceActiveFocus();
            }
            return;
        }
        const p = profile();
        p.bindings[id] = keys;
        apply(p);
    }
    function reassign() {
        const owner = actions.find(a => a.binding === conflict);
        const token = identity(proposed);
        if (!owner || !owner.keys.some(k => identity(k) === token) || !actions.some(a => a.binding
                                                                                         === target)) {
            resetState();
            message = qsTr("Invalid shortcut profile");
            return;
        }
        const p = profile();
        p.bindings[conflict] = owner.keys.filter(k => identity(k) !== token);
        p.bindings[target] = [proposed];
        apply(p);
    }
    function capture(event) {
        if (event.key === Qt.Key_Escape) {
            resetState();
            list.forceActiveFocus();
            return;
        }
        const key = Format.chord(event.key, event.modifiers);
        if (!key || event.isAutoRepeat)
            return;
        const navigation = [Qt.Key_Return, Qt.Key_Enter, Qt.Key_Space, Qt.Key_Delete, Qt.Key_Insert,
                            Qt.Key_Backspace, Qt.Key_Menu, Qt.Key_Home, Qt.Key_End, Qt.Key_PageUp,
                            Qt.Key_PageDown, Qt.Key_Left, Qt.Key_Right, Qt.Key_Up, Qt.Key_Down];
        if (!(event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier)) && !(
                    event.key >= Qt.Key_F1 && event.key <= Qt.Key_F35) && !navigation.includes(
                    event.key)) {
            message = qsTr("Use a modifier or a function key");
            return;
        }
        assign(recording, key);
    }
    onAboutToShow: {
        resetState();
        list.editedBinding = "";
        list.currentIndex = 0;
    }
    onOpened: {
        if (!resetConfirm.visible && !preview)
            list.forceActiveFocus();
    }
    onClosed: {
        resetState();
        if (editor.parent.Window.window)
            editor.parent.Window.window.activeFileView.forceActiveFocus();
    }
    objectName: "keyEditor"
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
                    onClicked: {
                        const p = editor.profile();
                        p.scheme = modelData;
                        editor.apply(p);
                    }
                    text: modelData === "default" ? qsTr("Default") : modelData === "orthodox" ? qsTr(
                                                                                                     "Orthodox") :
                                                                                                 modelData
                    objectName: "scheme-" + modelData
                    checked: editor.scheme === modelData
                }
            }
        }
        ListView {
            id: list
            property string editedBinding: ""
            // A profile update rebuilds the model. A conflict also shrinks the
            // viewport. Keep the edited command in sight through both changes.
            function revealCurrent() {
                if (editor.visible && currentIndex >= 0)
                    positionViewAtIndex(currentIndex, ListView.Contain);
            }
            function restoreEdited() {
                if (!editor.visible || !editedBinding)
                    return;
                const index = editor.actions.findIndex(a => a.binding === editedBinding);
                if (index >= 0) {
                    currentIndex = index;
                    revealCurrent();
                }
            }
            Connections {
                target: editor
                function onCurrentChanged() {
                    Qt.callLater(list.restoreEdited);
                }
            }
            onModelChanged: Qt.callLater(restoreEdited)
            onHeightChanged: Qt.callLater(revealCurrent)
            Keys.onShortcutOverride: event => {
                if (editor.recording)
                    event.accepted = true;
            }
            Keys.onPressed: event => {
                if (editor.recording) {
                    event.accepted = true;
                    editor.capture(event);
                } else if (currentItem && [Qt.Key_Return, Qt.Key_Enter, Qt.Key_Space].includes(
                               event.key)) {
                    event.accepted = true;
                    currentItem.click();
                }
            }
            objectName: "shortcutList"
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            spacing: Theme.spaceXS
            activeFocusOnTab: true
            // Keep the focused delegate alive when command availability changes.
            // Replacing the list on every focus change fed back into registry.actions.
            model: editor.visible ? editor.actions.length : 0
            ScrollBar.vertical: ScrollBar {}
            delegate: ToolbarButton {
                required property int index
                onClicked: {
                    editor.resetState();
                    list.editedBinding = editor.actions[index].binding;
                    list.currentIndex = index;
                    editor.recording = editor.actions[index].binding;
                    list.forceActiveFocus();
                }
                objectName: "binding-" + (editor.actions[index]?.code ?? "")
                width: list.width - Theme.spaceL
                activeFocusOnTab: ListView.isCurrentItem
                checked: ListView.isCurrentItem
                wrapText: true
                textAlignment: Text.AlignLeft
                text: editor.actions[index] ? editor.actions[index].title + "    " + (
                                                  editor.actions[index].keys.join("  ·  ") || "—") :
                                              ""
            }
        }
        Label {
            Layout.fillWidth: true
            objectName: "shortcutStatus"
            wrapMode: Text.WrapAnywhere
            textFormat: Text.PlainText
            color: editor.conflict ? Theme.error : Theme.onSurfaceVariant
            font.family: Theme.fontFamily
            text: editor.message || (editor.recording ? qsTr(
                                                            "Press a shortcut or Escape to cancel") :
                                                        qsTr("Select a command to change its shortcut"))
            Accessible.role: Accessible.StaticText
        }
        Flow {
            Layout.fillWidth: true
            spacing: Theme.spaceXS
            visible: !!editor.conflict || !!editor.preview
            ToolbarButton {
                id: replaceButton
                onClicked: {
                    editor.reassign();
                    list.forceActiveFocus();
                }
                objectName: "replaceShortcut"
                visible: !!editor.conflict
                text: qsTr("Reassign")
            }
            ToolbarButton {
                id: confirmImport
                onClicked: {
                    editor.apply(editor.preview);
                    list.forceActiveFocus();
                }
                visible: !!editor.preview
                objectName: "applyKeyImport"
                text: qsTr("Apply imported shortcuts")
            }
            ToolbarButton {
                onClicked: {
                    editor.resetState();
                    list.forceActiveFocus();
                }
                text: qsTr("Cancel")
            }
        }
        Flow {
            Layout.fillWidth: true
            spacing: Theme.spaceXS
            ToolbarButton {
                onClicked: {
                    const p = editor.profile();
                    delete p.bindings[editor.actions[list.currentIndex].binding];
                    editor.apply(p);
                }
                enabled: !!editor.actions[list.currentIndex]
                text: qsTr("Reset selected")
                objectName: "keyReset"
            }
            ToolbarButton {
                objectName: "keyClear"
                text: qsTranslate("CopyReportDialog", "Clear")
                enabled: !!editor.actions[list.currentIndex]?.keys.length
                onClicked: {
                    const p = editor.profile();
                    p.bindings[editor.actions[list.currentIndex].binding] = [];
                    editor.apply(p);
                }
            }
            ToolbarButton {
                onClicked: editor.dispatcher ? editor.dispatcher.dispatch("resetShortcuts") :
                                               editor.resetProfile()
                text: qsTr("Reset all")
                objectName: "keyResetAll"
            }
            ToolbarButton {
                onClicked: editor.dispatcher ? editor.dispatcher.dispatch("exportShortcuts") :
                                               editor.exportProfile()
                text: qsTr("Export")
                objectName: "keyExport"
            }
            ToolbarButton {
                onClicked: editor.dispatcher ? editor.dispatcher.dispatch("importShortcuts") :
                                               editor.importProfile()
                text: qsTr("Import")
                objectName: "keyImport"
            }
            ToolbarButton {
                onClicked: editor.dispatcher ? editor.dispatcher.dispatch("printShortcutSheet") :
                                               editor.printSheet()
                text: qsTr("PDF")
                objectName: "keyPdf"
            }
            ToolbarButton {
                onClicked: editor.close()
                text: qsTr("Close")
            }
        }
    }
    Dialog {
        id: resetConfirm
        onOpened: resetCancel.forceActiveFocus()
        onClosed: Qt.callLater(() => {
            if (editor.visible)
                list.forceActiveFocus();
        })
        objectName: "keyResetConfirm"
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        closePolicy: Popup.CloseOnEscape
        width: Math.min(Theme.scaled(440), parent.width - Theme.space3XL)
        padding: Theme.space2XL
        standardButtons: Dialog.NoButton
        background: Rectangle {
            color: Theme.surfaceContainerHighest
            radius: Theme.blobLargeRadius
        }
        contentItem: ColumnLayout {
            spacing: Theme.spaceM
            Label {
                Layout.fillWidth: true
                text: qsTr("Reset all")
                color: Theme.mOnSurface
                wrapMode: Text.Wrap
                font.family: Theme.fontFamily
            }
            GridLayout {
                Layout.alignment: Qt.AlignRight
                columns: resetCancel.implicitWidth + resetAccept.implicitWidth + columnSpacing
                         <= resetConfirm.availableWidth ? 2 : 1
                columnSpacing: Theme.spaceS
                rowSpacing: Theme.spaceS
                ToolbarButton {
                    id: resetCancel
                    onClicked: resetConfirm.close()
                    objectName: "keyResetCancel"
                    text: qsTr("Cancel")
                }
                ToolbarButton {
                    id: resetAccept
                    onClicked: editor.confirmReset()
                    objectName: "keyResetConfirmButton"
                    destructive: true
                    text: qsTr("Reset all")
                }
            }
        }
    }
    Connections {
        function onKeyboardFinished(operation, ok, result) {
            if (!editor.visible)
                return;
            editor.resetState();
            if (!ok) {
                editor.message = qsTr("Could not read or save shortcuts");
                return;
            }
            if (operation === "import") {
                const p = JSON.parse(result);
                editor.message = editor.issue(p);
                if (!editor.message) {
                    editor.preview = p;
                    confirmImport.forceActiveFocus();
                }
            } else
                editor.message = operation === "apply" ? qsTr("Saved") : result;
        }
        target: hicsPreferences
    }
}
