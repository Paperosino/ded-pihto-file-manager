# A11Y-141 — batch rename form accessible names and option labels candidate

Baseline `6cd8d4e1afdd8c69f97a8160498ac760cdc28c3e`. The Mode, Apply to, Start, Step, Padding, Letter case and Conflicts fields have adjacent visible translated labels, but no explicit binding of those labels to the control names. The custom mode dropdown's delegate displays a child Text without an own readable item label. Bind existing label text and labelledBy relations to the real ComboBox/SpinBox controls and expose the existing options as named ListItems. Preserve current combo selection as the accessible description (Qt's native combo exposed the selection as its default name, not Value); avoid duplication when the selection equals the field name. Spinbox numeric values still use their native accessible value interfaces. No new translated strings or control behavior.

From `hics-files`, with official Qt 6.12.1 tools/headers/libraries and private disk-backed `TMPDIR`:

```sh
export QT_PREFIX=/path/to/Qt/6.12.1
export QT_BIN_DIR="$QT_PREFIX/bin"
export TMPDIR=/path/to/private/disk/scratch
g++ -std=c++20 -fPIC -I"$QT_PREFIX/include" -I"$QT_PREFIX/include/QtCore" \
  -I"$QT_PREFIX/include/QtGui" -I"$QT_PREFIX/include/QtQml" -I"$QT_PREFIX/include/QtQuick" \
  qa/interaction/batch-rename-accessibility.cpp -L"$QT_PREFIX/lib" \
  -Wl,-rpath,"$QT_PREFIX/lib" -lQt6Quick -lQt6Qml -lQt6Gui -lQt6Core \
  -o "$TMPDIR/batch-rename-accessibility-probe"
python3 -B scripts/test-batch-rename-accessibility.py --accessible-probe "$TMPDIR/batch-rename-accessibility-probe"
```

The fixture extracts the actual inline Choice/Counter/FieldSurface/StepIndicator and visible field declarations into an isolated form with the product Theme, fonts and compiled EN/RU QMs. It substitutes only native rename preview context and records updates; normal Qt Quick controls and Popup are real. Exact HEAD red `--source /path/to/unchanged/checkout/hics-files/qml/Hics/Files`: QML attached mode name empty; the separate tree probe reports ComboBox role correctly but name `Pattern` instead of `Mode`. Final: Qt QAccessible traversal confirms all seven focusable field nodes, roles, localized names and Label relations, native numeric values, current combo descriptions and four visible named ListItems in both languages. Qt Quick Test verifies attached properties, current selection description after keyboard and pointer selection, dynamic case locale label, and forward/backward visual control order. Qt SpinBox can take one internal display focus step; bounded traversal reaches the next distinct field within two Tabs, with no keyboard trap. We did not override this native subfocus behavior.

This is actual Qt component accessibility-tree and input evidence, not AT-SPI export or the complete native dialog/desktop. Remaining A11Y-141 system traversal is not claimed. Registry and historical status remain unchanged.
