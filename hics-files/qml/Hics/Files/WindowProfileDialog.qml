pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native
import "WindowProfiles.js" as Profiles
import "ContextLayout.js" as Menus

Dialog {
    id: panel
    required property var host
    required property ToolbarEditor toolbar
    required property ContextEditor contexts
    required property KeyEditor shortcuts
    required property bool editing
    property var state: null
    property var candidate: null
    property var editor: null
    property bool undo: false
    property bool initialRead: true
    property bool failed: false
    property string status: ""
    property string request: ""
    property string selected: ""
    readonly property bool ready: hicsPreferences.ready && !hicsPreferences.busy && !request
    readonly property var layout: state?.managed ? state.current.layout : null
    readonly property var templates: [0,1,2].map(n => Profiles.preset(n, toolbar.initial(), Menus.defaults))
    readonly property var titles: [qsTr("Standard"), qsTr("Extended"), qsTr("Professional")]
    readonly property var next: candidate && state ? Profiles.review(state.current, candidate,
        keepDensity.checked, keepKeys.checked, undo) : null
    readonly property var changes: next ? Profiles.differences(state.current, next) : []
    readonly property string problem: next && changes.includes("keyboard") ? shortcuts.issue(Profiles.clone(next.keyboard)) : ""
    readonly property var fields: ({
        density: qsTranslate("SettingsCenter", "Interface density"),
        toolbar: qsTr("Toolbar"), menus: qsTr("Context menus"), places: qsTr("Places"),
        keyboard: qsTr("Shortcuts"), conflicts: qsTr("Copy conflicts"),
        split_on_start: qsTr("New sessions"), terminal_shortcut: qsTr("Terminal")
    })

    function describe(profile: var, key: string): string {
        const data = profile.layout
        switch (key) {
        case "density": return [qsTr("Regular"), qsTr("Compact"), qsTr("Touch")][profile.density]
        case "keyboard": return profile.keyboard.scheme + " · " + Format.number(Object.keys(profile.keyboard.bindings).length)
        case "places": return [qsTr("Frequent"), qsTr("All categories"), qsTr("Compact")][data.places]
        case "conflicts": return [qsTr("One at a time"), qsTr("Quick details"), qsTr("Expanded plan")][data.conflicts]
        case "split_on_start": return data.split_on_start ? qsTr("Two panes") : qsTr("On demand")
        case "terminal_shortcut": return data.terminal_shortcut ? qsTr("Toolbar shortcut") : qsTr("On demand")
        case "toolbar":
        case "menus":
            for (let i = 0; i < templates.length; ++i)
                if (!Profiles.differences(profile, templates[i]).includes(key))
                    return titles[i]
            return data[key] ? qsTr("Custom") : qsTr("Default")
        }
        return ""
    }
    property string submittedName: ""
    function run(op: string, value: var): void {
        if (!ready) return
        if (op === "windowSave") submittedName = profileName.text
        request = op
        status = ""
        failed = false
        hicsPreferences.transferSettings(op, 8, JSON.stringify(value || {}))
    }
    function refresh(): void {
        if (initialRead && ready) {
            initialRead = false
            run("windowRead", null)
        }
    }
    function preview(value: var, name: string, previous: bool): void {
        candidate = null
        undo = previous
        selected = name
        keepDensity.checked = false
        keepKeys.checked = !previous && (Object.keys(state.current.keyboard.bindings).length > 0 ||
                           state.current.keyboard.scheme !== "default")
        candidate = Profiles.clone(value)
        status = ""
        failed = false
    }
    function saveEditor(owner: var, key: string, value: var): void {
        if (!ready || !layout) {
            owner.failed = true
            return
        }
        const current = Object.assign({}, state.current, {density: hicsPreferences.density, keyboard: shortcuts.profile()})
        const edited = Profiles.clone(current)
        edited.layout[key] = value
        editor = owner
        run("windowApply", {before: current, next: edited})
    }
    function receive(op: string, ok: bool, result: string): void {
        if (op !== request) return
        request = ""
        const owner = editor
        editor = null
        failed = !ok
        if (!ok) {
            if (owner) owner.failed = true
            status = result === "version" ? qsTranslate("SettingsTransfer", "Unsupported settings version")
                : result === "missing" ? qsTranslate("SettingsTransfer", "Settings file not found")
                : result === "stale" ? qsTranslate("SettingsTransfer", "Settings changed. Preview again.")
                : result === "duplicate" ? qsTr("This name is already in use.")
                : result === "io" ? qsTranslate("SettingsTransfer", "Could not read or write settings")
                : qsTranslate("SettingsTransfer", "Invalid settings file")
            if (result === "stale") candidate = null
            return
        }
        if (op === "windowExport") {
            status = result
            return
        }
        if (op === "windowImport") {
            preview(JSON.parse(result), qsTr("Imported profile"), false)
            return
        }
        candidate = null
        state = JSON.parse(result)
        if (state.managed) {
            toolbar.profile = state.current.layout.toolbar
            contexts.profile = state.current.layout.menus
        }
        if (owner) owner.accept()
        if (op === "windowSave" && profileName.text === submittedName && !profileName.inputMethodComposing) {
            paste.invalidateScope()
            profileName.clear()
        }
        if (op !== "windowRead") status = qsTr("Saved")
    }
    Component.onCompleted: Qt.callLater(refresh)
    onReadyChanged: if (ready && initialRead) Qt.callLater(refresh)
    onAboutToShow: {
        profileViewport.cancelFlick()
        profileViewport.contentY = profileViewport.originY
        candidate = null
        profileName.clear()
        run("windowRead", null)
    }
    onClosed: host.activeFileView.focusContent()
    onAboutToHide: paste.invalidateScope()
    objectName: "windowProfiles"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(720), parent.width - Theme.spaceL)
    height: Math.min(Theme.scaled(660), parent.height - Theme.spaceL)
    padding: Theme.spaceL
    modal: true
    closePolicy: Popup.CloseOnEscape
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusDialog
        border.width: Theme.highContrast ? 1 : 0
        border.color: Theme.outline
    }
    Connections {
        target: hicsPreferences
        function onTransferFinished(operation, ok, result) { panel.receive(operation, ok, result) }
    }
    component Note: Label {
        width: parent.width
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
        color: Theme.onSurface
        font.pixelSize: Theme.fontNormal
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceM
        Note {
            Layout.fillWidth: true
            font.pixelSize: Theme.fontLarge
            font.bold: true
            //: %1 is the active window profile.
            text: qsTr("Window profiles · %1").arg(panel.state ?
                panel.titles[Profiles.identify(panel.state.current, panel.templates)] || qsTr("Custom") : "…")
        }
        Flickable {
            id: profileViewport
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            contentHeight: body.implicitHeight
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: ScrollBar {}
            Column {
                FormFocus { viewport: profileViewport }
                id: body
                width: parent.width - Theme.spaceM
                spacing: Theme.spaceM
                Flow {
                    width: parent.width
                    spacing: Theme.spaceS
                    Repeater {
                        model: panel.titles
                        delegate: ToolbarButton {
                            required property int index
                            required property string modelData
                            objectName: "windowPreset" + index
                            text: modelData
                            enabled: panel.ready && !!panel.state
                            checked: !!panel.candidate && panel.selected === modelData
                            tonal: true
                            onClicked: panel.preview(panel.templates[index], modelData, false)
                        }
                    }
                }
                Note {
                    text: qsTr("Folder profiles stay unchanged. Terminal access does not start a shell.")
                    color: Theme.onSurfaceVariant
                }
                Column {
                    visible: !!panel.candidate
                    width: parent.width
                    spacing: Theme.spaceXS
                    Note {
                        text: panel.selected
                        font.bold: true
                    }
                    CheckBox {
                        id: keepDensity
                        objectName: "keepWindowDensity"
                        text: qsTr("Keep current density")
                        palette.windowText: Theme.onSurface
                        palette.text: Theme.onSurface
                        palette.buttonText: Theme.onSurface
                        palette.base: Theme.surfaceContainerLow
                        palette.highlight: Theme.primary
                        visible: !panel.undo
                    }
                    CheckBox {
                        id: keepKeys
                        objectName: "keepWindowKeys"
                        text: qsTr("Keep current shortcuts")
                        palette.windowText: Theme.onSurface
                        palette.text: Theme.onSurface
                        palette.buttonText: Theme.onSurface
                        palette.base: Theme.surfaceContainerLow
                        palette.highlight: Theme.primary
                        visible: !panel.undo
                    }
                    Repeater {
                        model: panel.next ? Object.keys(panel.fields) : []
                        delegate: Note {
                            required property string modelData
                            text: panel.next ? panel.fields[modelData] + " · " +
                                (panel.changes.includes(modelData) ?
                                 panel.describe(panel.state.current, modelData) + " → " : "") +
                                 panel.describe(panel.next, modelData) : ""
                            color: panel.changes.includes(modelData) ? Theme.onSurface : Theme.onSurfaceVariant
                        }
                    }
                    Note {
                        visible: !!text
                        color: Theme.error
                        text: panel.problem || (panel.editing ? qsTr("Finish editing the file name first.") : "")
                    }
                }
                RowLayout {
                    width: parent.width
                    TextField {
                        id: profileName
                        onAccepted: if (saveProfile.enabled) saveProfile.click()
                        objectName: "windowProfileName"
                        placeholderText: qsTr("Profile name")
                        Accessible.name: placeholderText
                        maximumLength: 48
                        Layout.fillWidth: true
                        Layout.minimumWidth: 0
                        color: Theme.onSurface
                        placeholderTextColor: Theme.onSurfaceVariant
                        background: Rectangle {
                            implicitHeight: Theme.rowHeights[3]
                            color: Theme.surfaceContainerLow
                            radius: Theme.radiusMedium
                            border.width: profileName.activeFocus ? Theme.focusStrokeWidth : 0
                            border.color: Theme.focusRingColor
                        }
                        ContextMenu.menu: TextPasteMenu { editor: profileName; policy: paste }
                        FilenamePastePolicy { id: paste; target: profileName; plainText: true }
                    }
                    ToolbarButton {
                        id: saveProfile
                        objectName: "saveWindowProfile"
                        text: qsTr("Save current")
                        enabled: panel.ready && !!panel.state && !!profileName.text.trim()
                                 && !profileName.inputMethodComposing && !paste.confirmationBlocked
                        onClicked: panel.run("windowSave", {before: panel.state.current, name: profileName.text.trim()})
                    }
                }
                Repeater {
                    model: Object.keys(panel.state?.named || {})
                    delegate: RowLayout {
                        required property string modelData
                        width: body.width
                        ToolbarButton {
                            Layout.fillWidth: true
                            Layout.minimumWidth: 0
                            text: parent.modelData
                            enabled: panel.ready
                            onClicked: panel.preview(panel.state.named[text], text, false)
                        }
                        ToolbarButton {
                            symbol: "delete"
                            compact: true
                            text: qsTr("Remove saved profile")
                            enabled: panel.ready
                            onClicked: panel.run("windowRemove", {before: panel.state.current, name: parent.modelData})
                        }
                    }
                }
                Flow {
                    width: parent.width
                    spacing: Theme.spaceXS
                    ToolbarButton {
                        objectName: "exportWindowProfile"
                        enabled: panel.ready && !!panel.state
                        text: qsTr("Export current")
                        onClicked: panel.run("windowExport", null)
                    }
                    ToolbarButton {
                        objectName: "importWindowProfile"
                        enabled: panel.ready && !!panel.state
                        text: qsTr("Import")
                        onClicked: panel.run("windowImport", null)
                    }
                    ToolbarButton {
                        objectName: "undoWindowProfile"
                        text: qsTr("Restore previous")
                        enabled: panel.ready && !!panel.state?.previous
                        onClicked: panel.preview(panel.state.previous, text, true)
                    }
                }
                Note {
                    visible: !!text
                    text: panel.status
                    color: panel.failed ? Theme.error : Theme.onSurface
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            Item { Layout.fillWidth: true }
            DialogActionButton {
                text: qsTr("Close")
                tonal: true
                onClicked: panel.close()
            }
            DialogActionButton {
                objectName: "applyWindowProfile"
                highlighted: true
                enabled: panel.ready && !panel.editing && !!panel.changes.length && !panel.problem
                text: qsTr("Apply")
                onClicked: panel.run(panel.undo ? "windowUndo" : "windowApply", {
                    before: panel.state.current, next: panel.next, replace_keys: !keepKeys.checked
                })
            }
        }
    }
}
