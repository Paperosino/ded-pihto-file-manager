//! Archive budgets and reproducible warm TMS lookup benchmark. Excludes decoding and scene graph upload.
#[path = "archive/probe.rs"]
mod archive;
use hics_fm_backend_local::{SizeClass, ThumbnailCache, ThumbnailMeta, annotate_thumbnail};
use std::time::{Duration, Instant};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().skip(1).eq(["archive"]) {
        return archive::run();
    }
    if matches!(
        std::env::args().nth(1).as_deref(),
        Some("--archive-probe" | "--internal-hics-archive-snapshot")
    ) {
        return archive::probe();
    }
    let json = std::env::args().skip(1).eq(["thumbs", "--from-cache", "--message-format", "json"]);
    if !json && !std::env::args().skip(1).eq(["thumbs", "--from-cache"]) {
        return Err("expected archive or thumbs --from-cache".into());
    }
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
    let mut samples = Vec::with_capacity(10000);
    for n in 0..10000 {
        let m = meta(n * 7919 % 10000);
        let start = Instant::now();
        let bytes = std::hint::black_box(cache.read(class, &m.uri, &m)?.ok_or("cache miss")?);
        samples.push(start.elapsed());
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err("unexpected payload".into());
        }
    }
    samples.sort_unstable();
    let p99 = samples[9899];
    if json {
        println!(
            r#"{{"bench":"thumbs/cache_p99","hits":{},"ns":{}}}"#,
            samples.len(),
            p99.as_nanos()
        );
    } else {
        println!("hits={} p99_ns={}", samples.len(), p99.as_nanos());
    }
    if p99 > Duration::from_millis(2) {
        return Err("p99 > 2 ms".into());
    }
    if !json {
        println!("PASS cache 10000");
    }
    Ok(())
}
