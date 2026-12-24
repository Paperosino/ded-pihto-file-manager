//! REQ-META-100. Time only warm, name-only shared-mime-info lookups.
use hics_fm_backend_local::MimeCache;
use std::{
    hint::black_box,
    time::{Duration, Instant},
};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cache = MimeCache::shared().ok_or("missing shared MIME cache")?;
    let corpus = [
        ("txt", "text/plain"),
        ("png", "image/png"),
        ("pdf", "application/pdf"),
        ("jpg", "image/jpeg"),
    ];
    let names: Vec<_> = (0..10000)
        .map(|i| {
            let (suffix, expected) = corpus[i % corpus.len()];
            (format!("no-such-fixture-{i}.{suffix}"), expected)
        })
        .collect();
    let start = Instant::now();
    for (name, expected) in &names {
        let actual = black_box(cache.lookup(black_box(name)));
        assert_eq!(actual.as_deref(), Some(*expected), "MIME mismatch for {name}");
    }
    let elapsed = start.elapsed();
    println!(r#"{{"bench":"mime/10000","ns":{}}}"#, elapsed.as_nanos());
    if elapsed >= Duration::from_millis(20) {
        return Err("REQ-META-100 exceeded 20 ms".into());
    }
    Ok(())
}
