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
        ("pattern", BatchRenameSpec { pattern: "{name}-{nn}".into(), ..Default::default() }),
        (
            "regex",
            BatchRenameSpec {
                mode: BatchMode::FindReplace,
                find: "([0-9]+)".into(),
                replacement: "item-${1}".into(),
                regex: true,
                ..Default::default()
            },
        ),
        (
            "uppercase",
            BatchRenameSpec {
                mode: BatchMode::Case,
                case: CaseTransform::Upper,
                locale: "ru_RU".into(),
                ..Default::default()
            },
        ),
        (
            "transliteration",
            BatchRenameSpec { mode: BatchMode::Case, translit: true, ..Default::default() },
        ),
    ] {
        let check = preview_batch_rename(&items, &spec, &occupied)?;
        assert!(check.can_apply && check.conflicts.is_empty());
        assert_eq!(check.rows.len(), 1000);
        assert!(check.rows.iter().all(|row| row.verdict == BatchVerdict::Changed));
        let mut samples = Vec::new();
        for _ in 0..20 {
            let start = Instant::now();
            std::hint::black_box(preview_batch_rename(&items, &spec, &occupied)?);
            samples.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        samples.sort_by(f64::total_cmp);
        println!(
            "{label}: rows=1000 samples=20 median_ms={:.3} p95_ms={:.3} max_ms={:.3}",
            samples[10], samples[18], samples[19]
        );
    }
    Ok(())
}
