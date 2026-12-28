## Keyboard shortcuts and temporary layers

Check the labels shown beside commands against the active default table.

```
use hics_fm_core::{Command, chord_for};
assert_eq!(Command::PasteAs.to_string(), "paste-as");
for (command, label) in [
    (Command::Cut, "Ctrl+X"), (Command::Paste, "Ctrl+V"),
    (Command::PasteAs, "Ctrl+Shift+V"), (Command::PasteIntoFolder, "Ctrl+Shift+Insert"),
    (Command::Trash, "Del"), (Command::DeletePermanently, "Shift+Del"),
    (Command::Undo, "Ctrl+Z"), (Command::Redo, "Ctrl+Shift+Z"),
    (Command::SelectAll, "Ctrl+A"), (Command::InvertSelection, "Ctrl+Shift+A"),
    (Command::ClearSelection, "Ctrl+Shift+Space"), (Command::QuickView, "Space"),
    (Command::Properties, "Alt+Return"), (Command::NewFolder, "Ctrl+Shift+N"),
    (Command::NewFile, "Ctrl+Shift+M"), (Command::Rename, "F2"),
    (Command::ToggleHidden, "Ctrl+H"), (Command::Palette, "Ctrl+Shift+P"),
    (Command::Filter, "Ctrl+F"), (Command::Refresh, "F5"),
    (Command::GoUp, "Alt+Up"), (Command::GoBack, "Alt+Left"),
    (Command::GoForward, "Alt+Right"), (Command::GoHome, "Alt+Home"),
    (Command::Close, "Ctrl+W"),
] {
    assert_eq!(chord_for(command).unwrap().primary.text, label);
}
```

Report multiple conflicting edits in one validation pass.

```
use hics_fm_core::{Binding, Chord, Command, Violation, validate_keymap};
let bind = |command, text| Binding { command, primary: Chord::new(text), alternative: None };
let errors = validate_keymap(&[
    bind(Command::Paste, "Ctrl+Alt+V"), bind(Command::Undo, "Control+Z"),
    bind(Command::Rename, "F2"), bind(Command::Refresh, "F2"),
]);
assert!(errors.contains(&Violation::CtrlAltPrimary(Command::Paste, "Ctrl+Alt+V")));
assert!(errors.contains(&Violation::NotPortable(Command::Undo, "Control+Z")));
assert!(errors.contains(&Violation::Duplicate {
    chord: "F2", first: Command::Rename, second: Command::Refresh,
}));
```

Repeated Escape presses dismiss one layer at a time.

```
use hics_fm_core::{EscapeLayer, EscapeState};
let mut state = EscapeState {
    filter: true, quick_view: true, rename: true, new_folder: true, type_ahead: true,
    ..Default::default()
};
for layer in [EscapeLayer::Filter, EscapeLayer::QuickView, EscapeLayer::Rename,
              EscapeLayer::NewFolder, EscapeLayer::TypeAhead] {
    assert_eq!(state.next_layer(), layer);
    state = state.dismiss();
}
assert_eq!(state.next_layer(), EscapeLayer::Nothing);
```

## Query diagnostics and matching

Compare a prefix with a match that skips letters.

```
use hics_fm_core::{MatchText, type_ahead_rank};
let text = |s: &'static str| MatchText { original: s, folded: s };
let prefix = type_ahead_rank(text("art"), text("ar")).unwrap();
let gaps = type_ahead_rank(text("aeroplane"), text("ar")).unwrap();
assert_eq!(prefix.cmp(&gaps), std::cmp::Ordering::Greater);
assert_eq!(prefix.partial_cmp(&gaps), Some(prefix.cmp(&gaps)));
```

Keep field qualifiers when presenting a parsed query. A range includes both endpoints.

```
use hics_fm_core::{Field, MatchMode, ParseErrorCode, parse_query};
let parse = |s: &str| parse_query(s, MatchMode::Plain);
assert!(hics_fm_core::Query::default().is_empty());
let error = parse("\"abc").unwrap_err();
let diagnostic: &dyn std::error::Error = &error;
assert_eq!(diagnostic.to_string(), "query.unclosed_quote start=0 end=4");
let q = parse("path:docs ext:txt mime:text content:tax tag:work type:file in:home").unwrap();
assert_eq!(q.terms.iter().filter_map(|t| t.field).collect::<Vec<_>>(),
           [Field::Path, Field::Ext, Field::Mime, Field::Content, Field::Tag, Field::Type, Field::In]);
let range = parse("size:2..4").unwrap();
for (index, input) in [(0, "size:>=2"), (1, "size:<=4")] {
    assert_eq!(range.size[index].comparison, parse(input).unwrap().size[0].comparison);
}
for strict in ["size:>2", "size:<4"] {
    let op = parse(strict).unwrap().size[0].comparison;
    assert_ne!(op, parse("size:2").unwrap().size[0].comparison);
    assert!(range.size.iter().all(|bound| bound.comparison != op));
}
for (input, code) in [
    ("(a or b", ParseErrorCode::UnbalancedParen), ("tag:", ParseErrorCode::EmptyValue),
    ("size:many", ParseErrorCode::BadNumber), ("mtime:never", ParseErrorCode::BadDate),
    ("size:10M..1M", ParseErrorCode::BadRange),
] {
    assert_eq!(parse(input).unwrap_err().code, code);
}
let deep = format!("{}a{}", "(".repeat(33), ")".repeat(33));
assert_eq!(parse(&deep).unwrap_err().code, ParseErrorCode::TooDeep);
```

Distinguish errors in the expression from an oversized row.

```
use hics_fm_core::{DirFilter, EntryClass, EntryId, FilterEntry, FilterError, MatchMode, NameGlob};
assert!(EntryClass::Directory.matches_name("folder"));
assert!(EntryClass::Symlink.matches_name("link"));
assert!(EntryClass::Special.matches_name("special"));
assert!(matches!(NameGlob::compile("a/b", false), Err(FilterError::InvalidGlob)));
let mut filter = DirFilter::new();
let file = |id, name| FilterEntry { id: EntryId(id), name, kind: EntryClass::File,
                                   size: None, modified: None, path: None };
let files = [file(1, "report.txt"), file(2, "notes.txt"), file(3, "report.pdf")];
filter.set_mode(MatchMode::Glob);
filter.set_needle("*.txt");
assert_eq!(filter.apply(&files).unwrap(), &[0, 1]);
filter.set_mode(MatchMode::Fuzzy);
filter.set_needle("rpt");
assert_eq!(filter.apply(&files).unwrap(), &[0, 2]);
filter.set_mode(MatchMode::Plain);
filter.set_needle("tag:");
assert!(matches!(filter.apply(&[]), Err(FilterError::QueryParse { .. })));
filter.set_mode(MatchMode::Regex);
filter.set_needle("[");
assert!(matches!(filter.apply(&[]), Err(FilterError::InvalidRegex)));
filter.set_mode(MatchMode::Plain);
filter.set_needle("a");
let name = "a".repeat(16 * 1024 + 1);
let row = FilterEntry { id: EntryId(1), name: &name, kind: EntryClass::File,
                        path: None, size: None, modified: None };
assert!(matches!(filter.apply(&[row]), Err(FilterError::NormalizationFailed)));
```

Prefer matches at word boundaries over embedded or scattered letters.

```
use hics_fm_core::{MatchKind, MatchText, type_ahead_rank};
fn text(s: &str) -> MatchText<'_> { MatchText { original: s, folded: s } }
let mut previous = None;
for (name, kind) in [("a cat", MatchKind::WordPrefix), ("scat", MatchKind::Substring),
                     ("cart", MatchKind::Subsequence)] {
    let rank = type_ahead_rank(text(name), text("cat")).unwrap();
    assert_eq!(rank.kind, kind);
    assert!(previous.is_none_or(|score| score > rank.score));
    previous = Some(rank.score);
}
```

## Invalid paths, names and clipboard offers

Keep virtual search results distinct from local destinations.

```
use hics_fm_core::{EntryName, NameError, NameTextError, Uri, UriError, UriScheme};
let root = Uri::parse("file:///").unwrap();
assert_eq!(root.to_string(), "file:///");
assert_eq!(root.scheme(), UriScheme::File);
assert_eq!(Uri::parse("search:///notes").unwrap().scheme(), UriScheme::Search);
assert!(matches!(root.join(b".."), Err(UriError::InvalidName)));
assert!(matches!(Uri::parse("file://user@localhost/a"), Err(UriError::CredentialsForbidden)));
assert!(matches!(Uri::parse("file:///%GG"), Err(UriError::Invalid)));
assert!(matches!(EntryName::from_escaped_text(r"\x2e\x2e"),
                 Err(NameTextError::Name(NameError::Reserved))));
assert!(matches!(EntryName::from_escaped_text(&"x".repeat(4097)), Err(NameTextError::TooLong)));
```

Reject a malformed drop before copying any file.

```
use hics_fm_core::{FileClipboardError, Uri, FILE_CLIPBOARD_BYTES, parse_copy_drop};
let dst = Uri::parse("file:///docs").unwrap();
assert!(matches!(parse_copy_drop(b"file:///docs/a", &dst), Err(FileClipboardError::Conflict)));
assert!(matches!(parse_copy_drop(b"relative", &dst), Err(FileClipboardError::Path)));
assert!(matches!(parse_copy_drop(b"\xff", &dst), Err(FileClipboardError::Invalid)));
let oversized = vec![b'x'; FILE_CLIPBOARD_BYTES + 1];
assert!(matches!(parse_copy_drop(&oversized, &dst), Err(FileClipboardError::Limit)));
```

Unknown capacity cannot establish that the batch fits.

```
use hics_fm_core::{BatchSpace, CopyMode, ModeReason, batch_space, choose_mode};
let missing = choose_mode(1, None, 0);
assert_eq!(missing.mode, CopyMode::Unavailable);
assert_eq!(missing.reason, ModeReason::SpaceUnknown);
assert_eq!(batch_space(0, 10, 1, missing.available_bytes), BatchSpace::Unknown);
let roomy = choose_mode(1, Some(1 << 30), 1 << 30);
assert_eq!(roomy.reason, ModeReason::Roomy);
assert_eq!(batch_space(0, 10, 1, roomy.available_bytes), BatchSpace::Room);
```

## Rename previews

Apply case conversion to a suffix or the complete name, then replace the name with a number.

```
use hics_fm_core::{BatchMode, BatchRenameItem, BatchRenameSpec, BatchVerdict,
                   CaseTransform, EntryName, RenameScope, preview_batch_rename};
let items = [BatchRenameItem {
    name: EntryName::new(b"REPORT ONE.TXT".to_vec()).unwrap(), max_name_bytes: 255,
    parent_key: vec![1], parent_name: b"docs".to_vec(), date: None, is_directory: false,
}];
let mut spec = BatchRenameSpec::default();
spec.mode = BatchMode::Case;
spec.apply_to = RenameScope::Ext;
spec.locale = "en".into();
let preview = |rule: &BatchRenameSpec| preview_batch_rename(&items, rule, &[]).unwrap();
assert_eq!(spec.case, CaseTransform::None);
assert_eq!(preview(&spec).rows[0].verdict, BatchVerdict::Unchanged);
spec.case = CaseTransform::Lower;
assert_eq!(preview(&spec).rows[0].new.as_ref().unwrap().as_bytes(), b"REPORT ONE.txt");
spec.apply_to = RenameScope::Name;
for (case, expected) in [(CaseTransform::Title, "Report One.TXT"),
                         (CaseTransform::Sentence, "Report one.TXT")] {
    spec.case = case;
    assert_eq!(preview(&spec).rows[0].new.as_ref().unwrap().as_bytes(), expected.as_bytes());
}
spec.case = CaseTransform::None;
spec.mode = BatchMode::Numbering;
spec.apply_to = RenameScope::Both;
assert_eq!(preview(&spec).rows[0].new.as_ref().unwrap().as_bytes(), b"1");
```

Compare policies when a destination already exists. Invalid components still fail.

```
use hics_fm_core::{BatchRenameItem, BatchRenameSpec, BatchVerdict, ConflictStrategy,
                   EntryName, preview_batch_rename};
let items = [BatchRenameItem {
    name: EntryName::new(b"draft".to_vec()).unwrap(), max_name_bytes: 255,
    parent_key: vec![1], parent_name: b"docs".to_vec(), date: None, is_directory: false,
}];
let occupied = [(vec![1], b"final".to_vec())];
let mut spec = BatchRenameSpec::default();
spec.pattern = "final".into();
let preview = |rule: &BatchRenameSpec| preview_batch_rename(&items, rule, &occupied).unwrap();
assert_eq!(preview(&spec).rows[0].verdict, BatchVerdict::Conflict);
spec.conflict_strategy = ConflictStrategy::Exclude;
assert_eq!(preview(&spec).rows[0].verdict, BatchVerdict::Excluded);
spec.conflict_strategy = ConflictStrategy::Suffix;
let resolved = preview(&spec);
assert!(resolved.can_apply);
assert_ne!(resolved.rows[0].new.as_ref().unwrap().as_bytes(), b"final");
spec.pattern = "a/b".into();
assert_eq!(preview(&spec).rows[0].verdict, BatchVerdict::Error);
```

## Metadata and view preferences

Read the numeric values when serializing a row and its associated job.

```
use hics_fm_core::{DirGeneration, EntryIndex, EntryId, JobId, VolumeId};
let row = (DirGeneration(2), EntryIndex(3), EntryId(7));
let job = (JobId(11), VolumeId(4));
assert_eq!(((row.0).0, (row.1).0, (row.2).0), (2, 3, 7));
assert_eq!(((job.0).0, (job.1).0), (11, 4));
```

Fall back to the numeric identifier for an empty account name. Replace approximate counts
when the listing completes.

```
use hics_fm_core::{EntryCount, EntryType, Owner, SizeFormat, SizeUnit};
assert_eq!(Owner::resolve(7, |_| Some(String::new())), Owner::Numeric(7));
assert_eq!(Owner::Named("dev".into()).display(), "dev");
assert_eq!(EntryCount::best(None, Some(9)), Some(EntryCount::AtLeast(7)));
assert_eq!(EntryCount::best(Some(11), Some(9)), Some(EntryCount::Exact(11)));
for (kind, id) in [(EntryType::Symlink, "symlink"), (EntryType::Special, "special"),
                   (EntryType::Unknown, "unknown")] {
    assert_eq!(kind.id(), id);
}
let si = SizeFormat { unit: SizeUnit::Si, decimal_comma: false };
assert_eq!(SizeFormat::default().format(1500), si.format(1500));
let raw = SizeFormat { unit: SizeUnit::Bytes, ..si };
assert_eq!(si.format(1500), "1.5\u{a0}kB");
assert_eq!(raw.format(1500), "1500\u{a0}B");
```

Changing the sort key can reverse the order independently of the folder layout.

```
use hics_fm_core::{EntryId, EntrySort, SortEntry, SortField, ViewMode, ViewState};
let a = SortEntry { name: b"a", id: EntryId(1), directory: false, size: None,
                    allocated: Some(4096), modified: Some((1, 0)) };
let b = SortEntry { name: b"b", id: EntryId(2), allocated: Some(512), modified: Some((2, 0)), ..a };
let mut sort = EntrySort::default();
sort.field = SortField::Modified;
sort.descending = false;
assert!(sort.compare(a, b).is_lt());
sort.field = SortField::Allocated;
assert!(sort.compare(a, b).is_gt());

let global = ViewState::default();
assert!(hics_fm_core::ViewStore::default().is_empty());
for mode in [ViewMode::Columns, ViewMode::Gallery, ViewMode::Tree] {
    let mut local = global.clone();
    local.mode = mode;
    let overrides = local.overrides_against(&global);
    assert_eq!(global.clone().apply_overrides(&local, overrides).mode, mode);
}
```
