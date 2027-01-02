// Pure data. Never dispatch a command while building or reviewing a profile.
function clone(value) {
    return JSON.parse(JSON.stringify(value))
}

function same(a, b) {
    if (a === b)
        return true
    if (!a || !b || typeof a !== "object" || typeof b !== "object" ||
            Array.isArray(a) !== Array.isArray(b))
        return false
    const keys = Object.keys(a)
    return keys.length === Object.keys(b).length &&
            keys.every(key => Object.prototype.hasOwnProperty.call(b, key) && same(a[key], b[key]))
}

function preset(index, initial, defaults) {
    if (![0, 1, 2].includes(index))
        throw new Error("Unknown window preset")
    const professional = index === 2
    const toolbar = clone(initial)
    toolbar.compact = index !== 1
    const frequent = ["viewButton", "sortSlot", "copyFilesButton", "pasteFilesButton",
                      "newFolderButton", "globalSearchButton", "trashButton"]
    if (index === 0)
        toolbar.small.hidden = toolbar.small.order.filter(id => !id.startsWith("#") && !frequent.includes(id))
    if (professional) {
        for (const variant of [toolbar.small, toolbar.full])
            variant.order.splice(variant.order.indexOf("#panels") + 1, 0, "@terminalPanel")
    }
    const menus = {version: 1}
    for (const kind of ["background", "file", "folder", "mixed"]) {
        menus[kind] = clone(defaults(kind))
        for (const row of menus[kind]) {
            if (index !== 0 && ["all", "invert", "clear"].includes(row.id))
                row.group = "selection"
            if (professional && ["moveTo", "copyTo", "copyPath", "copyUri", "copyName"].includes(row.id))
                row.group = ""
        }
    }
    return {
        version: 1, density: professional ? 1 : 0,
        keyboard: {version: 1, scheme: professional ? "orthodox" : "default", bindings: {}},
        layout: {toolbar, menus, places: index, conflicts: index,
                 split_on_start: professional, terminal_shortcut: professional}
    }
}

function review(current, candidate, keepDensity, keepKeys, undo) {
    if (undo)
        return clone(candidate)
    const next = clone(candidate)
    if (keepDensity)
        next.density = current.density
    if (keepKeys)
        next.keyboard = clone(current.keyboard)
    // Toolbar editor presets are a local library, not part of a window template.
    if (next.layout.toolbar && current.layout.toolbar?.presets)
        next.layout.toolbar.presets = clone(current.layout.toolbar.presets)
    return next
}

function differences(before, after) {
    const result = []
    for (const key of ["density", "keyboard"])
        if (!same(before[key], after[key]))
            result.push(key)
    for (const key of ["toolbar", "menus", "places", "conflicts", "split_on_start", "terminal_shortcut"]) {
        const left = before.layout[key]
        const right = after.layout[key]
        if (key === "toolbar" && left && right) {
            if (left.compact !== right.compact || !same(left.small, right.small) || !same(left.full, right.full))
                result.push(key)
        } else if (!same(left, right))
            result.push(key)
    }
    return result
}

function identify(current, templates) {
    return templates.findIndex(candidate => !differences(current, candidate).length)
}
