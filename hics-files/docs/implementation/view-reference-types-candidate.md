# ENG-081 — private view/model reference typing candidate

Base `6cd8d4e1afdd8c69f97a8160498ac760cdc28c3e`, after the previous ordinary HicsFileManager search/split/palette candidates. Five internal object references have an unambiguous declared product type and no legitimate record/list/scalar assignments:

- `cursorSpeech.owner`, `viewMenu.chosenModeView`: `FileView`. The actual active view expression selects the primary FileView or the secondary loader's already typed `FileView fileView` member.
- `patternDialog.source`: `FolderModel` from `activeFileView.activeDirectoryModel`, which is the main directory model or the active columns model.
- `entryCompletion.owner`: `FolderModel`, guarded by equality with ColumnsView.activeDirectoryModel.
- `card.positionedModel`: `FolderModel`, assigned from the chain's folderModel created by actual `directoryFactory.createObject(columns)` (`FolderModel {}`) and reused in chain entries. The native model is registered as `#[qml_element]`, and the project already uses a typed `FolderModel` reference in FilePicker.

Only those five internal declarations change, retaining nullable references and original assignments and behavior. Public QML root member inventory is unchanged; dynamic var count in the two files drops 41→38 and 7→5. No public API, dynamic records/arrays, delegate required roles or destructive dialogs changed.

With official Qt 6.12.1 tools and private disk-backed `TMPDIR`, run from `hics-files`:

```sh
export QT_BIN_DIR=/path/to/Qt/6.12.1/bin
export TMPDIR=/path/to/private/disk/scratch
python3 -B scripts/test-view-reference-types.py
```

The fixture reads the actual reference declarations and active-view expression, asserts actual source assignment provenance and substitutes only FileView and FolderModel types for independent Qt assignment/lifetime testing. Exact previous ordinary source red (`--source /path/to/previous/qml/Hics/Files`) accepts unrelated objects in both model and view reference groups. Candidate green: primary/secondary transitions, model assignment, wrong-type rejection, explicit null reset and destruction clearing all five references. Existing locale/motion/interaction-map/registry checks pass. This is a genuine Qt type-contract fixture and source audit, not a native registration/build or runtime test of the actual FileView/FolderModel classes. Remaining `var` uses and full ENG-081 remain partial.
