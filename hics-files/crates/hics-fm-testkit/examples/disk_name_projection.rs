//! Measure a real directory read separately from projecting a loaded directory.
//! Only the projection time excludes disk access. No hardware budget is implied.
use hics_fm_core::{EntryId, EntryName, TreeState, Uri};
use std::{borrow::Cow, os::unix::ffi::OsStrExt, path::PathBuf, time::Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = PathBuf::from(std::env::args_os().nth(1).ok_or("missing fixture")?);
    let root = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
    let started = Instant::now();
    let mut children = Vec::new();
    for (index, item) in std::fs::read_dir(&path)?.enumerate() {
        let entry = item?;
        let name = EntryName::new(entry.file_name().into_encoded_bytes())?;
        children.push((EntryId(u64::try_from(index)?), name, entry.file_type()?.is_dir()));
    }
    let listing = started.elapsed();
    let state = TreeState::new_raw(root.clone(), children);
    let started = Instant::now();
    let rows = state.rows(&root);
    let projection = started.elapsed();
    let mut plain = 0;
    let mut escaped = 0;
    for row in &rows {
        let leaf = row.uri.local_bytes().rsplit(|b| *b == b'/').next().ok_or("missing leaf")?;
        match &row.name {
            Cow::Borrowed(s) if s.as_bytes() == leaf && s.starts_with("entry-") => plain += 1,
            Cow::Owned(s) if leaf == b"raw-\xff\n" && !s.contains('\n') => escaped += 1,
            _ => return Err("wrong storage class or URI".into()),
        }
    }
    if (plain, escaped) != (100_000, 1) {
        return Err("unexpected fixture".into());
    }
    println!(
        "borrowed={plain} escaped={escaped} listing_ns={} projection_ns={}",
        listing.as_nanos(),
        projection.as_nanos()
    );
    Ok(())
}
