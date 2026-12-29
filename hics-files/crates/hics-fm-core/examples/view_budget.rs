//! CPU budgets for loaded rows, independent of window startup and filesystem speed.
use hics_fm_core::{
    BatchRenameItem, BatchRenameSpec, EntryId, EntryName, EntrySort, SortEntry, SortField,
    preview_batch_rename,
};
use std::time::{Duration, Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Chapter 19 checks the worst of three medians after all runs. The
    // standalone T7 gate still checks each run and the rename preview.
    let chapter_sort = std::env::args_os().skip(1).eq([std::ffi::OsString::from("--chapter-sort")]);
    let names: Vec<_> =
        (0..100_000u64).map(|i| format!("документ-{}.txt", (i * 7919) % 100_000)).collect();
    let rows: Vec<_> = names
        .iter()
        .zip(0..)
        .map(|(name, i)| SortEntry {
            name: name.as_bytes(),
            directory: i % 13 == 0,
            allocated: None,
            size: Some(i % 37),
            modified: Some((i64::from(u8::try_from(i % 71).unwrap_or_default()), 0)),
            id: EntryId(i),
        })
        .collect();
    for field in [SortField::Name, SortField::Size, SortField::Modified] {
        let sort = {
            let mut settings = EntrySort::default();
            settings.field = field;
            settings.secondary = (field != SortField::Name).then_some((SortField::Name, false));
            settings
        };
        let mut indices: Vec<_> = (0..rows.len()).collect();
        let start = Instant::now();
        indices.sort_by(|&a, &b| sort.compare(rows[a], rows[b]));
        std::hint::black_box(&indices);
        let elapsed = start.elapsed();
        assert!(indices.windows(2).all(|p| !sort.compare(rows[p[0]], rows[p[1]]).is_gt()));
        println!(r#"{{"bench":"sort/{field:?}","ns":{}}}"#, elapsed.as_nanos());
        if !chapter_sort {
            assert!(elapsed <= Duration::from_millis(120));
        }
    }
    if chapter_sort {
        return Ok(());
    }
    let items = names
        .iter()
        .take(1000)
        .map(|n| {
            EntryName::new(n.as_bytes().to_vec()).map(|name| BatchRenameItem {
                max_name_bytes: 255,
                name,
                parent_key: b"/folder".to_vec(),
                parent_name: b"folder".to_vec(),
                date: None,
                is_directory: false,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let spec = {
        let mut settings = BatchRenameSpec::default();
        settings.pattern = "{name}-{n}".into();
        settings
    };
    let start = Instant::now();
    let preview = std::hint::black_box(preview_batch_rename(&items, &spec, &[])?);
    let elapsed = start.elapsed();
    assert_eq!(preview.rows.len(), 1000);
    assert!(preview.conflicts.is_empty() && preview.rows.iter().all(|r| r.new.is_some()));
    println!(r#"{{"bench":"preview/1000","ns":{}}}"#, elapsed.as_nanos());
    assert!(elapsed <= Duration::from_millis(50));
    Ok(())
}
