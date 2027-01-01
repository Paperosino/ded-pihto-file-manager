pragma ComponentBehavior: Bound
import QtQuick
import Hics.Files 1.0
import "ContextLayout.js" as Layouts

QtObject {
    id: projection
    property var profile: null
    readonly property Component sectionFactory: HicsMenu {}
    readonly property var titles: ({
        paste: qsTr("Paste as"), transfer: qsTr("File actions"),
        selection: qsTr("Selection"), more: qsTr("More")
    })

    // Only recompose on context or profile changes. Every item comes from
    // this FileView's factory and keeps its target identity and guards.
    function prepare(loader: var, kind: string): void {
        const rows = profile?.[kind]
        // The background factory already has the default order and a native separator.
        const nativeBackground = kind === "background" && !rows?.length
        const key = nativeBackground ? "" : kind + JSON.stringify(rows || [])
        if (loader.layoutKey !== key) {
            loader.sourceMenus = []
            loader.active = false
            loader.layoutKey = key
        }
        if (loader.active)
            return
        loader.active = true
        if (nativeBackground)
            return
        compose(loader, kind, false)
    }
    function compose(loader: var, kind: string, tree: bool): void {
        const rows = profile?.[kind]
        const menu = loader.item
        const items = new Map()
        const catalog = Layouts.defaults(kind)
        // Preview belongs to the tree only. Keep the relative order of
        // every shared action, including user-defined groups.
        if (tree)
            catalog.splice(catalog.findIndex(row => row.id === "copy"), 0,
                           {id: "quickView", group: "", hidden: false})
        const originals = new Map()
        const groups = new Map()
        const sections = Layouts.project(Layouts.reconcile(rows, catalog), catalog)
        for (const section of sections)
            for (const id of section.ids)
                groups.set(id, section.group)
        collect(menu, "", items, groups, originals)
        loader.sourceMenus = Array.from(originals.values())
        // Place groups by their position in the shared catalog first.
        // Dropping a list-only command must not move its entire subtree.
        let position = 0
        for (const section of sections) {
            const present = section.ids.filter(id => items.has(id))
            if (!present.length)
                continue
            let parentMenu = menu
            if (section.group) {
                parentMenu = originals.get(section.group) || sectionFactory.createObject(menu, {title: titles[section.group],
                    actionId: section.group === "paste" ? "pasteAs" : section.group})
                menu.insertMenu(position++, parentMenu)
            }
            let childPosition = 0
            for (const key of present) {
                const item = items.get(key)
                const index = section.group ? childPosition++ : position++
                if (parentMenu.itemAt(index) === item)
                    continue
                let from = index + 1
                while (from < parentMenu.count && parentMenu.itemAt(from) !== item)
                    ++from
                if (from < parentMenu.count)
                    parentMenu.moveItem(from, index)
                else
                    parentMenu.insertItem(index, item)
            }
        }
    }
    // Keep native items attached when only their position changes. A
    // take/reinsert cycle can leave Qt routing the first press to the popup.
    function collect(menu: var, group: string, items: var, groups: var, originals: var): void {
        for (let index = menu.count - 1; index >= 0; --index) {
            const child = menu.menuAt(index)
            if (child) {
                // Removing would destroy the QObject owners of transferred rows.
                const name = child.actionId === "pasteAs" ? "paste" : child.actionId
                collect(child, name, items, groups, originals)
                originals.set(name, menu.takeMenu(index))
            } else {
                const item = menu.itemAt(index)
                if (item && groups.has(item.actionId))
                    items.set(item.actionId, groups.get(item.actionId) === group ? item : menu.takeItem(index))
                else
                    menu.removeItem(item)
            }
        }
    }
}
