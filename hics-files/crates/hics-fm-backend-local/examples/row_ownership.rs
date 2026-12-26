//! Compare both ownership branches used before metadata sorting and archive decoding.
use hics_fm_core::{EntryId, EntryName};
use hics_fm_vfs::{DirEntry, EntryKind};
use std::sync::Arc;
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let rows = (0..100_000)
        .map(|i| {
            EntryName::new(format!("отчёт-{i}.txt").into_bytes())
                .map(|name| DirEntry::new(EntryId(i), name, EntryKind::File))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut snapshot = Arc::new(rows);
    for shared in [true, false] {
        let reader = shared.then(|| Arc::clone(&snapshot));
        let original = snapshot.as_ptr();
        let start = Instant::now();
        let mut owned = Arc::unwrap_or_clone(snapshot);
        let elapsed = start.elapsed();
        assert_eq!(owned.as_ptr() != original, shared);
        owned.first_mut().ok_or("no entry")?.size = Some(42);
        if let Some(other) = reader {
            assert_eq!(other.first().ok_or("no original")?.size, None);
        }
        println!("row/ownership_100k shared={shared} ns={}", elapsed.as_nanos());
        snapshot = Arc::new(owned);
    }
    Ok(())
}
