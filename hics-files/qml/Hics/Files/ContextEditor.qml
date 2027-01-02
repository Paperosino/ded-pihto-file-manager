pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import "ContextLayout.js" as Layouts

Dialog {
    id: editor
    required property var store
    property var profileManager: null
    readonly property var kinds: ["background", "file", "folder", "mixed"]
    readonly property var names: [qsTr("Background"), qsTr("File"), qsTr("Folder"), qsTr("Multiple items")]
    readonly property var groups: ["", "paste", "transfer", "selection", "more"]
    readonly property var titles: [qsTr("Top level"), qsTr("Paste as"), qsTr("File actions"), qsTr("Selection"), qsTr("More")]
    property var profile: null
    property var draft: null
    property int page: 0
    property bool preview: false
    property bool failed: false
    readonly property string kind: kinds[page]
    readonly property var rows: draft?.[kind] ?? []
    readonly property var labels: ({
        paste: qsTranslate("FileView", "Paste"),
        newFolder: qsTranslate("FileView", "Create folder"),
        newFile: qsTranslate("FileView", "Create file"),
        createTemplate: qsTranslate("FileView", "Create from template…"),
        open: qsTranslate("FileView", "Open", "verb"),
        openTab: qsTranslate("HicsFileManager", "Open in new tab"),
        openOtherPane: qsTranslate("HicsFileManager", "Open in other pane"),
        sendTo: qsTranslate("FileView", "Send to…"),
        openWith: qsTranslate("FileView", "Open with…"),
        copy: qsTranslate("FileView", "Copy"),
        cut: qsTranslate("FileView", "Cut", "verb"),
        pasteMove: qsTranslate("FileView", "Move"),
        pasteCopy: qsTranslate("FileView", "Copy"),
        pasteLink: qsTranslate("FileView", "Link"),
        pasteInto: qsTranslate("FileView", "Paste into folder"),
        rename: qsTranslate("FileView", "Rename"),
        groupSelection: qsTranslate("FileView", "New folder with selection…"),
        moveTo: qsTranslate("FileView", "Move to…"),
        copyTo: qsTranslate("FileView", "Copy to…"),
        copyPath: qsTranslate("FileView", "Copy path"),
        copyUri: qsTranslate("FileView", "Copy URI"),
        copyName: qsTranslate("FileView", "Copy name"),
        all: qsTranslate("FileView", "Select all"),
        invert: qsTranslate("FileView", "Invert selection"),
        clear: qsTranslate("FileView", "Deselect"),
        trash: qsTranslate("FileView", "Move to trash"),
        deletePermanent: qsTranslate("FileView", "Delete permanently…"),
        properties: qsTranslate("FileView", "Properties")
    })
    readonly property var shown: {
        const catalog = Layouts.defaults(kind)
        const result = []
        if (preview) {
            for (const section of Layouts.project(rows, catalog)) {
                if (section.group)
                    result.push({title: titles[groups.indexOf(section.group)]})
                for (const key of section.ids)
                    result.push({id: key, group: section.group})
            }
        } else {
            const ids = new Set(catalog.map(row => row.id))
            for (let i = 0; i < rows.length; i++) {
                if (ids.has(rows[i].id))
                    result.push(Object.assign({}, rows[i], {position: i}))
            }
        }
        return result
    }

    function showEditor(): void {
        const next = {version: 1}
        for (const key of kinds)
            next[key] = Layouts.reconcile(profile?.[key], Layouts.defaults(key))
        page = 0
        preview = false
        failed = false
        draft = next
        list.positionViewAtBeginning()
        open()
    }
    function replaceRows(next: var): void {
        const updated = Object.assign({}, draft)
        updated[kind] = next
        draft = updated
    }
    function change(index: int, delta: int, group: string, hidden: bool): void {
        const next = rows.slice()
        const from = shown[index].position
        const to = shown[index + delta].position
        next[from] = {id: next[from].id, group, hidden}
        if (delta)
            next.splice(to, 0, next.splice(from, 1)[0])
        replaceRows(next)
        list.currentIndex = index + delta
        list.positionViewAtIndex(list.currentIndex, ListView.Contain)
    }
    function apply(): void {
        const next = {version: 1}
        for (const key of kinds) {
            if (JSON.stringify(draft[key]) === JSON.stringify(Layouts.defaults(key)))
                next[key] = []
            else
                next[key] = draft[key]
        }
        if (profileManager?.layout) {
            profileManager.saveEditor(editor, "menus", next)
            return
        }
        if (!store.saveContextMenuProfile(JSON.stringify(next))) {
            failed = true
            return
        }
        profile = next
        accept()
    }
    Component.onCompleted: profile = JSON.parse(store.contextMenuProfile() || "null")
    onPageChanged: Qt.callLater(list.positionViewAtBeginning)
    onClosed: draft = null
    objectName: "contextEditor"
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(720), parent ? parent.width - Theme.spaceL : Theme.scaled(720))
    height: Math.min(Theme.scaled(680), parent ? parent.height - Theme.spaceL : Theme.scaled(680))
    padding: Theme.dialogInset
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
            Layout.fillWidth: true
            text: qsTr("Customize context menus")
            color: Theme.onSurface
            font.pixelSize: Theme.iconStandard
            wrapMode: Text.Wrap
        }
        RowLayout {
            ToolbarButton {
                onClicked: editor.page = (editor.page + 3) % 4
                objectName: "contextPrevious"
                text: qsTr("Previous context")
                symbol: "arrow_back"
                compact: true
            }
            Label {
                Layout.fillWidth: true
                text: editor.names[editor.page]
                horizontalAlignment: Text.AlignHCenter
                color: Theme.onSurface
                wrapMode: Text.Wrap
            }
            ToolbarButton {
                onClicked: editor.page = (editor.page + 1) % 4
                objectName: "contextNext"
                text: qsTr("Next context")
                symbol: "arrow_forward"
                compact: true
            }
            ToolbarButton {
                onClicked: editor.preview = !editor.preview
                objectName: "contextPreview"
                text: qsTr("Preview")
                symbol: "visibility"
                checked: editor.preview
                compact: editor.width < Theme.scaled(540)
            }
        }
        Item {
            Layout.fillHeight: true
            Layout.fillWidth: true
            Layout.minimumHeight: 0
            ListView {
                id: list
                readonly property bool narrow: width < Theme.scaled(540)
                readonly property int step: Theme.touchTargetSize * (narrow && !editor.preview ? 2 : 1) + Theme.spaceS
                objectName: "contextRows"
                width: parent.width
                height: Math.floor(parent.height / step) * step
                clip: true
                snapMode: ListView.SnapToItem
                model: editor.shown
                ScrollBar.vertical: ScrollBar {}
                delegate: Item {
                    id: row
                    required property var modelData
                    required property int index
                    readonly property string key: modelData.id ?? ""
                    readonly property string group: modelData.group ?? ""
                    readonly property bool hidden: !!modelData.hidden
                    readonly property string caption: modelData.title ?? editor.labels[key] ?? key
                    objectName: "contextRow-" + key
                    width: list.width - Theme.spaceM
                    height: list.step
                    Label {
                        anchors.left: parent.left
                        anchors.leftMargin: editor.preview && row.group ? Theme.spaceL : 0
                        anchors.right: !editor.preview && !list.narrow ? controls.left : parent.right
                        anchors.top: parent.top
                        height: list.narrow && !editor.preview ? Theme.touchTargetSize : parent.height
                        text: row.caption
                        verticalAlignment: Text.AlignVCenter
                        font.bold: !row.key
                        color: !row.key ? Theme.primary : row.hidden ? Theme.onSurfaceVariant : Theme.onSurface
                        elide: Text.ElideRight
                    }
                    RowLayout {
                        id: controls
                        anchors.right: parent.right
                        anchors.bottom: parent.bottom
                        width: list.narrow ? parent.width : Theme.scaled(350)
                        height: list.narrow ? Theme.touchTargetSize : parent.height
                        visible: !editor.preview
                        ToolbarButton {
                            onClicked: editor.change(row.index, 0, editor.groups[(editor.groups.indexOf(row.group) + 1) % editor.groups.length], row.hidden)
                            objectName: "contextGroup-" + row.key
                            Layout.fillWidth: true
                            Layout.minimumWidth: 0
                            text: editor.titles[editor.groups.indexOf(row.group)]
                            Accessible.name: row.caption + " · " + text
                            symbol: "chevron_right"
                        }
                        ToolbarButton {
                            onClicked: editor.change(row.index, -1, row.group, row.hidden)
                            objectName: "contextUp-" + row.key
                            text: qsTr("Move up")
                            Accessible.name: text + " " + row.caption
                            symbol: "arrow_upward"
                            compact: true
                            enabled: row.index > 0
                        }
                        ToolbarButton {
                            onClicked: editor.change(row.index, 1, row.group, row.hidden)
                            objectName: "contextDown-" + row.key
                            text: qsTr("Move down")
                            Accessible.name: text + " " + row.caption
                            symbol: "arrow_downward"
                            compact: true
                            enabled: row.index + 1 < list.count
                        }
                        ToolbarButton {
                            onClicked: editor.change(row.index, 0, row.group, !row.hidden)
                            objectName: "contextToggle-" + row.key
                            text: row.hidden ? qsTr("Show") : qsTr("Hide")
                            Accessible.name: text + " " + row.caption
                            symbol: row.hidden ? "visibility_off" : "visibility"
                            compact: true
                            checked: !row.hidden
                        }
                    }
                }
            }
            Label {
                anchors.centerIn: parent
                visible: editor.preview && !list.count
                text: qsTr("No visible commands")
                color: Theme.onSurface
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
            DialogActionButton {
                onClicked: editor.replaceRows(Layouts.defaults(editor.kind))
                objectName: "contextReset"
                text: qsTr("Reset this context")
                symbol: "restart_alt"
                compact: editor.width < Theme.scaled(540)
            }
            Item { Layout.fillWidth: true }
            DialogActionButton {
                onClicked: editor.reject()
                text: qsTr("Cancel")
                symbol: "close"
                compact: editor.width < Theme.scaled(460)
            }
            DialogActionButton {
                onClicked: editor.apply()
                objectName: "contextApply"
                text: qsTr("Apply")
                symbol: "check"
                checked: true
            }
        }
    }
}
