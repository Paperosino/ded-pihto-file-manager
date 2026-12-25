//! Enforce retention across both catalogs while holding the exclusive writer
//! lock. The current schema never stores document bodies, even below quota.
use super::*;
use std::time::SystemTime;

/// # Errors: returns an error when the operation fails.
pub(super) fn budget(base: &Path) -> Result<u64> {
    let stat = rustix::fs::statvfs(base)?;
    Ok((2_u64 << 30).min(stat.f_bavail.saturating_mul(stat.f_frsize) / 20))
}

#[derive(Default)]
struct Usage {
    slots: Vec<(bool, PathBuf)>,
    last_seen: Option<SystemTime>,
}

/// # Errors: returns an error when the operation fails.
pub(super) fn enforce(
    base: &Path,
    active: bool,
    foreground: bool,
    limit: u64,
    _guard: &IndexLock,
) -> Result<bool> {
    // Never evict on behalf of a schema that could instead drop stored text.
    let fields = schema();
    if fields.get_field_entry(fields.get_field("content")?).is_stored() {
        return Err("stored content must be disabled before eviction".into());
    }
    let mut groups = std::collections::BTreeMap::<PathBuf, Usage>::new();
    let mut total = 0_u64;
    for (full, name) in [(false, "catalog-v3"), (true, "text-v3")] {
        let dir = base.join(name);
        if !dir.try_exists()? {
            continue;
        }
        let Ok(root) = stored_root(base, full) else { continue };
        let group = groups.entry(root).or_default();
        let marker = dir.join(MARK);
        let mut stamp = marker.symlink_metadata()?.modified()?;
        if active == full && foreground {
            use std::os::unix::fs::OpenOptionsExt;
            let file = fs::File::options()
                .write(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(marker)?;
            if file.metadata()?.nlink() != 1 {
                return Err("unexpected index marker".into());
            }
            stamp = SystemTime::now();
            file.set_modified(stamp)?;
        }
        group.last_seen = group.last_seen.max(Some(stamp));
        group.slots.push((full, dir.clone()));
        for item in fs::read_dir(dir)? {
            let item = item?;
            if !item.file_type()?.is_file() {
                return Err("unexpected index member".into());
            }
            match item.metadata() {
                Ok(m) => total = total.saturating_add(m.len()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {},
                Err(e) => return Err(e.into()),
            }
        }
    }
    let mut order: Vec<_> = groups.into_values().collect();
    order.sort_by_key(|g| g.last_seen);
    let mut retained = true;
    for group in order {
        if total <= limit {
            break;
        }
        for (full, path) in group.slots {
            let mut freed = 0_u64;
            for item in fs::read_dir(&path)? {
                freed = freed.saturating_add(item?.metadata()?.len());
            }
            remove_slot(&path)?;
            recovery::clear(base, full)?;
            total = total.saturating_sub(freed);
            retained &= active != full;
        }
    }
    Ok(retained)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ten_mib_quota_evicts_whole_least_recent_root() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let cache = tmp.path().join("cache");
        fs::create_dir(&cache)?;
        let a = tmp.path().join("a");
        let b = tmp.path().join("b");
        for root in [&a, &b] {
            fs::create_dir(root)?;
            fs::write(root.join("needle.txt"), "needle")?;
        }
        for (root, full) in [(&a, false), (&b, true)] {
            drop(obtain(root, &cache, false, full, false, &|| false)?);
        }
        let names = cache.join("catalog-v3");
        let body = cache.join("text-v3");
        for slot in [&names, &body] {
            fs::File::create_new(slot.join("fixture"))?.set_len(6 << 20)?;
        }
        fs::File::open(names.join(MARK))?.set_modified(SystemTime::UNIX_EPOCH)?;
        let guard = exclusive(&cache)?;
        assert!(enforce(&cache, true, false, 10 << 20, &guard)?, "recent text root was evicted");
        assert!(
            names.symlink_metadata().is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
                && body.is_dir(),
            "wrong LRU victim"
        );
        drop(guard);
        let answer: Json =
            serde_json::from_str(&run(&b, "content:needle", Some(&cache), false, || false)?)?;
        assert_eq!(answer["rows"].as_array().map(Vec::len), Some(1), "content postings lost");
        drop(obtain(&b, &cache, false, false, false, &|| false)?);
        fs::File::create_new(names.join("fixture"))?.set_len(6 << 20)?;
        let guard = exclusive(&cache)?;
        assert!(!enforce(&cache, false, true, 10 << 20, &guard)?, "oversized root survived");
        assert!(
            names.symlink_metadata().is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
                && body.symlink_metadata().is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
            "eviction left part of a root"
        );
        Ok(())
    }
}
