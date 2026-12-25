//! Per-attribute index. Detached values are never written back automatically.
use crate::{Error, Result};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::{
    fs::{self, Metadata, OpenOptions},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::Path,
    time::{Duration, UNIX_EPOCH},
};

/// # Errors: returns an error when the operation fails.
#[must_use = "handle the opened resource or propagate the failure"]
pub(crate) fn open(dir: &Path) -> Result<Connection> {
    if !dir.is_absolute() {
        return Err(Error::Invalid("absolute cache directory required"));
    }
    fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    let owner = rustix::process::geteuid().as_raw();
    let m = dir.symlink_metadata()?;
    if !m.is_dir() || m.uid() != owner || m.mode() & 0o022 != 0 {
        return Err(Error::Invalid("unsafe metadata cache directory"));
    }
    let path = dir.join("meta.sqlite");
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&path)?;
    let m = file.metadata()?;
    if !m.is_file() || m.uid() != owner || m.nlink() != 1 || m.mode() & 0o077 != 0 {
        return Err(Error::Invalid("unsafe metadata cache file"));
    }
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.busy_timeout(Duration::from_secs(2))?;
    db.execute_batch(
        "PRAGMA trusted_schema=OFF;
        CREATE TABLE IF NOT EXISTS own_attr(
        dev INTEGER NOT NULL, ino INTEGER NOT NULL, field TEXT NOT NULL, value TEXT NOT NULL,
        birth TEXT, sec INTEGER NOT NULL, ns INTEGER NOT NULL, size INTEGER NOT NULL,
        portable INTEGER NOT NULL, PRIMARY KEY(dev,ino,field)) WITHOUT ROWID;
        CREATE INDEX IF NOT EXISTS by_field ON own_attr(field,value);",
    )?;
    Ok(db)
}
fn birth(m: &Metadata) -> Option<String> {
    m.created().ok()?.duration_since(UNIX_EPOCH).ok().map(|t| t.as_nanos().to_string())
}
/// # Errors: returns an error when the operation fails.
pub(crate) fn get(db: &Connection, m: &Metadata, key: &str) -> Result<Option<(String, bool)>> {
    let value=db.query_row("SELECT value,portable FROM own_attr WHERE dev=? AND ino=? AND field=?
        AND (birth=? OR (birth IS NULL AND sec=? AND ns=? AND size=?)) AND length(CAST(value AS BLOB))<=65536",
        params![i64::from_ne_bytes(m.dev().to_ne_bytes()),i64::from_ne_bytes(m.ino().to_ne_bytes()),key,birth(m),m.ctime(),m.ctime_nsec(),i64::from_ne_bytes(m.size().to_ne_bytes())],
        |r|Ok((r.get(0)?,r.get(1)?))).optional()?;
    Ok(value)
}
/// # Errors: returns an error when the operation fails.
pub(crate) fn put(
    db: &Connection,
    m: &Metadata,
    key: &str,
    value: &str,
    portable: bool,
) -> Result<()> {
    db.execute(
        "INSERT INTO own_attr(dev,ino,field,value,birth,sec,ns,size,portable)
        VALUES(?,?,?,?,?,?,?,?,?) ON CONFLICT(dev,ino,field) DO UPDATE SET
          value=excluded.value, birth=excluded.birth, sec=excluded.sec, ns=excluded.ns,
          size=excluded.size, portable=excluded.portable
        WHERE (value,birth,sec,ns,size,portable) IS NOT
          (excluded.value,excluded.birth,excluded.sec,excluded.ns,excluded.size,excluded.portable)",
        params![
            i64::from_ne_bytes(m.dev().to_ne_bytes()),
            i64::from_ne_bytes(m.ino().to_ne_bytes()),
            key,
            value,
            birth(m),
            m.ctime(),
            m.ctime_nsec(),
            i64::from_ne_bytes(m.size().to_ne_bytes()),
            portable
        ],
    )?;
    Ok(())
}
