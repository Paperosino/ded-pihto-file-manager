# A11Y-033 / A11Y-141 — toolbar text scale and empty-state focus candidate

Baseline `6cd8d4e1afdd8c69f97a8160498ac760cdc28c3e`. ToolbarButton previously scaled its icon and geometry but not its label font. Bind the inherited control font as one QFont to the existing Theme font family and `fontNormal` scale token (13 logical px at 100%, 26 at 200%). Separately assigning base pixelSize reproduced a real conflict with an explicit derived pointSize (9.75 vs requested 12, Qt warning); a complete default font binding preserves local point/pixel/optical-size overrides, verified by real font properties and effective advance at 100/200/100%. EmptyState previously scrolled to the top of a newly focused bottom button regardless of viewport bounds, and failed to keep focus visible after a viewport shrink. Scroll the minimum necessary distance, clamp to the actual content range, and re-check the currently focused button after viewport or content-height changes. Public QML members unchanged against exact HEAD.

From `hics-files`, with official Qt 6.12.1 tools and private disk-backed `TMPDIR`:

```sh
export QT_BIN_DIR=/path/to/Qt/6.12.1/bin
export TMPDIR=/path/to/private/disk/scratch
python3 -B scripts/test-empty-state-scale.py
```

The fixture instantiates actual `ToolbarButton`, `EmptyState`, `MaterialIcon`, `Motion`, `Theme` and `TokenValues` components, with product font files, the native context properties supplied by the isolated fixture, and EN/RU compiled catalogs. QTest sends real Tab, Space and pointer clicks. `--source /path/to/unchanged/checkout/hics-files/qml/Hics/Files` is the red control. Exact HEAD: text advance stays 64.625→64.625, icon 24→48; font-only: text grows but focus scroll exceeds bounds; font+clamp without resize handlers: focused button is no longer fully visible on viewport shrink. Final candidate: effective text advance 70.9375→141.96875, icon 24→48; 300×210 viewport EN buttons 236×88 (text height 66), RU 236×107 (text height 99), text content width/height within available geometry, both actions reachable and activated by keyboard and pointer, no extra scroll for already-visible button. Focus remains visible on 210→150→210 viewport change and scale restoration to 100%; scroll stays within bounds. Existing interaction-map, translation and requirement registry checks passed; no registry changes.

Component acceptance only. Not a complete native UI or compositor run, no AT-SPI tree or full system accessibility/200% verdict. Both requirements remain partial.
