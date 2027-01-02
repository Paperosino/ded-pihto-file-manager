.pragma library

function scalePercent(value) { return Math.max(100, Math.min(200, value || 100)) }
function rounded(value, scale) { return Math.round(value * scale) }
function realSize(value, scale) { return value * scale }
function lookup(displayRoles, name, fallback) { return displayRoles[name] || fallback }
function roles(hicsPalette, themeMode, light, highContrast) {
    // Reading colours subscribes a binding to palette replacement and removal.
    const snapshot = hicsPalette.colours
    if (typeof hicsPalette.display !== "function") return snapshot
    return hicsPalette.display(themeMode, light, highContrast)
}
