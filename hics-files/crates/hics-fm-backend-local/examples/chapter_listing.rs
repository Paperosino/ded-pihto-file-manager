//! One measured §4 listing. Fixture creation, warming and tracing are external.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, NameSort, Uri};
use hics_fm_vfs::{EntryKind, ListOptions, OpContext, VfsBackend};
use std::time::Instant;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os().nth(1).ok_or("missing directory")?;
    let uri = Uri::from_absolute_bytes(path.as_encoded_bytes())?;
    let mut options = ListOptions::default();
    options.stat_all = true;
    let context = OpContext::new(DirGeneration(1));
    let start = Instant::now();
    let mut entries = Vec::with_capacity(100_000);
    let mut stream = LocalBackend.list(&uri, options, context)?;
    loop {
        let batch = stream.next().await.ok_or("incomplete listing")??;
        entries.extend(batch.entries);
        if batch.complete {
            break;
        }
    }
    stream.close().await?;
    // The production comparator uses raw names rather than precomputed keys.
    // Include the complete ordering pass in the timing.
    let order = NameSort::default();
    entries.sort_unstable_by(|a, b| {
        order.compare(
            a.name.as_bytes(),
            a.kind == EntryKind::Directory,
            b.name.as_bytes(),
            b.kind == EntryKind::Directory,
        )
    });
    let elapsed = start.elapsed().as_nanos();
    if entries.len() != 100_000 {
        return Err("wrong listing size".into());
    }
    for (i, entry) in entries.iter().enumerate() {
        if entry.kind != EntryKind::File
            || entry.size != Some(0)
            || entry.name.as_bytes() != format!("file{i}").as_bytes()
        {
            return Err(format!("wrong metadata or natural order at {i}").into());
        }
    }
    let count = entries.len();
    println!("ORDERED {count} {elapsed}");
    Ok(())
}
