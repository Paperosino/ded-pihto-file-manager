pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

Dialog {
    id: popup
    required property var registryModel
    required property var keyModel
    property Item previous
    property var recent: []
    property string pending: ""
    property bool helpMode: false
    readonly property var host: parent ? parent.Window.window : null
    readonly property bool exMode: !helpMode && query.text.trim().startsWith(":")
    property var exContext: null
    property var pendingEx: null

    // Logical tab / backtab key values; kept as data so the field does
    // not hard-code platform key names while still letting traversal escape.
    readonly property int tabKeyCode: 0x01000001
    readonly property int backtabKeyCode: 0x01000002
    readonly property string term: keyModel.commandKey(query.text.trim().replace(/^>\s*/, ""))
    readonly property var matches: {
        // Navigation invalidates the action registry. Do not rank hidden results.
        if (!popup.visible)
            return [];
        const rows = [];
        if (exMode) {
            const command = parseEx(query.text);
            if (!exCurrent(command))
                return [];
            const item = registryModel.actions.find(a => a.code === command.code);
            return item ? [
                              {
                                  item,
                                  used: -1,
                                  group: ""
                              }
                          ] : [];
        }
        const route = !helpMode ? registryModel.routed(query.text) : null;
        if (route)
            return [
                        {
                            item: route,
                            used: -1,
                            group: ""
                        }
                    ];
        const actions = registryModel.actions;
        for (let index = 0; index < actions.length; ++index) {
            const item = actions[index];
            let rankValue = term ? rank(keyModel.commandKey(item.title), term) : 0;
            if (term && (keyModel.commandKey(item.code).includes(term) || item.keys.some(k
                                                                                         => keyModel.commandKey(
                                                                                                k).includes(
                                                                                                term))))
                rankValue = Math.max(200, rankValue);
            if (rankValue < 0)
                continue;
            const used = helpMode ? -1 : recent.indexOf(item.code);
            const score = rankValue + (used >= 0 ? 50 : 0) + (item.reason ? 0 : 25);
            const group = !term && !helpMode && recent.length ? (used >= 0 ? qsTr(
                                                                                 "Recent commands") :
                                                                             qsTr("All commands")) :
                                                                "";
            rows.push({
                          item,
                          score,
                          index,
                          used,
                          group
                      });
        }
        rows.sort((a, b) => {
            if (!term && (a.used >= 0 || b.used >= 0))
                return (a.used < 0 ? 9 : a.used) - (b.used < 0 ? 9 : b.used);
            return b.score - a.score || a.index - b.index;
        });
        return rows;
    }
    readonly property var displayed: {
        if (!popup.visible)
            return [];
        if (matches.length || helpMode || exMode)
            return matches;
        return recent.map(code => registryModel.actions.find(a => a.code === code)).filter(a
                                                                                           => a).map(
                    item => ({
                        item,
                        used: 0,
                        group: qsTr("Recent commands")
                    }));
    }
        readonly property string selectedCode: list.currentIndex >= 0 && list.currentIndex
        < displayed.length ? displayed[list.currentIndex].item.code : ""
        signal running(string code, string text)

        // Only literal arguments. Never pass an Ex token to the general action lookup.
        function parseEx(text) {
        const match = /^:(mkdir|touch|rename|cd|rm)(?: +(.+))?$/.exec(text.trim());
        if (!match || /[\x00-\x1f]/.test(text))
        return null;
        const argument = match[2] || "";
        const code = {
        mkdir: "newFolder",
        touch: "newFile",
        rename: "rename",
        cd: "address",
        rm: "trash"
    }[match[1]];
        if (code === "trash" && text !== ":rm")
        return null;
        if (code !== "address" && (argument.includes("/") || argument === "." || argument === ".."))
        return null;
        return {
        code,
        argument
    };
    }
        function exPath(arg) {
        const base = exContext.location;
        if (/^[a-z][a-z0-9+.-]*:\/\//i.test(arg))
        return !arg.startsWith("search://") && exContext.model.localDestination(arg) ? arg : "";
        const path = arg === "~" || arg.startsWith("~/") ? exContext.model.homeChild(arg) : arg.startsWith(
        "/") ? arg : base.startsWith("/") ? base.replace(/\/$/, "") + "/" + arg : "";
        return path && exContext.model.canonicalLocation(path) ? path : "";
    }
        function exCurrent(command) {
        const saved = exContext;
        if (!command || !saved || !host || !saved.view || !saved.model || saved.view
        !== host.activeFileView || saved.model !== saved.view.activeDirectoryModel
        || saved.location !== saved.view.activeLocation || !saved.view.bandAvailable
        || saved.view.switching || saved.view.newFolderEditing || saved.model.busy
        || saved.model.refreshing || saved.model.sorting)
        return false;
        if (command.code === "address" && command.argument)
        return command.argument === ".." || !!exPath(command.argument);
        if (command.code === "trash" || command.code === "rename")
        return saved.revision === saved.model.selectionRevision && saved.view.selectionCount > 0 && (
        command.code === "trash" || saved.view.selectionCount === 1);
        return true;
    }
        function runEx(command) {
        if (!exCurrent(command) || host.anyModalOpen)
        return;
        const view = exContext.view;
        view.focusContent();
        if (!exCurrent(command) || host.anyModalOpen)
        return;
        const code = command.code;
        const arg = command.argument;
        if (!arg) {
        registryModel.dispatch(code);
    } else if (code === "address") {
        if (arg === "..") {
        view.navigateUp();
        return;
    }
        view.navigateTo(exPath(arg));
    } else if (registryModel.dispatch(code)) {
        view.submitVimName(code, arg);
    }
    }
        function showFor(item, help) {
        if (visible)
        return;
        helpMode = !!help;
        previous = item;
        const view = host?.activeFileView;
        exContext = !helpMode && view ? {
        view,
        model: view.activeDirectoryModel,
        location: view.activeLocation,
        revision: view.activeDirectoryModel.selectionRevision
    } : null;
        query.clear();
        if (exContext && view.vimCommandRequested) {
        query.text = ":";
        query.cursorPosition = 1;
    }
        open();
    }
        function rank(label, term) {
        if (!term)
        return 0;
        if (label === term)
        return 1000;
        if (label.startsWith(term))
        return 800;
        if (label.includes(" " + term))
        return 600;
        if (label.includes(term))
        return 400;
        let cursor = 0;
        for (const letter of term) {
        const found = label.indexOf(letter, cursor);
        if (found < 0)
        return -1;
        cursor = found + letter.length;
    }
        return Math.max(1, 300 - 5 * (cursor - term.length));
    }
        function execute(code) {
        const row = displayed.find(m => m.item.code === code);
        const action = row ? row.item : null;
        if (!action || action.reason || pending)
        return;
        if (query.inputMethodComposing || queryPaste.confirmationBlocked)
        return;
        if (exMode) {
        const command = parseEx(query.text);
        if (!exCurrent(command) || command.code !== code)
        return;
        pendingEx = command;
    }
        pending = code;
        close();
    }
        onOpened: {
        list.currentIndex = matches.length ? 0 : -1;
        query.forceActiveFocus();
    }
        onAboutToHide: queryPaste.invalidateScope()
        onClosed: {
        queryPaste.invalidateScope();
        const code = pending;
        pending = "";
        if (!code && previous && previous.visible)
        previous.forceActiveFocus();
        previous = null;
        const command = pendingEx;
        pendingEx = null;
        if (command) {
        runEx(command);
        exContext = null;
        return;
    }
        exContext = null;
        if (code) {
        if (registryModel.actions.some(a => a.code === code))
        recent = [code].concat(recent.filter(k => k !== code)).slice(0, 8);
        running(code, helpMode ? "" : query.text);
    }
    }
        objectName: "commandPalette"
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(640, parent.width - Theme.spaceXL)
        height: Math.min(510, parent.height - Theme.spaceXL)
        padding: Theme.padL
        modal: true
        focus: true
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
        background: Rectangle {
        radius: Theme.radiusLarge
        color: Theme.surfaceContainerHigh
        border.color: Theme.outline
    }
        contentItem: ColumnLayout {
        spacing: Theme.spaceS
        RowLayout {
        Layout.fillWidth: true
        MaterialIcon {
        symbol: "search"
        color: Theme.primary
    }
        TextField {
        id: query
        QueryTools { editor: query; scopeFocused: popup.activeFocus; pastePolicy: queryPaste }
        onTextChanged: list.currentIndex = popup.matches.length ? 0 : -1
        Keys.onPressed: event => {
        if (inputMethodComposing)
        return;
        if (event.key === popup.tabKeyCode && !(event.modifiers & Qt.ShiftModifier) && popup.selectedCode
        && !popup.exMode && query.text.trim().length > 0 && (popup.helpMode || !popup.registryModel.routed(
        query.text)) && query.text !== popup.displayed[list.currentIndex].item.title) {
        // First Tab completes a command name, not a routed query's
        // payload; a second Tab leaves the field (REQ-KBD-069/094).
        text = popup.displayed[list.currentIndex].item.title;
        cursorPosition = text.length;
    } else if (event.key === popup.tabKeyCode || event.key === popup.backtabKeyCode) {
        event.accepted = false;
        return;
    } else if (event.key === Qt.Key_Enter || event.key === Qt.Key_Return) {
        if (!event.isAutoRepeat)
        popup.execute(popup.selectedCode);
    } else
        return;
        event.accepted = true;
    }
        objectName: "commandQuery"
        ContextMenu.menu: TextPasteMenu {
        editor: query
        policy: queryPaste
    }
        Layout.fillWidth: true
        Layout.preferredHeight: Math.max(Theme.touchTargetSize, Theme.scaled(48))
        leftPadding: Theme.spaceL
        rightPadding: Theme.spaceL
        placeholderText: popup.helpMode ? qsTr("Search keyboard shortcuts") : qsTr(
        "Search commands")
        Accessible.name: placeholderText
        maximumLength: 256
        color: Theme.onSurface
        placeholderTextColor: Theme.onSurfaceVariant
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontLarger
        background: Rectangle {
        radius: height / 2
        color: Theme.surfaceContainerHighest
        border.color: query.activeFocus ? Theme.focusRingColor : Theme.outline
        border.width: query.activeFocus ? Theme.focusStrokeWidth : 1
    }
    }
        ToolbarButton {
        onClicked: popup.close()
        text: qsTr("Close")
        symbol: "close"
        compact: true
    }
    }
        TextPasteStatus {
        objectName: "commandPasteStatus"
        policy: queryPaste
    }
        Label {
        visible: !popup.matches.length
        Layout.fillWidth: true
        text: qsTr("No commands found. Try other words.")
        color: Theme.onSurfaceVariant
        font.family: Theme.fontFamily
        wrapMode: Text.Wrap
    }
        Label {
        visible: !popup.helpMode && !query.text.length
        text: qsTr("@ Filter   / Search   ~/ Folder")
        color: Theme.onSurfaceVariant
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontSmaller
        Layout.fillWidth: true
        wrapMode: Text.Wrap
    }
        ListView {
        id: list
        objectName: "commandResults"
        Layout.fillWidth: true
        Layout.fillHeight: true
        clip: true
        spacing: Theme.spaceXS
        activeFocusOnTab: true
        keyNavigationEnabled: true
        enabled: visible
        model: popup.displayed
        boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ScrollBar {}
        section.property: "group"
        section.delegate: Label {
        required property string section
        visible: section.length > 0
        height: section.length ? Theme.fontSmaller + Theme.spaceL : 0
        verticalAlignment: Text.AlignVCenter
        text: section
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontSmaller
        color: Theme.primary
    }
        delegate: ItemDelegate {
        id: row
        required property int index
        required property var modelData
        readonly property var command: modelData.item
        Keys.onReturnPressed: if (enabled)
        popup.execute(command.code)
        Keys.onEnterPressed: if (enabled)
        popup.execute(command.code)
        Keys.onSpacePressed: if (enabled)
        popup.execute(command.code)
        onClicked: popup.execute(command.code)
        objectName: "command-" + command.code
        width: ListView.view.width - Theme.spaceS
        height: Math.max(Theme.touchTargetSize, Theme.scaled(48), contentItem.implicitHeight + 2
        * Theme.spaceS)
        enabled: !command.reason
        highlighted: ListView.isCurrentItem
        focusPolicy: Qt.StrongFocus
        activeFocusOnTab: true
        Accessible.name: command.title
        Accessible.description: command.reason || command.keys.join(", ")
        background: Rectangle {
        radius: row.highlighted ? Theme.radiusLarge : Theme.radiusMedium
        color: row.highlighted ? Theme.primaryContainer : row.hovered
        ? Theme.surfaceContainerHighest : Theme.surfaceContainer
        // REQ-A11Y-037: keyboard focus on a result or its list keeps a >= 2 px ring.
        border.width: row.activeFocus || (list.activeFocus && row.ListView.isCurrentItem)
        ? Theme.focusStrokeWidth : 0
        border.color: Theme.focusRingColor
    }
        contentItem: RowLayout {
        spacing: Theme.spaceM
        MaterialIcon {
        symbol: row.command.symbol
        color: row.highlighted ? Theme.onPrimaryContainer : Theme.onSurfaceVariant
    }
        ColumnLayout {
        Layout.fillWidth: true
        Layout.minimumWidth: 0
        spacing: 0
        Label {
        Layout.fillWidth: true
        Layout.minimumWidth: 0
        text: row.command.title
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontLarger
        color: row.highlighted ? Theme.onPrimaryContainer : Theme.onSurface
        wrapMode: Text.WrapAtWordBoundaryOrAnywhere
    }
        Label {
        visible: !!row.command.reason
        Layout.fillWidth: true
        Layout.minimumWidth: 0
        text: row.command.reason
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontSmaller
        color: row.highlighted ? Theme.onPrimaryContainer : Theme.onSurfaceVariant
        wrapMode: Text.Wrap
    }
    }
        Label {
        Layout.maximumWidth: row.width * 0.45
        text: row.command.keys.join(" · ") || "—"
        color: row.highlighted ? Theme.onPrimaryContainer : Theme.onSurfaceVariant
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontSmaller
        wrapMode: Text.WrapAnywhere
    }
    }
    }
    }
    }
        // REQ-UX-023: command query uses the product-owned bounded async clipboard
        // policy; plain-text mode preserves literal pasted text.
        FilenamePastePolicy {
        id: queryPaste
        target: query
        plainText: true
    }
    }
