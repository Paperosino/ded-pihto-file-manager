//! Warm reads of the product caches, with independent verification of every payload.
use hics_fm_backend_local::{SizeClass, ThumbnailCache, ThumbnailMeta, annotate_thumbnail};
use std::{fs, time::Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let cache = ThumbnailCache::new(dir.path().join("private"));
    let shared = ThumbnailCache::new(dir.path().join("shared"));
    let class = SizeClass::Large;
    shared.class_directory(class)?;
    let webp = fs::read("fixture.webp")?;
    if let Some(raw) = std::env::args().nth(1) {
        let limit = raw.parse::<u64>()?;
        let session = cache.private_session(1024, limit)?.ok_or("cache busy")?;
        for i in 0..1025 {
            let meta = ThumbnailMeta {
                uri: format!("file:///bench/{i}.jpg"),
                mtime: 1,
                size: Some(1024),
                mime_type: "image/jpeg".into(),
            };
            session.replace_l2("webp", &webp, &meta, "source", (256, 256))?;
        }
        let mut bytes = 0;
        let mut count = 0;
        for entry in fs::read_dir(dir.path().join("private/large"))? {
            let entry = entry?;
            if entry.path().extension().is_some_and(|ext| ext == "webp") {
                bytes += entry.metadata()?.len();
                count += 1;
            }
        }
        if count != 1024 || bytes != 1024 * u64::try_from(webp.len())? {
            return Err("unexpected eviction".into());
        }
        println!("retained {bytes}");
        return Ok(());
    }
    let png = fs::read("fixture.png")?;
    let session = cache.private_session(1024, 512 * 1024 * 1024)?.ok_or("cache busy")?;
    let mut keys = Vec::new();
    for i in 0..128 {
        let meta = ThumbnailMeta {
            uri: format!("file:///bench/photo-{i}.jpg"),
            mtime: 1700000000,
            size: Some(1024),
            mime_type: "image/jpeg".into(),
        };
        let stamp = format!("source-{i}");
        session.replace_l2("webp", &webp, &meta, &stamp, (256, 256))?;
        let tagged = annotate_thumbnail(&png, &meta, &stamp, 4000, 3000).ok_or("metadata")?;
        fs::write(shared.path_for(class, &meta.uri), &tagged)?;
        keys.push((meta, stamp, tagged));
    }
    for private in [true, false] {
        let mut samples = Vec::new();
        for n in 0..=1000 {
            let (meta, id, expected) = keys.get(n * 31 % 128).ok_or("key")?;
            let start = Instant::now();
            let bytes = if private {
                session.read_l2("webp", &meta.uri, meta, id)?
            } else {
                shared.read(class, &meta.uri, meta)?
            }
            .ok_or("miss")?;
            let ns = start.elapsed().as_nanos();
            if &bytes != if private { &webp } else { expected } {
                return Err("wrong image".into());
            }
            if n > 0 {
                samples.push(ns);
            }
        }
        samples.sort_unstable();
        println!(
            "{} {}",
            if private { "l2" } else { "png" },
            samples.get(989).ok_or("short series")?
        );
    }
    Ok(())
}
