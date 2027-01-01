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
        const menu = loader.item
        const items = new Map()
        const catalog = Layouts.defaults(kind)
        const valid = new Set(catalog.map(row => row.id))
        const originals = new Map()
        collect(menu, items, valid, originals)
        loader.sourceMenus = Array.from(originals.values())
        const live = catalog.filter(row => items.has(row.id))
        for (const section of Layouts.project(Layouts.reconcile(rows, live), live)) {
            let parentMenu = menu
            if (section.group) {
                parentMenu = originals.get(section.group) || sectionFactory.createObject(menu, {title: titles[section.group],
                    actionId: section.group === "paste" ? "pasteAs" : section.group})
                menu.addMenu(parentMenu)
            }
            for (const key of section.ids)
                parentMenu.addItem(items.get(key))
        }
    }
    function collect(menu: var, items: var, valid: var, originals: var): void {
        while (menu.count > 0) {
            const index = menu.count - 1
            const child = menu.menuAt(index)
            if (child) {
                // Removing would destroy the QObject owners of transferred rows.
                collect(child, items, valid, originals)
                originals.set(child.actionId === "pasteAs" ? "paste" : child.actionId, menu.takeMenu(index))
            } else {
                const item = menu.itemAt(index)
                if (item && valid.has(item.actionId))
                    items.set(item.actionId, menu.takeItem(index))
                else
                    menu.removeItem(item)
            }
        }
    }
}
