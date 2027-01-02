// Split the former shared action once, before dispatch, editing or export.
// Explicit panel bindings (including []) already describe a split profile.
function migrate(bindings, format) {
    const shared = bindings["view.terminal"];
    if (shared !== undefined && bindings.terminalPanel === undefined) {
        const keys = Array.from(format.portableKeys(shared, ["Shift+F4", "Ctrl+Alt+T"]));
        bindings.terminalPanel = keys.filter(key => key === "Ctrl+Alt+T");
        bindings["view.terminal"] = keys.filter(key => key !== "Ctrl+Alt+T");
    }
    return bindings;
}
