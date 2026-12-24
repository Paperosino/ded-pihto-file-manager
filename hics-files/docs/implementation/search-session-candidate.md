# SEARCH-113 — independent search session correction candidate

Baseline: `6cd8d4e1afdd8c69f97a8160498ac760cdc28c3e`. This is a narrow correction to dialog scope, not full virtual-search-tab/history acceptance or a status promotion.

## Observed behavior and correction

After closing an everywhere search and opening ordinary Find files for another tab, the new query reused the home scope even when its current-folder root was updated. Clear session-specific state on close, explicitly select local scope in the ordinary command, restart work on visible re-entry, and reset portable/recent mode state as appropriate. Do not cancel a portable definition load from input-change debounce. Public QML methods and properties remain unchanged against the exact baseline.

## Reproduction

Run from `hics-files` with a Qt 6.12.1 `qml` binary and a private disk-backed `TMPDIR` (not `/tmp`, `/dev/shm` or tmpfs):

```sh
export QT_BIN_DIR=/path/to/Qt/6.12.1/bin
export TMPDIR=/path/to/private/disk/scratch
python3 -B scripts/test-search-session.py
```

The fixture executes actual state functions and handlers extracted from SearchDialog.qml in Qt, substituting a recording search model and UI controls. Use `--source /path/to/unchanged/checkout/hics-files/qml/Hics/Files` for the red control. Exact baseline failed with `normal search after closing home: got file:///fixture/home / same` after asserting that a fresh query was issued. Corrected source passed scope, same-query visible re-entry, explicit local/global transitions, portable/recent transitions, and closed/late-result controls, plus a source assertion for the ordinary Find files action. Existing `check-interaction-map.py --self-test` passed (the registry action stays on one line as its parser expects). Qt DOM member comparison against unchanged HEAD passed for both changed QML types. The existing inventory has two unrelated baseline additions (`startupTabView`, `startObservers`), not changed by this correction. `check-requirements.py` passed with unchanged counts: 1705 met, 125 partial, 48 unassessed (1878 total; pre-existing OPS-130 anchor warning).

This isolated state test is not a native application, real search model, virtual directory, screenshot, or complete SEARCH-113 acceptance. The requirement remains partial. No historical review record or registry status has been modified.
