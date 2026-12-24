# KBD-093 — discoverable home search and recent files candidate

Base `6cd8d4e1afdd8c69f97a8160498ac760cdc28c3e`, after the SEARCH-113 scope correction v2. The regular Find files action and `/` special prefix were present, but direct commands named Search home folder and Recent files were absent from the ActionRegistry. Both now invoke the existing SearchDialog methods via named actions with no new shortcuts, using existing English/Russian/pseudolocale messages. No second command registry or search implementation.

From `hics-files`, with official Qt 6.12.1 tools and private disk-backed `TMPDIR`:

```sh
export QT_BIN_DIR=/path/to/Qt/6.12.1/bin
export TMPDIR=/path/to/private/disk/scratch
python3 -B scripts/test-search-palette.py
python3 -B scripts/check-interaction-map.py --self-test
python3 -B scripts/check-translations.py
```

The first probe extracts actual registry action entries and helper/dispatch methods, palette ranking/selection/execute/close handlers, the query's key handler and the row's click handler, and `onRunning` from the checked source. Qt Quick Test sends Return and pointer clicks to real TextField and ItemDelegate instances with the three search actions. The probe substitutes the native search boundary with a recorder and maintains the production translation context when embedding the ordinary action in a different fixture. Compiled EN/RU QMs are loaded and the translated named labels verified. The exact HEAD red control (`--source /path/to/unchanged/checkout/hics-files/qml/Hics/Files`) fails finding Search home folder. Green in both languages: home named command via Return, recent via click, ordinary Find files reset via Return, `/needle` unchanged. The separate search-session fixture executes real SearchDialog state methods. Existing interaction-map self-test passed (43 rows / 53 commands), complete locale gate passed (2 catalogs / 3524 messages).

This is the named search/recent subset, not a complete registry, independent native app or mouse/keyboard acceptance of every action. KBD-093 remains partial. No requirement or historical review record was changed.
