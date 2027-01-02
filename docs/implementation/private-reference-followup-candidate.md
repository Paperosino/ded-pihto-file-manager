# ENG-081 follow-up after the 20-candidate tree

Base candidate tree `c3387c4d20a3d3825731f4444b6a95dd5d88b33f`, registry unchanged. Four remaining private var occurrences removed or typed; no public root member changes. This is supplementary work within the existing ENG-081 partial, not a new requirement closure.

- Columns delegate `folderModel`: `FolderModel` created by the native directory factory and carried via the dynamic ListModel role. Release sets null, reload assigns the new actual model. Qt ListModel fixture confirms actual role updates/null/rebind and rejects unrelated QObject.
- Restored-folder notice's `secondary`: `FolderModel` derived from the typed secondary FileView; Qt fixture switches split open/closed, restores model, rejects an unrelated object, and the reference becomes null on destruction.
- Bookmark command `placePane`: `PlacesSidebar`, both bound alternatives are actual PlacesSidebar instances; normal/narrow switch tested.
- Batch-rename `FieldSurface`: a generic Controls `Control` was attempted and rejected by Qt 6.12.1 because TextField is not that common type. Replaced the private object reference with exactly the two boolean inputs the surface uses (`hovered`, `activeFocus`) from each actual field/choice/counter; no object retained and no dynamic lookup. All three background bindings preserve the visual states. Real Qt component fixture tests focus/hover, disabled condition, normal return, and full earlier keyboard, mouse, touch and QAccessible regressions. TextField background uses the actual product binding in an isolated TextField, not clipboard code; no new native behavior claimed.

## Evidence

- Before: exact baseline `var` accepted unrelated QObject in column role and restored folder; incorrect Control experiment rejected a valid TextField (not accepted as a fix).
- After: `python3 scripts/test-private-reference-types.py` PASS 5/5 including init/cleanup, intentional negative binding emits type warning; `python3 scripts/test-view-reference-types.py` previous regression PASS.
- `python3 scripts/test-batch-rename-accessibility.py --accessible-probe <compiled probe>` PASS 5/5 each EN/RU; Qt QAccessible probe PASS each; additional actual background state oracle, hover delivery explicitly enabled in offscreen fixture because theme/style can disable hover there. Disabled controls retain the original expressions, since surface has no independent error-state branch. Existing touch and keyboard accessibility cases pass unchanged.
- Public root members from qmldom exact equal for all three files. Motion, translation, interaction map, required-before-optional and registry checks pass. This does not constitute native registration, full model route, or complete ENG-081 acceptance.
