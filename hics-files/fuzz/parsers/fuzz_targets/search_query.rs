#![no_main]
use hics_fm_core::{DirFilter, EntryClass, EntryId, FilterEntry, MatchMode, parse_query};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    // The real parser and matcher share production code; the fixture contains only a
    // single synthetic entry, so even pathological patterns cannot walk the filesystem.
    for mode in [MatchMode::Plain, MatchMode::Fuzzy, MatchMode::Glob, MatchMode::Regex] {
        if let Err(error) = parse_query(&text, mode) {
            assert!(error.span.start <= error.span.end && error.span.end <= text.len());
        }
        let mut filter = DirFilter::new();
        filter.set_mode(mode);
        filter.set_needle(&text);
        let entry = FilterEntry {
            id: EntryId(1),
            name: "example-имя.txt",
            size: Some(12),
            modified: Some(1),
            kind: EntryClass::File,
            path: Some("/fixture/example-имя.txt"),
        };
        if let Ok(visible) = filter.apply_at(&[entry], 1_000_000) {
            assert!(visible.len() <= 1 && visible.iter().all(|index| *index == 0));
        }
    }
});
