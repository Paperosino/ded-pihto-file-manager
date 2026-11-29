# View activation preference

`config.toml` lives beside `views.json` in `$XDG_CONFIG_HOME/hics-fm/`
(or `$HOME/.config/hics-fm/` when the XDG value is absent/relative).

```toml
version = 1

[view]
single_click_open = false
```

`view.single_click_open` is a boolean, default `false`. In View → Open files
and folders with one click, mouse or keyboard activation requests an atomic
save. The setting applies to both split panels after the save succeeds and
survives a restart. System double-click timing and the existing pending-open
cancellation rules remain owned by `FileView` (spec 13 §3.2, REQ-SEL-002/003).
Opening the View menu also cancels a pending activation through focus loss.

One application-owned `PreferencesModel` is exposed as `hicsPreferences`.
`initialize()` queues a bounded read (maximum 1 MiB) on the runtime's blocking
pool. The descriptor must be a regular file; a FIFO is opened nonblocking and
refused without waiting for a writer. Symlinks to regular files remain readable.
`ready`, `busy`, `error` and `details` describe the asynchronous result;
`requestSingleClickOpen(bool)` serializes changes while busy. Qt callbacks use
the bridge's weak-owner queue. No disk access happens on the UI thread. A
failed save retains the committed in-memory setting and shows an error with
a retry-loading action. The checkbox reflects committed state while saving.

Writes reread the document, retain unknown keys and comments through
`toml_edit`, sync a private temporary file beside the target, then atomically
replace the target. Serialized output is checked against the same 1 MiB limit
before publication, so a successful save stays readable. Temporary files are removed on failure. This guarantees
atomic publication, not survival of every power failure after rename; there
is no post-rename error incorrectly claiming that the old policy is active.
There is no interprocess writer lock: independent concurrent applications or
external editors can race. This slice does not claim full concurrent-writer
safety.

Malformed, unsupported-version or incorrectly typed configs load defaults
and display an error without modifying the original file. An explicit setting
change preserves the exact original bytes in `config.toml.bak`, then
`.bak.1`–`.bak.999` without overwriting existing backups, before replacement.
Backup failure prevents replacement. Files larger than the read limit and
unreadable files are never automatically replaced. This is explicit repair,
not automatic startup migration; REQ-CFG-001 is not claimed fully covered.
Other configuration families are outside this slice.

## Integration and acceptance

The bridge is registered through `build.rs` and the application creates it once,
exports it as `hicsPreferences`, then starts asynchronous initialization. Cargo.lock
pins `toml_edit =0.22.27`; comment and unknown-key preservation is why a TOML document
editor is used. No resource or qmldir additions were needed.
The old `FileView.setSingleClickOpen(bool)` remains a synchronous probe hook;
calling it breaks that view's binding and is not a production settings path.
The former environment-only setting no longer replaces persisted production state.

Stable GUI targets: `viewButton` → `viewMenu` → `singleClickOpenAction`;
status/error: `preferencesStatus`, `preferencesStatusLabel`,
`preferencesErrorLabel`, `preferencesRetryButton`. Bridge property errors are
machine codes: `invalid`, `version`, `too_large`, `read`, `write`, `worker`,
`runtime`; QML owns all translated user text. `details` is a plain-text tooltip;
parser errors include byte spans rather than potentially sensitive TOML text.

Rust checks in `preferences::tests` exercise saved-state reload, unknown-key
and comment preservation, no-clobber recovery backups, invalid boolean/version/
UTF-8, atomic rename failure cleanup, read errors and the file-size bound.
The slice owner does not run Cargo; integration results are recorded in
`docs/IMPLEMENTATION_STATUS.md`. `scripts/preferences-smoke.py` uses actual mouse
menu activation, Down/Space navigation, separate-process reload, split bindings,
explicit unsupported-version repair with a byte-for-byte backup oracle and a
non-writable-as-config destination. It supports ru/en and minimum window size.
Screenshots still require visual inspection; passing script output alone is insufficient. Do not mark REQ-SEL-002/003 met solely from these persistence tests.

Keyboard fixture follows the pinned Qt 6.12 menu implementation (Up/Down):
https://github.com/qt/qtdeclarative/blob/v6.12.0/src/quicktemplates/qquickmenu.cpp
The earlier End-key trial failed and is not acceptance evidence.
