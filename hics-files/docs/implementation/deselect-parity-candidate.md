# Explicit deselection route parity candidate — REQ-SEL-990

Base: `6cd8d4e1afdd8c69f97a8160498ac760cdc28c3e`, after preceding ordinary UI candidates. Status remains partial.

## Defect and minimal repair

The status button and palette invoke `FileView.clearVisibleSelection`, which formerly called the root `directoryModel` even in the Columns view. The keyboard Ctrl+Shift+Space branch and ordinary context menu instead called `activeDirectoryModel`. Native `ColumnsView.acquire` attaches each column model to the owner's selection context; `attachSelectionContext` in the folder model shim connects ownership/projection updates; `selection.rs::share_selection_context` clones the owner's `Arc`. The local `clear_selection` returns when that specific model is projecting, then for normal folders clears the shared context and publishes. Thus independent root and active-column projection states made the two input modalities disagree. The explicit actions now converge on the active model helper, with no change to the native model or other selection gestures; busy, switching, inline editing, modal and preedit block the explicit action.

## Actual independent Qt probe

From `hics-files` with Qt 6.12.1 and private disk-backed `TMPDIR`:

```sh
python3 scripts/test-deselect-parity.py
```

The fixture reads the actual helper, active-model and retained-selection bindings, Ctrl+Shift+Space dispatch branch, production ToolbarButton and HicsMenuItem callbacks and controls, command registry action and dispatch; it uses actual Qt Quick Test key and pointer events and compiled EN/RU catalogues. The two panes have separate recording selection contexts; each root/column pair shares one context and models the native per-instance projection guard. It does not instantiate the native FolderModel, full FileView, real desktop palette popup, or physical compositor. Its registry route invokes the actual action dispatch, not a separate click on the native palette. The editing and preedit states are simulated. Archive-local selection and tree-specific keyboard routing are not covered.

Red before repair, both EN/RU: four failed cases (root projecting / active ready: status retained 3 vs keyboard cleared; active projecting / root ready: status cleared vs keyboard retained 3; split secondary root projecting: status failed; busy active model: keyboard incorrectly cleared). Ordinary root and empty controls passed. Green after repair, both EN/RU: six cases plus setup/cleanup, 8 passed / 0 failed for each locale. Each nonempty route invokes keyboard, actual status mouse click, actual context mouse click and registry action, for both independent projection directions, ordinary root, split active second pane and blocked states; the inactive pane remains selected. Empty status absent, context and registry unavailable, keyboard preserves empty selection.

This targets a concrete missing §3.7 paired route, not every action required by REQ-SEL-990. Native full paired interaction matrix, actual model lifecycle, mouse/keyboard through the complete app, and formal historical journal acceptance remain open. No status change.
