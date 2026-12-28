//! Private per-file open statistics. A successful launch must not modify the document.
use crate::{Error, Result, cache};
use rusqlite::TransactionBehavior;
use rustix::fs::{FlockOperation, flock};
use std::{
    fs::File,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

const COUNT: &str = "local.opened";
const LAST: &str = "local.opened-at-ns";
const XATTR_OPENED: &str = "user.hics.opened";
const XATTR_OPENED_AT: &str = "user.hics.opened-at-ns";

struct FileLock<'a>(&'a File);
impl Drop for FileLock<'_> {
    fn drop(&mut self) {
        if let Err(error) = flock(self.0, FlockOperation::Unlock) {
            tracing::warn!(target:"hics_files", errno=error.raw_os_error(), "Open metadata unlock failed");
        }
    }
}
fn lock_file(file: &File) -> Result<FileLock<'_>> {
    flock(file, FlockOperation::LockExclusive)?;
    Ok(FileLock(file))
}

fn unsupported(error: &Error) -> bool {
    matches!(
        error,
        Error::Io(error)
            if matches!(error.raw_os_error(), Some(libc::EOPNOTSUPP | libc::EPERM | libc::EACCES | libc::EROFS | libc::ENOSYS | libc::EINVAL))
    )
}

/// # Errors: returns an error when the operation fails.
/// Portable count for the UI/read-through path.
pub(crate) fn read_portable(file: &File) -> Result<Option<u64>> {
    match crate::file::read(file, XATTR_OPENED) {
        Ok(Some(raw)) => Ok(raw.parse::<u64>().ok()),
        Ok(None) => Ok(None),
        Err(error) if unsupported(&error) || matches!(error, Error::Invalid(_)) => Ok(None),
        Err(error) => Err(error),
    }
}

fn read_portable_at(file: &File) -> Result<Option<u128>> {
    match crate::file::read(file, XATTR_OPENED_AT) {
        Ok(Some(raw)) => Ok(raw.parse::<u128>().ok()),
        Ok(None) => Ok(None),
        Err(error) if unsupported(&error) || matches!(error, Error::Invalid(_)) => Ok(None),
        Err(error) => Err(error),
    }
}

type WriteAttribute = fn(&File, &str, Option<&str>, &str) -> Result<()>;

fn write_portable(file: &File, key: &str, value: &str, write: WriteAttribute) -> Result<()> {
    for _ in 0..2 {
        let old = match crate::file::read(file, key) {
            Ok(value) => value,
            Err(error) if unsupported(&error) || matches!(error, Error::Invalid(_)) => {
                return Ok(());
            },
            Err(error) => return Err(error),
        };
        if old.as_deref() == Some(value) {
            return Ok(());
        }
        match write(file, key, old.as_deref(), value) {
            Ok(()) => {
                crate::file::verify(file, key, value)?;
                return Ok(());
            },
            Err(Error::Conflict) => continue,
            Err(Error::NfsMetadataDenied) => return Ok(()),
            Err(error) if unsupported(&error) || matches!(error, Error::Invalid(_)) => {
                return Ok(());
            },
            Err(error) => return Err(error),
        }
    }
    Err(Error::Conflict)
}

/// # Errors: returns an error when the operation fails.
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
    record_with_writer(dir, file, now, crate::file::write)
}

fn record_with_writer(
    dir: &Path,
    file: &File,
    now: impl FnOnce() -> Result<u128>,
    write: WriteAttribute,
) -> Result<bool> {
    let mut db = cache::open(dir)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(Error::Invalid("expected regular file"));
    }
    let now = now()?;
    let _lock = lock_file(file)?;
    let previous = cache::get(&tx, &meta, COUNT)?
        .map(|(raw, _)| raw.parse::<u64>().map_err(|_| Error::Invalid("invalid open count")))
        .transpose()?
        .unwrap_or_default();
    // The portable xattr is authoritative when it has a higher count (for
    // example after copying a file with its xattrs or deleting the cache).
    let portable = read_portable(file)?;
    // A denied replacement can leave a readable, older portable value.
    // Never roll back accepted local increments during the debounce window.
    let base = portable.unwrap_or_default().max(previous);
    let cached_last = cache::get(&tx, &meta, LAST)?
        .map(|(raw, _)| raw.parse::<u128>().map_err(|_| Error::Invalid("invalid last opening")))
        .transpose()?;
    let last = cached_last.into_iter().chain(read_portable_at(file)?).max();
    if let Some(last) = last {
        if now.saturating_sub(last) < 60_000_000_000 {
            if previous != base {
                cache::put(&tx, &meta, COUNT, &base.to_string(), false)?;
                tx.commit()?;
            }
            return Ok(false);
        }
    }
    let count = base.saturating_add(1);
    // Writing the xattr changes ctime on filesystems without birth time; the
    // SQLite identity row must use the post-write metadata or the 60 s window
    // would be lost on the next open.
    write_portable(file, XATTR_OPENED, &count.to_string(), write)?;
    write_portable(file, XATTR_OPENED_AT, &now.to_string(), write)?;
    let after = file.metadata()?;
    cache::put(&tx, &after, COUNT, &count.to_string(), false)?;
    cache::put(&tx, &after, LAST, &now.to_string(), false)?;
    tx.commit()?;
    Ok(true)
}

/// # Errors: returns an error when the operation fails.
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
    fn denied_nfs_replacement_still_commits_local_statistics()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        fn deny<const COUNT_DENIED: bool>(
            file: &File,
            key: &str,
            old: Option<&str>,
            new: &str,
        ) -> Result<()> {
            if (key == XATTR_OPENED) == COUNT_DENIED {
                assert_eq!(old, Some("1"), "denial must occur on replacement");
                return Err(Error::NfsMetadataDenied);
            }
            crate::file::write(file, key, old, new)
        }

        let cases: [(WriteAttribute, &str, &str); 2] =
            [(deny::<true>, "1", "60000000001"), (deny::<false>, "2", "1")];
        for (write, count, timestamp) in cases {
            let root = tempfile::tempdir()?;
            let file = File::create(root.path().join("document"))?;
            let dir = root.path().join("cache");
            assert!(record_at(&dir, &file, || Ok(1))?, "seed both attributes");
            assert!(
                record_with_writer(&dir, &file, || Ok(60_000_000_001), write)?,
                "denied portable write must allow local recording"
            );
            let db = cache::open(&dir)?;
            let meta = file.metadata()?;
            assert_eq!(read(&db, &meta)?.as_deref(), Some("2"), "local count");
            assert_eq!(
                cache::get(&db, &meta, LAST)?.map(|(raw, _)| raw).as_deref(),
                Some("60000000001"),
                "local timestamp"
            );
            assert_eq!(crate::file::read(&file, XATTR_OPENED)?.as_deref(), Some(count));
            assert_eq!(crate::file::read(&file, XATTR_OPENED_AT)?.as_deref(), Some(timestamp));
            assert!(
                !record_with_writer(&dir, &file, || Ok(60_000_000_002), write)?,
                "a repeated opening inside the window must not count twice"
            );
            assert_eq!(read(&db, &meta)?.as_deref(), Some("2"), "retain the local increment");
            assert!(
                record_with_writer(&dir, &file, || Ok(120_000_000_001), write)?,
                "the next window counts even if the server still refuses replacement"
            );
            assert_eq!(read(&db, &file.metadata()?)?.as_deref(), Some("3"), "second increment");
            assert!(
                record_at(&dir, &file, || Ok(180_000_000_001))?,
                "after recovery persist all accepted openings"
            );
            assert_eq!(read_portable(&file)?, Some(4), "portable count after recovery");
        }
        Ok(())
    }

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
        // A second cache/profile sees the portable timestamp and count.
        let other_dir = root.path().join("other-cache");
        assert!(
            !record_at(&other_dir, &file, || Ok(60_000_000_150))?,
            "another cache must honor the 60 s window"
        );
        assert_eq!(
            crate::file::read(&file, XATTR_OPENED)?.as_deref(),
            Some("2"),
            "another cache did not rewrite the count"
        );
        assert!(
            record_at(&other_dir, &file, || Ok(120_000_000_101))?,
            "after the portable window a new cache may increment"
        );
        assert_eq!(
            crate::file::read(&file, XATTR_OPENED)?.as_deref(),
            Some("3"),
            "portable count after second cache"
        );
        fs::remove_file(&path)?;
        fs::write(&path, "other")?;
        assert_eq!(read(&db, &fs::metadata(path)?)?, None, "replacement inherits no history");
        assert_eq!(read(&db, &file.metadata()?)?.as_deref(), Some("2"), "retained descriptor");
        Ok(())
    }

    #[test]
    fn portable_xattr_higher_count_is_preserved_and_incremented()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("migrated");
        fs::write(&path, "data")?;
        let file = File::open(&path)?;
        crate::file::write(&file, XATTR_OPENED, None, "42")?;
        let dir = root.path().join("cache");
        assert!(record_at(&dir, &file, || Ok(100))?, "fresh cache must increment portable count");
        assert_eq!(crate::file::read(&file, XATTR_OPENED)?.as_deref(), Some("43"));
        let db = cache::open(&dir)?;
        assert_eq!(read(&db, &file.metadata()?)?.as_deref(), Some("43"));
        assert!(!record_at(&dir, &file, || Ok(101))?, "repeat inside 60 s must stay suppressed");
        assert_eq!(crate::file::read(&file, XATTR_OPENED)?.as_deref(), Some("43"));
        Ok(())
    }

    #[test]
    fn malformed_portable_timestamp_is_ignored()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("malformed");
        fs::write(&path, "data")?;
        let file = File::open(&path)?;
        crate::file::write(&file, XATTR_OPENED_AT, None, "garbage")?;
        let dir = root.path().join("cache");
        assert!(record_at(&dir, &file, || Ok(100))?, "malformed timestamp must not stop counting");
        assert_eq!(crate::file::read(&file, XATTR_OPENED)?.as_deref(), Some("1"));
        Ok(())
    }
}
