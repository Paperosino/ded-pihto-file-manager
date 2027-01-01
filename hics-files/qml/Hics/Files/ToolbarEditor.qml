pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

Dialog {
    id: editor
    required property var store
    required property var registryModel
    required property Item strip
    required property Item navigationStrip
    property bool editingNavigation: false
    readonly property var defaultNavigation: ({order:["placesButton","backButton","forwardButton","homeButton",
        "upButton","firstLocationTab","navigationPathBar"], hidden:[], percent:39, rows:0})
    readonly property var navigation: layout.navigation || defaultNavigation
    readonly property var navKeys: navigation.order.filter(key => !navigation.hidden.includes(key))
    readonly property var draftLayout: !draft ? layout : draft.compact ? draft.small : draft.full
    function changeNavigation(values: var): void {
        const next = Object.assign({}, draft)
        next[next.compact ? "small" : "full"] = Object.assign({}, draftLayout,
            {navigation:Object.assign({}, draftLayout.navigation || defaultNavigation, values)})
        draft = next
    }
    readonly property var defaults: [
        "#view", "selectionButton", "viewButton", "sortSlot", "openMenuButton",
        "#edit", "copyFilesButton", "copyToButton", "pasteFilesButton", "moveToButton", "renameButton",
        "#create", "newFolderButton", "newFileButton", "globalSearchButton", "filterButton",
        "#panels", "splitPanelButton", "pairNavigationButton", "copyToOtherPanelButton", "propertiesButton",
        "#tools", "collectionButton", "trashButton", "recoveryButton", "refreshFilesButton"
    ]
    readonly property var groups: ({"#view": qsTr("View and selection"), "#edit": qsTr("File operations"),
        "#create": qsTr("Create and find"), "#panels": qsTr("Panels and properties"), "#tools": qsTr("Tools")})
    property var profile: null
    property var draft: null
    property bool catalog: false
    property bool failed: false
    readonly property var current: profile || initial()
    readonly property var layout: current.compact ? current.small : current.full
    readonly property var editing: editingNavigation ? (draftLayout.navigation || defaultNavigation) : draftLayout
    readonly property var extras: layout.order.filter(key => key.startsWith("@"))
    readonly property var available: catalog ? registryModel.actions.filter(a => a.code && /^[A-Za-z0-9._-]{1,96}$/.test(a.code)
                                                && !editing.order.includes("@" + a.code)) : []
    readonly property var shown: {
        const keys = []
        let suppressed = false
        for (const key of layout.order) {
            if (key.startsWith("#"))
                suppressed = layout.hidden.includes(key)
            else if (!suppressed && !layout.hidden.includes(key))
                keys.push(key)
        }
        return keys
    }
    function initial(): var {
        return {version: 1, compact: true, small: {labels:false, order:defaults.slice(), hidden:[]},
                full:{labels:true, order:defaults.slice(), hidden:[]}}
    }
    function showEditor(): void {
        editingNavigation = false
        draft = JSON.parse(JSON.stringify(current))
        failed = false
        catalog = false
        open()
        list.currentIndex = 0
        list.forceActiveFocus()
    }
    function replaceLayout(order: var, hidden: var, labels: var): void {
        const next = Object.assign({}, draft)
        if (editingNavigation) {
            changeNavigation({order, hidden})
            return
        }
        next[next.compact ? "small" : "full"] = Object.assign({}, draftLayout, {order, hidden, labels})
        draft = next
    }
    function selectCompact(compact: bool): void {
        catalog = false
        draft = Object.assign({}, draft, {compact})
        list.currentIndex = 0
    }
    function titleFor(key: string): string {
        if (key === "navigationPathBar") return qsTr("Address bar")
        if (key.startsWith(":")) return qsTr("Fixed divider")
        if (key.startsWith("#")) return groups[key] || key
        if (key.startsWith("|")) return qsTr("Flexible space")
        if (key.startsWith("@")) return registryModel.actions.find(a => a.code === key.slice(1))?.title || key.slice(1)
        const button = Array.from((editingNavigation ? navigationStrip : strip).children).find(c => c.objectName === key)
        return button?.text || key
    }
    function toggleKey(key: string): void {
        const hidden = editing.hidden
        replaceLayout(editing.order, hidden.includes(key) ? hidden.filter(k => k !== key) : hidden.concat(key), editing.labels)
    }
    function insert(key: string): void {
        if (editing.order.length >= 96 || editing.order.includes(key)) return
        const order = editing.order.slice()
        const at = catalog ? order.length : Math.max(0, list.currentIndex + 1)
        order.splice(at, 0, key)
        catalog = false
        replaceLayout(order, editing.hidden, editing.labels)
        list.currentIndex = at
        list.positionViewAtIndex(at, ListView.Contain)
    }
    function addSpace(prefix: string): void {
        let n = 1
        while (editing.order.includes(prefix + n)) ++n
        insert(prefix + n)
    }
    function remove(key: string): void {
        replaceLayout(editing.order.filter(k => k !== key), editing.hidden.filter(k => k !== key), editing.labels)
    }
    function move(from: int, to: int): void {
        const order = editing.order.slice()
        if (from < 0 || from >= order.length || from === to || to < 0 || to >= order.length) return
        let end = from + 1
        if (order[from].startsWith("#")) {
            while (end < order.length && !order[end].startsWith("#")) ++end
            const block = order.splice(from, end - from)
            if (to > from) {
                if (from >= order.length) return
                to = Math.max(from, to - block.length) + 1
                while (to < order.length && !order[to].startsWith("#")) ++to
            } else {
                while (to > 0 && !order[to].startsWith("#")) --to
            }
            order.splice(to, 0, ...block)
        } else {
            const key = order.splice(from, 1)[0]
            order.splice(to, 0, key)
        }
        replaceLayout(order, editing.hidden, editing.labels)
        list.currentIndex = to
        list.positionViewAtIndex(to, ListView.Contain)
    }
    function apply(): void {
        if (!store.saveToolbarProfile(JSON.stringify(draft))) {
            failed = true
            return
        }
        profile = draft
        close()
    }
    Component.onCompleted: profile = JSON.parse(store.toolbarProfile() || "null")
    onClosed: {
        catalog = false
        draft = null
    }
    objectName: "toolbarEditor"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(620), parent ? parent.width - Theme.spaceL : Theme.scaled(620))
    height: Math.min(Theme.scaled(710), parent ? parent.height - Theme.spaceL : Theme.scaled(710))
    padding: Theme.dialogInset
    modal: true
    closePolicy: Popup.CloseOnEscape
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusDialog
        border.color: Theme.outline
        border.width: 1
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceS
        Label {
            Layout.fillWidth: true
            text: qsTr("Customize toolbar")
            color: Theme.onSurface
            font.pixelSize: Theme.iconStandard
            wrapMode: Text.Wrap
        }
        RowLayout {
            ToolbarButton {
                onClicked: editor.selectCompact(true)
                objectName: "toolbarCompact"
                text: qsTr("Compact")
                checked: !!editor.draft?.compact
            }
            ToolbarButton {
                onClicked: editor.selectCompact(false)
                objectName: "toolbarFull"
                text: qsTr("Full")
                checked: !editor.draft?.compact
            }
            Item { Layout.fillWidth: true }
            ToolbarButton {
                objectName: "toolbarNavigation"
                onClicked: {
                    editor.catalog = false
                    editor.editingNavigation = !editor.editingNavigation
                    list.currentIndex = 0
                    list.positionViewAtBeginning()
                }
                text: qsTr("Navigation")
                symbol: "explore"
                compact: editor.width < Theme.scaled(560)
                checked: editor.editingNavigation
            }
            ToolbarButton {
                onClicked: editor.replaceLayout(editor.editing.order, editor.editing.hidden, !editor.editing.labels)
                visible: !editor.editingNavigation
                objectName: "toolbarLabels"
                text: qsTr("Labels")
                symbol: "view_list"
                compact: editor.width < Theme.scaled(480)
                checked: editor.draftLayout.labels
            }
        }
        RowLayout {
            ToolbarButton {
                visible: editor.editingNavigation
                objectName: "toolbarRowsMode"
                text: !editor.editing.rows ? qsTr("Auto") : editor.editing.rows === 1 ? qsTr("One row") : qsTr("Two rows")
                onClicked: editor.changeNavigation({rows:(editor.editing.rows + 1) % 3})
            }
            ToolbarButton {
                visible: editor.editingNavigation
                objectName: "toolbarPathWidth"
                //: %1 is the minimum address bar width as a percentage of the toolbar.
                text: qsTr("Address %1%").arg(editor.editing.percent || 39)
                onClicked: {
                    const sizes = [35, 39, 45, 50]
                    editor.changeNavigation({percent:sizes[(sizes.indexOf(editor.editing.percent) + 1) % 4]})
                }
            }
            ToolbarButton {
                visible: editor.editingNavigation
                enabled: editor.editing.order.length < 11
                objectName: "toolbarDivider"
                text: qsTr("Fixed divider")
                symbol: "vertical_align_center"
                compact: true
                onClicked: editor.addSpace(":")
            }
            ToolbarButton {
                onClicked: editor.catalog = !editor.catalog
                visible: !editor.editingNavigation
                objectName: "toolbarCatalog"
                text: editor.catalog ? qsTr("Back") : qsTr("Add command")
                symbol: editor.catalog ? "arrow_back" : "add"
                enabled: editor.catalog || editor.editing.order.length < 96
            }
            ToolbarButton {
                onClicked: editor.addSpace("|")
                objectName: "toolbarSpace"
                text: qsTr("Flexible space")
                symbol: "add"
                visible: !editor.catalog
                enabled: editor.editing.order.length < (editor.editingNavigation ? 11 : 96)
                compact: editor.width < Theme.scaled(480)
            }
            Item { Layout.fillWidth: true }
            ToolbarButton {
                onClicked: editor.replaceLayout(editor.editing.order, editor.editing.order.slice(), editor.editing.labels)
                objectName: "toolbarClear"
                text: qsTr("Hide all")
                symbol: "remove"
                visible: !editor.catalog && !editor.editingNavigation
                compact: true
            }
        }
        ListView {
            id: list
            objectName: "toolbarRows"
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumHeight: 0
            clip: true
            model: editor.visible ? (editor.catalog ? editor.available.length : editor.editing.order.length) : 0
            currentIndex: 0
            keyNavigationEnabled: true
            ScrollBar.vertical: ScrollBar {}
            delegate: Rectangle {
                id: row
                required property int index
                readonly property string key: editor.catalog ? "@" + (editor.available[index]?.code ?? "") : editor.editing.order[index] ?? ""
                readonly property bool group: key.startsWith("#")
                readonly property bool removable: key.startsWith("@") || key.startsWith("|") || key.startsWith(":")
                readonly property bool hidden: editor.editing.hidden.includes(key)
                objectName: "toolbarRow-" + key
                width: list.width - Theme.spaceL
                height: Theme.touchTargetSize + Theme.spaceXS
                color: handle.pressed || ListView.isCurrentItem ? Theme.primaryContainer : group ? Theme.surfaceContainer : "transparent"
                radius: Theme.radiusMedium
                RowLayout {
                    anchors.fill: parent
                    spacing: Theme.spaceXS
                    Item {
                        visible: !editor.catalog
                        Layout.preferredWidth: Theme.touchTargetSize
                        Layout.fillHeight: true
                        MaterialIcon {
                            anchors.centerIn: parent
                            symbol: "menu"
                            color: Theme.onSurfaceVariant
                        }
                        MouseArea {
                            id: handle
                            onPressed: list.currentIndex = row.index
                            onReleased: mouse => {
                                const pos = mapToItem(list.contentItem, mouse.x, mouse.y)
                                const to = Math.max(0, Math.min(list.count - 1, Math.floor(pos.y / row.height)))
                                editor.move(row.index, to)
                            }
                            objectName: "toolbarDrag-" + row.key
                            anchors.fill: parent
                            preventStealing: true
                            cursorShape: pressed ? Qt.ClosedHandCursor : Qt.OpenHandCursor
                        }
                    }
                    Label {
                        Layout.fillWidth: true
                        Layout.minimumWidth: 0
                        text: editor.titleFor(row.key)
                        textFormat: Text.PlainText
                        font.bold: row.group
                        elide: Text.ElideRight
                        color: row.hidden ? Theme.onSurfaceVariant : Theme.onSurface
                    }
                    ToolbarButton {
                        onClicked: editor.move(row.index, row.index - 1)
                        text: qsTr("Move up")
                        symbol: "arrow_upward"
                        compact: true
                        enabled: row.index > 0
                        visible: !editor.catalog
                    }
                    ToolbarButton {
                        onClicked: editor.move(row.index, row.index + 1)
                        text: qsTr("Move down")
                        symbol: "arrow_downward"
                        compact: true
                        enabled: row.index + 1 < list.count
                        visible: !editor.catalog
                    }
                    ToolbarButton {
                        onClicked: editor.catalog ? editor.insert(row.key) : row.removable ? editor.remove(row.key) : editor.toggleKey(row.key)
                        enabled: row.key !== "navigationPathBar"
                        objectName: "toolbarToggle-" + row.key
                        text: editor.catalog ? qsTr("Add command") : row.removable ? qsTr("Remove") : row.hidden ? qsTr("Show") : qsTr("Hide")
                        symbol: editor.catalog ? "add" : row.removable ? "remove" : "visibility"
                        Accessible.name: text + " " + editor.titleFor(row.key)
                        checked: !editor.catalog && !row.removable && !row.hidden
                        compact: true
                    }
                }
            }
        }
        Label {
            Layout.fillWidth: true
            visible: editor.failed
            text: qsTr("Cannot save this layout.")
            color: Theme.onSurface
            wrapMode: Text.Wrap
        }
        RowLayout {
            ToolbarButton {
                onClicked: {
                    editor.catalog = false
                    editor.draft = editor.initial()
                }
                objectName: "toolbarReset"
                text: qsTr("Reset both layouts")
                symbol: "restart_alt"
                compact: editor.width < Theme.scaled(530)
            }
            Item { Layout.fillWidth: true }
            ToolbarButton {
                onClicked: editor.reject()
                text: qsTr("Cancel")
                symbol: "close"
                compact: editor.width < Theme.scaled(460)
            }
            ToolbarButton {
                onClicked: editor.apply()
                objectName: "toolbarApply"
                text: qsTr("Apply")
                symbol: "check"
                checked: true
            }
        }
    }
}
