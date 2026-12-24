# ENG-075 — required declarations before optional properties candidate

Base `6cd8d4e1afdd8c69f97a8160498ac760cdc28c3e`. Existing `qml_inventory.py` conservative top-level witness found 23 required declarations after optional declarations in six files: CopyReportDialog, FileDelegate, FileView, FolderTree, GalleryView and RecoveryDialog. Move those required declarations and associated `///` documentation to immediately after root id (existing required declarations retain their relative order). No required type/default, binding, expression, handler, child, translator comment or non-required line changed. Existing full inventory default behavior is unchanged; added separate failing mode for this existing witness:

```sh
python3 -B scripts/qml_inventory.py --required-order-only
```

Exact preceding source red: 62 files / 23 witnesses / exit 1. Candidate green: 62 files / zero / exit 0. `--source` accepts an unchanged QML directory for reproducing the red control. All six file pairs had identical ordered required declaration/documentation blocks and identical non-required source lines after lifting those blocks. Complete Qt 6.12.1 DOM trees were exactly equal after ignoring source offsets (`localOffset`) and normalizing each copied file's own absolute path in self-references; all public members identical. Existing translation gate (3524 messages), motion gate (62 QML files), interaction map self-test (43 rows/53 commands), requirement registry (1705 met/125 partial/48 unassessed) passed.

This completes the 23 measured top-level required-before-optional witnesses, not the complete nine-category ordering rule, nested scope audit, formatter gate or native runtime. No registry status or historical review record was changed.
