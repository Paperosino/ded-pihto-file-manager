pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

Dialog {
    id: center
    required property string telemetryDisclosure
    required property var commands
    required property var host
    required property bool canEditArt
    required property bool toolbarCustom
    required property bool contextCustom
    signal launch(string code)
    property string pending: ""
    readonly property var prefs: hicsPreferences
    readonly property var view: host.activeFileView
    readonly property var folder: host.activeFolder
    readonly property var groups: [qsTr("All"), qsTr("General"), qsTr("Appearance"),
                                   qsTr("Navigation"), qsTr("Accessibility"), qsTr("Current folder"),
                                   qsTr("Privacy and devices"), qsTr("File operations"),
                                   qsTr("Toolbars and menus"), qsTr("Search"), qsTr("Shortcuts"),
                                   qsTr("Advanced")]
    function setting(group, key, title, words, initial, values, names) {
        return {group, key, title, words, initial, values, names};
    }
    function link(group, key, title, words, modified) {
        return {group, key, title, words, modified};
    }
    function bits(key) {
        return key === "age" ? 3 : key === "large" ? 12 : 16;
    }
    function current(row) {
        switch (row.key) {
        case "age": case "large": case "executable":
            return prefs.rowRules & bits(row.key);
        case "showHidden": return !!folder?.showHidden;
        case "purpose": return view.viewPurpose;
        case "art": return host.folderDecorations[view.zoomFolder] ? 1 : 0;
        case "sizeUnits": return prefs.sizeUnits || Format.sizeUnitName();
        default: return prefs[row.key];
        }
    }
    function choose(row, next) {
        const key = row.key;
        if (row.modified) {
            pending = key;
            close();
        } else if (key === "showHidden") {
            if (next !== folder.showHidden)
                view.currentIndex = folder.toggleHidden(view.currentIndex);
        } else if (key === "purpose") {
            if (folder.choosePurpose(next))
                view.reloadColumnWidths();
        } else if (key === "art") {
            host.editFolderArt(next);
        } else if (["age", "large", "executable"].includes(key)) {
            prefs.requestRowRules((prefs.rowRules & ~bits(key)) | next);
        } else if (key === "telemetryEnabled") {
            prefs.requestTelemetry(next);
        } else {
            prefs["request" + key.charAt(0).toUpperCase() + key.slice(1)](next);
        }
    }
    readonly property var rows: [
        link(3, "findWindowTab", qsTranslate("HicsFileManager", "Find tabs and windows"),
             qsTr("tabs panes sessions"), () => false),
        link(3, "historyList", qsTranslate("HicsFileManager", "Navigation history"),
             qsTr("back forward visits"), () => false),
        link(7, "openTrash", qsTranslate("HicsFileManager", "Trash"),
             qsTr("delete undo restore"), () => false),
        link(9, "indexSettings", qsTranslate("SearchDialog", "Index settings"),
             qsTr("folders exclusions search data"), () => false),
        link(8, "editToolbar", qsTr("Customize toolbar"), qsTr("buttons address bar layout"), () => toolbarCustom),
        link(8, "editContextMenus", qsTr("Customize context menus"), qsTr("right click menu"), () => contextCustom),
        link(10, "keyboardEdit", qsTr("Edit shortcuts"), qsTr("keyboard bindings keys"), () => prefs.bindingsJson !== "{}"),
        link(11, "customActions", qsTr("Custom actions"), qsTr("commands scripts"), () => !!folder && (JSON.parse(folder.actionPresets() || "null") || []).length > 0),
        link(1, "windowProfiles", qsTr("Window profiles"), qsTr("standard extended professional custom conflicts split terminal"), () => !!host.windowProfileManaged),
        link(11, "transfer", qsTr("Transfer settings"), qsTr("export import rollback backup"), () => false),
        setting(1, "singleClickOpen", qsTr("Open with a single click"), qsTr("one click double click mouse"), false),
        setting(1, "selectionBoxes", qsTr("Selection checkboxes"), qsTr("tick marks selection"), false),
        setting(1, "hoverPreview", qsTr("Preview on hover"), qsTr("tooltip"), false),
        setting(7, "renameSelectBasenameOnly", qsTr("Select only the name when renaming files"), qsTr("extension"), true),
        setting(3, "dragOpenFolderMs", qsTr("Open folders on drag (ms)"), qsTr("delay"), 700, [600, 700, 800, 900]),
        setting(7, "scrollLimit", qsTr("Autoscroll speed (px/s)"), qsTr("drag"), 1200, [400, 800, 1200, 1600, 2000]),
        setting(2, "qtAppearance", qsTr("Use Qt system appearance"), qsTr("desktop icons"), false),
        setting(2, "themeMode", qsTr("Color scheme"), qsTr("theme dark light"), 0, [0, 1, 2],
                [qsTr("System"), qsTr("Light"), qsTr("Dark")]),
        setting(2, "density", qsTr("Interface density"), qsTr("density"), 0, [1, 0, 2],
                [qsTr("Compact"), qsTr("Regular"), qsTr("Touch")]),
        setting(2, "sizeUnits", qsTr("File size units"), qsTr("bytes"), "si", ["si", "iec", "bytes"],
                ["SI", "IEC", qsTr("Exact bytes")]),
        setting(2, "listThumbnailSize", qsTr("List thumbnail size"), qsTr("images"), 0, [0, 32, 48, 64],
                [qsTr("Default"), "32", "48", "64"]),
        setting(2, "iconCaption", qsTr("Second line under icons"), qsTr("caption"), 5, [0, 1, 2, 3, 4, 5],
                [qsTr("File or folder"), qsTr("File size"), qsTr("Modified"), qsTr("File type"),
                 qsTr("Image dimensions"), qsTr("No second line")]),
        setting(2, "age", qsTr("Highlight old documents"), qsTr("row rules"), 0, [0, 1, 2, 3],
                [qsTr("Off"), qsTr("30 days"), qsTr("90 days"), qsTr("365 days")]),
        setting(2, "large", qsTr("Highlight large files"), qsTr("row rules"), 0, [0, 4, 8, 12],
                [qsTr("Off"), qsTr("100 MiB"), qsTr("1 GiB"), qsTr("10 GiB")]),
        setting(2, "executable", qsTr("Highlight executable files"), qsTr("row rules"), 0, [0, 16],
                [qsTr("Off"), qsTr("On")]),
        setting(4, "uiScale", qsTr("Interface scale (%)"), qsTr("zoom text"), 100, [100, 125, 150, 175, 200]),
        setting(4, "reduceMotion", qsTr("Reduce motion"), qsTr("animations"), false),
        setting(4, "highContrast", qsTr("High contrast"), qsTr("visibility"), false),
        setting(6, "autoMountRemovable", qsTr("Mount removable drives automatically"), qsTr("USB"), false),
        setting(6, "telemetryEnabled", qsTr("Telemetry"), qsTr("diagnostics"), false),
        setting(5, "showHidden", qsTranslate("HicsFileManager", "Show hidden files"), "", false),
        setting(5, "purpose", qsTr("Folder profile"), qsTr("view columns"), 0, [0, 1, 2, 3, 4],
                [qsTr("Default"), qsTr("Photos"), qsTr("Downloads"), qsTr("Code"), qsTr("Documents")]),
        setting(5, "art", qsTr("Appearance of this folder"), qsTr("cover icon color"), 8, [0,1,2,3,4,5,6,7,8],
                [qsTr("Primary color"), qsTr("Secondary color"), qsTr("Tertiary color"), qsTr("Neutral color"),
                 qsTr("Folder icon"), qsTr("Folder with star"), qsTr("Open folder icon"),
                 qsTr("Use selected image as cover"), qsTr("Reset folder appearance")]),
        {group: 5, key: "sort", title: qsTr("Sorting…"), words: qsTr("multi-level grouping"),
         modified: () => !!folder && (folder.sortField !== 2 || folder.sortDescending || folder.secondarySort !== 0 || folder.groupField !== 0)}
    ]
    function changed(row) {
        if (row.modified)
            return row.modified();
        if (row.key === "art")
            return current(row) !== 0;
        return current(row) !== row.initial;
    }
    readonly property var results: rows.filter(row => {
        if (only.checked && !changed(row))
            return false;
        if (!search.text.trim())
            return sections.currentIndex <= 0 || row.group === sections.currentIndex ||
                   (row.key === "windowProfiles" && [3, 7].includes(sections.currentIndex));
        const haystack = (row.title + " " + row.words + " " + row.key + " " + groups[row.group]).toLowerCase();
        return search.text.trim().toLowerCase().split(/\s+/).every(word => haystack.includes(word));
    })
    objectName: "settingsCenter"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(780), parent.width - Theme.spaceL)
    height: Math.min(Theme.scaled(640), parent.height - Theme.spaceL)
    padding: Theme.dialogInset
    modal: true
    closePolicy: Popup.CloseOnEscape
    onAboutToShow: {
        search.clear();
        only.checked = false;
        sections.currentIndex = 0;
        list.positionViewAtBeginning();
    }
    onOpened: search.forceActiveFocus()
    onAboutToHide: settingsPaste.invalidateScope()
    onClosed: {
        const code = pending;
        pending = "";
        host.activeFileView.focusContent();
        if (code)
            Qt.callLater(() => center.launch(code));
    }
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusDialog
        border.color: Theme.outline
    }
    FilenamePastePolicy {
        id: settingsPaste
        target: search
        plainText: true
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceS
        RowLayout {
            Layout.fillWidth: true
            Label {
                text: qsTr("Settings")
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontHeadline
                color: Theme.onSurface
                Layout.fillWidth: true
                elide: Text.ElideRight
            }
            ToolbarButton {
                text: qsTr("Close")
                symbol: "close"
                compact: true
                onClicked: center.close()
            }
        }
        TextField {
            id: search
            QueryTools { editor: search; scopeFocused: center.activeFocus; pastePolicy: settingsPaste }
            objectName: "settingsSearch"
            Layout.fillWidth: true
            Layout.preferredHeight: Math.max(Theme.fieldHeight, contentHeight + Theme.spaceXS)
            placeholderText: qsTr("Find a setting")
            Accessible.name: placeholderText
            maximumLength: 256
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontBodyLarge
            leftPadding: Theme.spaceL
            color: Theme.onSurface
            placeholderTextColor: Theme.onSurfaceVariant
            background: Rectangle {
                radius: height / 2
                color: Theme.surfaceContainerHighest
                border.color: search.activeFocus ? Theme.focusRingColor : Theme.outline
                border.width: search.activeFocus ? Theme.focusStrokeWidth : 1
            }
            ContextMenu.menu: TextPasteMenu {
                editor: search
                policy: settingsPaste
            }
            onTextChanged: {
                if (text.trim())
                    sections.currentIndex = 0;
                list.currentIndex = 0;
                list.positionViewAtBeginning();
            }
            onAccepted: {
                if (!settingsPaste.confirmationBlocked && list.currentItem)
                    list.currentItem.focusControl();
            }
        }
        TextPasteStatus {
            policy: settingsPaste
        }
        RowLayout {
            Layout.fillWidth: true
            ToolbarButton {
                id: sections
                objectName: "settingsSection"
                property int currentIndex: 0
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                text: center.groups[currentIndex]
                trailingSymbol: "expand_more"
                wrapText: true
                onClicked: categories.popup()
                HicsMenu {
                    id: categories
                    Repeater {
                        model: center.groups
                        delegate: MenuOption {
                            required property int index
                            required property string modelData
                            objectName: "category_" + index
                            text: modelData
                            checked: sections.currentIndex === index
                            onTriggered: {
                                search.clear();
                                sections.currentIndex = index;
                                list.positionViewAtBeginning();
                            }
                        }
                    }
                }
            }
            ToolbarButton {
                id: only
                objectName: "settingsChangedOnly"
                Layout.maximumWidth: center.availableWidth * 0.48
                text: qsTr("Changed only")
                checkable: true
                wrapText: true
                symbol: "filter_list"
            }
        }
        ListView {
            id: list
            objectName: "settingsList"
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            model: center.results
            spacing: Theme.spaceXS
            ScrollBar.vertical: ScrollBar {}
            Label {
                anchors.centerIn: parent
                visible: list.count === 0
                text: qsTr("No matching settings")
                color: Theme.onSurfaceVariant
                font.family: Theme.fontFamily
            }
            delegate: Rectangle {
                id: card
                readonly property string reason: row.modified ? center.commands.find(a => a.code === row.key)?.reason ?? "" : ""
                required property var modelData
                required property int index
                readonly property var row: modelData
                readonly property var selected: row.modified ? null : center.current(row)
                readonly property bool dirty: center.changed(row)
                function focusControl() {
                    list.currentIndex = index;
                    list.positionViewAtIndex(index, ListView.Contain);
                    control.forceActiveFocus();
                }
                width: list.width - Theme.spaceM
                height: line.implicitHeight + Theme.spaceS * 2
                radius: Theme.spaceM
                color: Theme.surfaceContainerHighest
                RowLayout {
                    id: line
                    anchors.verticalCenter: parent.verticalCenter
                    width: parent.width - Theme.spaceL * 2
                    x: Theme.spaceL
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: Theme.spaceXS
                        Label {
                            Layout.fillWidth: true
                            text: card.row.title
                            wrapMode: Text.Wrap
                            color: Theme.onSurface
                            font.pixelSize: Theme.fontBodyLarge
                            font.family: Theme.fontFamily
                        }
                        Label {
                            Layout.fillWidth: true
                            text: card.row.key === "telemetryEnabled" ? center.telemetryDisclosure : card.reason || center.groups[card.row.group] + " · " +
                                (card.row.group === 5 ? qsTr("This folder") : qsTr("All windows"))
                            color: Theme.onSurfaceVariant
                            wrapMode: Text.Wrap
                            font.pixelSize: Theme.fontBodyMedium
                            font.family: Theme.fontFamily
                        }
                    }
                    ToolbarButton {
                        id: control
                        objectName: "setting_" + card.row.key
                        Layout.maximumWidth: line.width * 0.39
                        wrapText: true
                        enabled: !card.reason && center.prefs.ready && !center.prefs.busy &&
                            (card.row.key !== "themeMode" || !center.prefs.qtAppearance) &&
                            (card.row.key !== "showHidden" || (!center.folder.sorting && !center.folder.refreshing)) &&
                            (card.row.key !== "purpose" || (center.view.mode === "list" && !center.folder.busy &&
                              !center.folder.refreshing && !center.folder.sorting)) &&
                            (card.row.key !== "art" || center.canEditArt)
                        trailingSymbol: card.row.modified ? "chevron_right" : card.row.values ? "expand_more" : ""
                        checked: card.selected === true
                        Accessible.name: card.row.title + " " + text
                        text: {
                            const r = card.row;
                            if (r.modified)
                                return card.dirty ? qsTr("Custom") : qsTr("Open");
                            if (r.key === "art")
                                return card.dirty ? qsTr("Custom") : qsTr("Default");
                            if (r.values) {
                                const i = r.values.indexOf(card.selected);
                                return r.names && i >= 0 ? r.names[i] : String(card.selected);
                            }
                            return card.selected ? qsTr("On") : qsTr("Off");
                        }
                        onActiveFocusChanged: if (activeFocus) {
                            list.currentIndex = card.index;
                            list.positionViewAtIndex(card.index, ListView.Contain);
                        }
                        onClicked: {
                            if (card.row.values)
                                choices.popup();
                            else
                                center.choose(card.row, !card.selected);
                        }
                        HicsMenu {
                            id: choices
                            Repeater {
                                model: card.row.values || []
                                delegate: MenuOption {
                                    required property int index
                                    required property var modelData
                                    text: card.row.names ? card.row.names[index] : String(modelData)
                                    checked: card.row.key !== "art" && card.selected === modelData
                                    onTriggered: center.choose(card.row, modelData)
                                }
                            }
                        }
                    }
                    ToolbarButton {
                        objectName: "reset_" + card.row.key
                        enabled: card.dirty && control.enabled
                        visible: !card.row.modified
                        compact: true
                        symbol: "restart_alt"
                        text: qsTr("Reset")
                        Accessible.name: text + " · " + card.row.title
                        onClicked: center.choose(card.row, card.row.initial)
                    }
                }
            }
        }
    }
}
