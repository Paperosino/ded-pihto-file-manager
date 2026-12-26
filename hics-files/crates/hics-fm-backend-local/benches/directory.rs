//! CPU cost of ordering a materialized directory batch, excluding fixture generation.
use criterion::{BatchSize, Criterion, Throughput};
use std::time::Duration;

fn directory(c: &mut Criterion) {
    let mut group = c.benchmark_group("directory");
    group.sample_size(40).warm_up_time(Duration::from_secs(3));
    for size in [256_u32, 4096] {
        let names: Vec<_> = (0..size).map(|i| format!("report-{}.txt", i * 251 % size)).collect();
        group.throughput(Throughput::Elements(u64::from(size)));
        group.bench_function(format!("natural/{size}"), |b| {
            b.iter_batched_ref(
                || names.iter().map(String::as_bytes).collect::<Vec<_>>(),
                |rows| rows.sort_by(|a, b| hics_fm_core::natural_compare(a, b)),
                BatchSize::SmallInput,
            );
        });
    }
    group.finish();
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut c = Criterion::default()
        .sample_size(40)
        .warm_up_time(Duration::from_secs(3))
        .configure_from_args();
    directory(&mut c);
    rename(&mut c)?;
    thumbnails(&mut c)?;
    c.final_summary();
    Ok(())
}
fn rename(c: &mut Criterion) -> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_core::{
        BatchMode, BatchRenameItem, BatchRenameSpec, BatchVerdict, CaseTransform, EntryName,
        preview_batch_rename,
    };
    let mut group = c.benchmark_group("rename");
    group.throughput(Throughput::Elements(1000));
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
        group.bench_function(label, |b| {
            b.iter(|| {
                let result = preview_batch_rename(&items, &spec, &occupied);
                assert!(result.is_ok());
                result
            })
        });
    }
    group.finish();
    Ok(())
}
fn thumbnails(c: &mut Criterion) -> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_backend_local::{SizeClass, ThumbnailCache, ThumbnailMeta, annotate_thumbnail};
    let base = tempfile::tempdir()?;
    let cache = ThumbnailCache::new(base.path());
    let png = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 16, 0, 0, 0, 16, 8,
        2, 0, 0, 0, 144, 145, 104, 54, 0, 0, 0, 35, 73, 68, 65, 84, 120, 156, 99, 100, 96, 248,
        207, 64, 10, 96, 34, 73, 53, 195, 168, 6, 226, 0, 19, 145, 234, 224, 96, 84, 3, 49, 128,
        228, 80, 2, 0, 62, 48, 1, 31, 110, 144, 64, 54, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96,
        130,
    ];
    let meta = |i: usize| ThumbnailMeta {
        uri: format!("file:///bench/photo-{i}.jpg"),
        mtime: 1700000000,
        size: Some(1024),
        mime_type: "image/jpeg".into(),
    };
    let class = SizeClass::Large;
    cache.class_directory(class)?;
    for i in 0..10000 {
        let m = meta(i);
        let bytes = annotate_thumbnail(png, &m, "bench", 1024, 768).ok_or("invalid fixture")?;
        std::fs::write(cache.path_for(class, &m.uri), &bytes)?;
    }
    let mut group = c.benchmark_group("thumbnails");
    group.throughput(Throughput::Elements(1));
    let mut n = 0;
    group.bench_function("warm", |b| {
        b.iter_batched(
            || {
                n = (n + 7919) % 10000;
                meta(n)
            },
            |m| {
                let hit = cache.read(class, &m.uri, &m);
                assert!(matches!(hit, Ok(Some(_))));
                hit
            },
            BatchSize::SmallInput,
        )
    });
    group.finish();
    Ok(())
}
