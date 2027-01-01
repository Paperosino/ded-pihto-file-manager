// Exercise the shipped JS directly, without a second implementation.
const assert = require("node:assert/strict")
const fs = require("node:fs")
const vm = require("node:vm")
const sandbox = {}
vm.runInNewContext(fs.readFileSync("qml/Hics/Files/ContextLayout.js", "utf8"), sandbox)
const {context, defaults, project, reconcile} = sandbox
assert.equal(context(1, true), "folder")
assert.equal(context(1, false), "file")
assert.equal(context(2, true), "mixed")
assert.equal(context(2, false), "mixed")
for (const kind of ["background", "file", "folder", "mixed"]) {
    const catalog = defaults(kind)
    const ids = new Set(catalog.map(r => r.id))
    assert.equal(ids.size, catalog.length)
    assert.equal(ids.has("openWith"), kind === "file")
    assert.equal(ids.has("pasteInto"), kind === "folder")
    assert.equal(ids.has("createTemplate"), kind === "background")
    const extra = {id: "extension.example", group: "more", hidden: false}
    const rows = reconcile([extra, ...catalog].reverse(), catalog)
    const disabled = project(rows, catalog)
    assert.equal(disabled.length, project(catalog, catalog).length)
    assert(!disabled.some(g => g.group === "more"))
    assert.equal(project(rows, [...catalog, extra]).at(-1).ids[0], extra.id)
    rows[0].hidden = true
    rows[1].group = "more"
    const visible = project(rows, catalog)
    assert.equal(visible[0].group, "more")
    assert.equal(visible[0].ids[0], rows[1].id)
    assert(!visible.flatMap(g => g.ids).includes(rows[0].id))
    assert(!catalog.some(r => r.hidden))
    assert.equal(project(rows.map(r => ({...r, hidden: true})), catalog).length, 0)
}
console.log("PASS four context projections, order, grouping, hiding, provider removal and return")
