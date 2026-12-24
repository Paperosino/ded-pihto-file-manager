# UX-004 — visible pointer route for type-ahead match cycling

Base `6cd8d4e1afdd8c69f97a8160498ac760cdc28c3e`, after the previous ordinary HicsFileManager patches and the NameTooLong candidate (#8) for its translation catalogs. Existing F3/Shift+F3 keyboard handlers call `FileView.searchPrefix(false, true, reverse)` but the status bar had no pointer controls for these match actions. Add two compact, localized previous/next buttons while a prefix exists. The mouse route deliberately does not take keyboard focus (`Qt.NoFocus`), because the active FileView clears the prefix on loss of focus; the existing F3/Shift+F3 route remains available and is identified in the tooltips and accessible descriptions. No new keyboard shortcuts, timer rules, native model operations or changes to prefix semantics.

From `hics-files` with Qt 6.12.1 tools and private disk-backed `TMPDIR`:

```sh
export QT_BIN_DIR=/path/to/Qt/6.12.1/bin
export TMPDIR=/path/to/private/disk/scratch
python3 -B scripts/test-typeahead-pointer.py
bash scripts/update-translations.sh --check
```

The fixture executes actual FileView keyboard, text-edited, searchPrefix, focus and expiry methods with a recording directory model and real statusBar, ToolbarButton, Theme and fonts. Exact preceding source red (`--source /path/to/previous/qml/Hics/Files`): F3/Shift+F3 already work, then fail finding the pointer controls. Final EN/RU: both channels produce identical prefix/index/reverse/include-current requests, exact one call per action, active view and prefix preserved by mouse. Busy, sorting, new-folder edit, modal and simulated IME-composition flag block pointer actions. Leaving focus or actual 1000ms timer expiry clears prefix and hides controls. At 640 logical px status width and 100/200% UI scale both targets fit (48×44 or larger, 72×80 locally), no overlap, representative prefix and selected count are not truncated in EN/RU. Actual localized accessible names, shortcut descriptions and tooltips verified. Three new source messages only; EN/RU/pseudolocale TS/QM rebuilt. The earlier NameTooLong translation update is retained: all prior semantic messages preserved, merged catalogs compiled/verified (3530 EN/RU messages); the runtime probe also passed with those merged QMs via `--catalog-dir`. Exact canonical combined-tree QML/C++ translation extraction and binary regeneration also pass; no native code was executed. Exact standalone ordinary catalogue regeneration passes (1765 source texts, 3530 EN/RU messages), existing interaction-map/motion/registry checks and public QML API unchanged.

This covers pointer/keyboard equivalence for match cycling after an active type-ahead prefix. No complete native application or physical IME/AT-SPI/compositor test, and no claim that all UX-004 actions or all §3.7 actions are covered. Registry and historical status remain unchanged.
