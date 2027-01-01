// One projection for the editor preview and the live menu. No callback,
// command text or filesystem target comes from a saved profile.
function context(selectedCount, directory) {
    return selectedCount > 1 ? "mixed" : directory ? "folder" : "file"
}

function defaults(kind) {
    const rows = []
    function add(group, ids) {
        for (const id of ids)
            rows.push({id, group, hidden: false})
    }
    if (kind !== "background") {
        add("", ["open"])
        if (kind === "file")
            add("", ["openWith"])
        add("", ["copy", "cut"])
    }
    add("", ["paste"])
    add("paste", ["pasteMove", "pasteCopy", "pasteLink"])
    if (kind === "background") {
        add("", ["newFolder", "newFile", "createTemplate"])
    } else {
        if (kind === "folder")
            add("", ["pasteInto"])
        add("", ["rename", "groupSelection", "moveTo"])
        add("transfer", ["copyTo", "newFolder", "copyPath", "copyUri", "copyName"])
        add("selection", ["all", "invert", "clear"])
        add("", ["trash", "deletePermanent", "properties"])
    }
    return rows
}

// Keep unavailable contributions in the saved order for later reactivation.
// An empty stored list means first use. Hiding every command is explicit.
function reconcile(saved, catalog) {
    const result = []
    const seen = new Set()
    for (const row of (saved || []).concat(catalog)) {
        if (!seen.has(row.id)) {
            seen.add(row.id)
            result.push({id: row.id, group: row.group, hidden: row.hidden})
        }
    }
    return result
}

// Group position follows its first visible member. An unavailable command
// must not create an empty submenu or influence the position of a live one.
function project(rows, catalog) {
    const available = new Set(catalog.map(row => row.id))
    const result = []
    const groups = new Map()
    for (const row of rows) {
        if (row.hidden || !available.has(row.id))
            continue
        if (!row.group) {
            result.push({group: "", ids: [row.id]})
            continue
        }
        if (!groups.has(row.group)) {
            const section = {group: row.group, ids: []}
            groups.set(row.group, section)
            result.push(section)
        }
        groups.get(row.group).ids.push(row.id)
    }
    return result
}
