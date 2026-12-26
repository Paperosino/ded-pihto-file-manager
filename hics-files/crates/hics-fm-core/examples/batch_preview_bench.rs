//! Release-mode preview measurement, independent of filesystem enumeration and GUI latency.
use hics_fm_core::{
    BatchMode, BatchRenameItem, BatchRenameSpec, BatchVerdict, CaseTransform, EntryName,
    preview_batch_rename,
};
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let items: Vec<_> = (0..1000)
        .map(|i| {
            Ok::<_, Box<dyn std::error::Error>>(BatchRenameItem {
                max_name_bytes: 255,
                name: EntryName::new(format!("Пример-{i:04}.txt").into_bytes())?,
                parent_key: b"parent".to_vec(),
                parent_name: b"parent".to_vec(),
                date: Some("2026-11-30".into()),
                is_directory: false,
            })
        })
        .collect::<Result<_, _>>()?;
    let occupied: Vec<_> =
        items.iter().map(|i| (i.parent_key.clone(), i.name.as_bytes().to_vec())).collect();
    for (label, spec) in [
        ("pattern", {
            let mut settings = BatchRenameSpec::default();
            settings.pattern = "{name}-{nn}".into();
            settings
        }),
        ("regex", {
            let mut settings = BatchRenameSpec::default();
            settings.mode = BatchMode::FindReplace;
            settings.find = "([0-9]+)".into();
            settings.replacement = "item-${1}".into();
            settings.regex = true;
            settings
        }),
        ("uppercase", {
            let mut settings = BatchRenameSpec::default();
            settings.mode = BatchMode::Case;
            settings.case = CaseTransform::Upper;
            settings.locale = "ru_RU".into();
            settings
        }),
        ("transliteration", {
            let mut settings = BatchRenameSpec::default();
            settings.mode = BatchMode::Case;
            settings.translit = true;
            settings
        }),
    ] {
        let check = preview_batch_rename(&items, &spec, &occupied)?;
        assert!(check.can_apply && check.conflicts.is_empty());
        assert_eq!(check.rows.len(), 1000);
        assert!(check.rows.iter().all(|row| row.verdict == BatchVerdict::Changed));
        let start = Instant::now();
        std::hint::black_box(preview_batch_rename(&items, &spec, &occupied)?);
        println!(r#"{{"bench":"batch/{label}","ns":{}}}"#, start.elapsed().as_nanos());
    }
    Ok(())
}
