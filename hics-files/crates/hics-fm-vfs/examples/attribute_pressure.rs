//! Bound retained memory for attributes plus their parent snapshots in an isolated process.
use hics_fm_core::{EntryId, EntryName, Uri};
use hics_fm_vfs::{DirEntry, EntryKind, LocalIdentity, view_cache};
fn rss() -> std::io::Result<u64> {
    let text = std::fs::read_to_string("/proc/self/smaps_rollup")?;
    let kb = text
        .lines()
        .find_map(|line| line.strip_prefix("Private_Dirty:"))
        .and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok())
        .ok_or_else(|| std::io::Error::other("missing Private_Dirty"))?;
    Ok(kb * 1024)
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut rows = Vec::new();
    for i in 0..1024 {
        rows.push(DirEntry::new(
            EntryId(i),
            EntryName::new(format!("item-{i}").into_bytes())?,
            EntryKind::File,
        ));
    }
    let base = rss()?;
    let mut peak = 0;
    for batch in 0..64 {
        for row in &mut rows {
            row.local_identity = Some(LocalIdentity {
                device_major: 1,
                device_minor: 2,
                inode: 1 + batch * 1024 + row.id.0,
                mount_id: None,
                birth: None,
            });
            row.size = Some(batch);
        }
        let uri = Uri::parse(&format!("file:///dir{batch}"))?;
        view_cache::publish(view_cache::generation(), &uri, "name", &rows);
        peak = peak.max(rss()?.saturating_sub(base));
        if view_cache::preview(&uri, "name", false, false)
            .is_none_or(|v| v.len() != rows.len() || v.iter().any(|r| r.size != Some(batch)))
        {
            return Err("view not populated".into());
        }
    }
    println!("attributes {peak}");
    Ok(())
}
