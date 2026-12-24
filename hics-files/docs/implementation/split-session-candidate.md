# NAV-105 / UX-006 — successful secondary pane snapshot candidate

Baseline: `6cd8d4e1afdd8c69f97a8160498ac760cdc28c3e`. This is a correction to the session write boundary of one secondary pane, not multi-window, complete position/history or native acceptance.

The native listing publishes `busy=true` before the new location and reports errors before busy becomes false. The secondary view's previous location-change handler nevertheless published the requested URI immediately. If listing failed, a later launch could restore the failed address instead of the last successful secondary location. The primary pane already waits for successful listing. Now a secondary pane write requires the current active model to have completed successfully and its canonical address to match the active location. Listen to active model transitions and completion, including columns, and continue to clear the stored split explicitly when closing it. No change to native listing or session schema.

Run from `hics-files` with Qt 6.12.1 and a private disk-backed `TMPDIR`:

```sh
export QT_BIN_DIR=/path/to/Qt/6.12.1/bin
export TMPDIR=/path/to/private/disk/scratch
python3 -B scripts/test-split-session.py
```

The isolated Qt fixture executes the actual QML write gate, secondary active-location/model handlers and completion handler with recording models. Run with `--source /path/to/unchanged/HicsFileManager.qml` for the red control. Baseline failed with `pending listing cannot replace last good split: expected file:///old, got file:///missing`. Candidate passed pending/failed/successful navigation, active columns, late inactive completion, close during listing and restore transition checks. It is not a real native listing, persisted profile round trip, or multi-window Wayland test. Full NAV-105 and UX-006 remain partial; no registry status or historical review record was changed.
