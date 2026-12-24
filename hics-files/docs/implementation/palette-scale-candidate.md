# A11Y-033 / TEST-083 — palette result scaling and component viewport matrix

Apply after `hics-kbd093-route-tab-candidate.patch` and `hics-a11y033-empty-state-scale-candidate-v2.patch` on base `6cd8d4e1afdd8c69f97a8160498ac760cdc28c3e`. The actual CommandPalette result title was truncated at 200% and the shortcut label stayed at the default unscaled font. Use wrapping rather than eliding command titles, allow the title/reason column to shrink within its actual layout, and size shortcut text from the existing Theme token. The result row's existing implicit-height rule accommodates the wrapped contents. No action IDs, routing, public QML API or translations change.

From `hics-files` with official Qt 6.12.1 tools and private disk-backed `TMPDIR`:

```sh
export QT_BIN_DIR=/path/to/Qt/6.12.1/bin
export TMPDIR=/path/to/private/disk/scratch
python3 -B scripts/test-palette-scale.py
```

This instantiates the actual complete CommandPalette, ToolbarButton, Theme, Motion, product fonts and EN/RU compiled catalogs. Only idle clipboard context and the registry/dispatch boundary are supplied by the isolated fixture; clipboard behavior is not exercised. Exact preceding source red (`--source /path/to/previous/qml/Hics/Files`): `Label.truncated=true` at 200% in 850×620. Independent wrap-only control: shortcut advance unchanged 89.31→89.31 while query advance doubled. Final: shortcut advance 89.31→178.78, query 125.59→251.44; no title/shortcut interference or clipping, 200% RU long result height 146 within the 264-px list viewport at actual minimum 640×480. Arrow navigation to each current wrapped row keeps it visible without row overlap; Return on the actual focused result list and mouse click by delegate coordinates dispatch the intended action.

TEST-083 component-level matrix: official Qt offscreen `configfile` supplies 1024×768 and 1600×900 virtual screens. The fixture verifies actual screen dimensions, window dimensions and positions from Qt: 850×620 at (47,31) and 640×480 at (137,59), 100% and 200%, both locales. Real key/pointer events use accessible component geometry, not absolute screen coordinates. Four QTest passes per language/screen combination. This establishes that this particular component probe is independent of the tested screen size and window position; it is not acceptance of native app/Wayland/physical compositor or all project UI probes. Existing named/routed palette tests, locale, motion, interaction-map, public QML API and registry checks pass. Both requirements remain partial; no history/status changes.
