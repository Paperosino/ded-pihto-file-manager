//! Private per-file open statistics. A successful launch must not modify the document.
use crate::{Error, Result, cache};
use rusqlite::TransactionBehavior;
use std::{
    fs::File,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

const COUNT: &str = "local.opened";
const LAST: &str = "local.opened-at-ns";
const XATTR_OPENED: &str = "user.hics.opened";

fn write_portable(file: &File, count: u64) -> Result<()> {
    let value = count.to_string();
    for _ in 0..2 {
        let old = crate::file::read(file, XATTR_OPENED)?;
        if old.as_deref() == Some(value.as_str()) {
            return Ok(());
        }
        match crate::file::write(file, XATTR_OPENED, old.as_deref(), &value) {
            Ok(()) => {
                crate::file::verify(file, XATTR_OPENED, &value)?;
                return Ok(());
            },
            Err(Error::Conflict) => continue,
            Err(Error::Io(error))
                if matches!(
                    error.raw_os_error(),
                    Some(libc::EOPNOTSUPP | libc::EPERM | libc::EACCES)
                ) =>
            {
                return Ok(());
            },
            Err(error) => return Err(error),
        }
    }
    Err(Error::Conflict)
}

/// Called after desktop dispatch with the actual opened handle, on a worker.
pub fn record(dir: &Path, file: &File) -> Result<bool> {
    record_at(dir, file, || {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|t| t.as_nanos())
            .map_err(|_| Error::Invalid("clock before epoch"))
    })
}
fn record_at(dir: &Path, file: &File, now: impl FnOnce() -> Result<u128>) -> Result<bool> {
    let mut db = cache::open(dir)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(Error::Invalid("expected regular file"));
    }
    let now = now()?;
    if let Some((raw, _)) = cache::get(&tx, &meta, LAST)? {
        let last = raw.parse::<u128>().map_err(|_| Error::Invalid("invalid last opening"))?;
        if now.saturating_sub(last) < 60_000_000_000 {
            return Ok(false);
        }
    }
    let previous = cache::get(&tx, &meta, COUNT)?
        .map(|(raw, _)| raw.parse::<u64>().map_err(|_| Error::Invalid("invalid open count")))
        .transpose()?
        .unwrap_or_default();
    let count = previous.saturating_add(1);
    cache::put(&tx, &meta, COUNT, &count.to_string(), false)?;
    cache::put(&tx, &meta, LAST, &now.to_string(), false)?;
    tx.commit()?;
    write_portable(file, count)?;
    Ok(true)
}

pub(crate) fn read(db: &rusqlite::Connection, meta: &std::fs::Metadata) -> Result<Option<String>> {
    Ok(cache::get(db, meta, COUNT)?
        .and_then(|(raw, _)| raw.parse::<u64>().ok())
        .map(|n| n.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn ten_opens_and_aliases_count_once_until_sixty_seconds()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("document");
        let alias = root.path().join("alias");
        fs::write(&path, "data")?;
        fs::hard_link(&path, &alias)?;
        let file = File::open(&path)?;
        let other = File::open(alias)?;
        let dir = root.path().join("cache");
        for i in 0..10 {
            assert_eq!(
                record_at(&dir, if i % 2 == 0 { &file } else { &other }, || Ok(100 + i))?,
                i == 0,
                "open {i}"
            );
        }
        let db = cache::open(&dir)?;
        assert_eq!(
            read(&db, &file.metadata()?)?.as_deref(),
            Some("1"),
            "one increment across hardlinks"
        );
        assert_eq!(
            crate::file::read(&file, XATTR_OPENED)?.as_deref(),
            Some("1"),
            "portable opened xattr follows the SQLite count"
        );
        assert!(!record_at(&dir, &file, || Ok(99))?, "clock rollback must not add an open");
        assert!(!record_at(&dir, &file, || Ok(60_000_000_099))?, "early increment");
        assert!(record_at(&dir, &other, || Ok(60_000_000_100))?, "exactly one minute");
        fs::remove_file(&path)?;
        fs::write(&path, "other")?;
        assert_eq!(read(&db, &fs::metadata(path)?)?, None, "replacement inherits no history");
        assert_eq!(read(&db, &file.metadata()?)?.as_deref(), Some("2"), "retained descriptor");
        Ok(())
    }
}
