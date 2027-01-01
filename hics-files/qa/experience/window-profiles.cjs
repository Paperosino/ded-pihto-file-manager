const assert = require("node:assert/strict")
const fs = require("node:fs")
const vm = require("node:vm")
const source = name => fs.readFileSync("qml/Hics/Files/" + name, "utf8")
const windowProfiles = {}, contexts = {}
vm.runInNewContext(source("WindowProfiles.js"), windowProfiles)
vm.runInNewContext(source("ContextLayout.js"), contexts)
const order = JSON.parse(source("ToolbarEditor.qml").match(/property var defaults: (\[[^\]]+\])/)[1])
const initial = {version: 1, compact: true, small: {labels:false, order, hidden:[]},
    full: {labels:true, order, hidden:[]}}
const {preset, clone, review, same, differences, identify} = windowProfiles
const templates = [0,1,2].map(n => preset(n, initial, contexts.defaults))
const [basic, extended, pro] = templates
assert.equal(basic.layout.toolbar.small.hidden.length > 0, true)
assert.equal(extended.layout.toolbar.compact, false)
assert.equal(pro.layout.toolbar.compact, true)
assert.equal(pro.keyboard.scheme, "orthodox")
for (const [index, t] of templates.entries()) {
    assert.equal(identify(t, templates), index)
    assert.equal(t.layout.places, index)
    assert.equal(t.layout.conflicts, index)
    assert.equal(t.density, Number(index === 2))
    assert.equal(t.layout.split_on_start, index === 2)
    assert.equal(t.layout.terminal_shortcut, index === 2)
    assert.equal(t.layout.toolbar.small.order.includes("@terminalPanel"), index === 2)
    for (const kind of ["file","folder","mixed","background"]) {
        const menu = t.layout.menus[kind]
        assert.equal(menu.length, contexts.defaults(kind).length)
        assert(menu.every(row => !row.hidden))
        if (kind !== "background") {
            assert.equal(menu.find(row => row.id === "deletePermanent").group, "transfer")
            assert.equal(menu.find(row => row.id === "copyUri").group === "", index === 2)
            assert.equal(menu.find(row => row.id === "all").group === "selection", index !== 0)
        }
    }
}
const manual = clone(basic)
manual.density = 2
manual.keyboard.bindings.custom = ["Alt+9"]
manual.layout.toolbar.presets = [{name: "Preset"}]
assert(same(review(manual, pro, false, false, true), pro), "undo must reproduce the exact stored snapshot")
const retained = review(manual, pro, true, true)
assert.equal(identify(retained, templates), -1)
assert.equal(retained.density, 2)
assert(same(retained.keyboard, manual.keyboard))
assert.equal(retained.layout.toolbar.presets[0].name, "Preset")
retained.keyboard.bindings.custom.pop()
retained.layout.toolbar.small.order.pop()
assert.equal(manual.keyboard.bindings.custom.length, 1)
assert(same(preset(2, initial, contexts.defaults), pro))
assert.equal(differences(basic, pro).length, 8)
assert(same({a:1,b:[2]}, {b:[2],a:1}))
assert(!same([1,2], [2,1]))
assert.throws(() => preset(3, initial, contexts.defaults))
console.log("PASS preset matrix, menu safety, custom changes, isolation and retained choices")
