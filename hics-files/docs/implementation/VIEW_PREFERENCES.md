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
pool. `ready`, `busy`, `error` and `details` describe the asynchronous result;
`requestSingleClickOpen(bool)` serializes changes while busy. Qt callbacks use
the bridge's weak-owner queue. No disk access happens on the UI thread. A
failed save retains the committed in-memory setting and shows an error with
a retry-loading action. The checkbox reflects committed state while saving.

Writes reread the document, retain unknown keys and comments through
`toml_edit`, sync a private temporary file beside the target, then atomically
replace the target. Temporary files are removed on failure. This guarantees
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

The integration owner must add `src/preferences.rs` to `build.rs`'s QML
`rust_files`, then in `application.cpp` include
`hics-fm-qt/src/preferences.cxxqt.h` and replace the production environment
setting with:

```cpp
auto* preferences = new hics::PreferencesModel(&engine);
engine.rootContext()->setContextProperty("hicsPreferences", preferences);
preferences->initialize();
```

No resource or qmldir additions are needed. Update Cargo.lock for
`toml_edit =0.22.27`. The old `FileView.setSingleClickOpen(bool)` remains a
synchronous probe hook; calling it breaks that view's binding and is not a
production settings path. Any private probe using `HICS_FM_SINGLE_CLICK_OPEN`
should explicitly invoke that hook; the environment never replaces persisted
production state.

Stable GUI targets: `viewButton` → `viewMenu` → `singleClickOpenAction`;
status/error: `preferencesStatus`, `preferencesStatusLabel`,
`preferencesErrorLabel`, `preferencesRetryButton`. Bridge property errors are
machine codes: `invalid`, `version`, `too_large`, `read`, `write`, `worker`,
`runtime`; QML owns all translated user text. `details` is a plain-text tooltip;
parser errors include byte spans rather than potentially sensitive TOML text.

Rust checks in `preferences::tests` exercise saved-state reload, unknown-key
and comment preservation, no-clobber recovery backups, invalid boolean/version/
UTF-8, atomic rename failure cleanup, read errors and the file-size bound.
They were authored but not executed by the slice owner (Cargo/build/GUI belongs
to the integration owner). Acceptance additionally needs real mouse and
keyboard toggle, write/read in separate processes, both split panels,
failed-write UI state, malformed-config repair and fresh visual inspection in
ru/en. Do not mark REQ-SEL-002/003 met solely from these persistence tests.
