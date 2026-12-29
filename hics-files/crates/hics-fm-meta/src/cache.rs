//! Per-attribute index. Detached values are never written back automatically.
use crate::{Error, Result, file};
use hics_fm_vfs::resolution;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use rustix::fs::{self, Mode, OFlags, ResolveFlags};
use std::{
    fs::{File, Metadata},
    os::unix::fs::MetadataExt,
    path::Path,
    time::{Duration, UNIX_EPOCH},
};

const LOCAL: ResolveFlags = file::WALK.union(ResolveFlags::NO_XDEV);

// SQLite opens its own path. Keep the directory and database pinned across
// that call and revalidate both before allowing the first statement.
pub(crate) struct Index<'a> {
    path: &'a Path,
    target: file::Target<'a>,
    parent: File,
    leaf: &'static str,
    held: File,
}

impl<'a> Index<'a> {
    pub(crate) fn metadata(path: &'a Path) -> Result<Self> {
        Self::new(path, "meta.sqlite", true, 0o022)
    }

    pub(crate) fn thumbnails(path: &'a Path) -> Result<Self> {
        Self::new(path, "index.sqlite3", false, 0o077)
    }

    fn new(path: &'a Path, leaf: &'static str, create_dir: bool, forbidden: u32) -> Result<Self> {
        let target = file::Target::new(path)?;
        let parent = resolution::state_directory(path, create_dir)?;
        let dir = target.confirm(&parent)?;
        if !dir.is_dir()
            || dir.uid() != rustix::process::geteuid().as_raw()
            || dir.mode() & forbidden != 0
        {
            return Err(Error::Invalid("unsafe metadata cache directory"));
        }
        // A pre-existing database needs only an identity pin. Do not open a
        // device or close a second read/write fd while SQLite owns locks.
        let held = match resolution::retry(|| {
            fs::openat2(
                &parent,
                leaf,
                OFlags::CREATE | OFlags::EXCL | OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOFOLLOW,
                Mode::RUSR | Mode::WUSR,
                LOCAL,
            )
        }) {
            Ok(created) => File::from(created),
            Err(rustix::io::Errno::EXIST) => {
                file::open_at(&parent, Path::new(leaf), OFlags::PATH, LOCAL)?
            },
            Err(e) => return Err(e.into()),
        };
        Self::private(&held.metadata()?)?;
        Ok(Self { path, target, parent, leaf, held })
    }

    fn private(m: &Metadata) -> Result<()> {
        if !m.is_file()
            || m.uid() != rustix::process::geteuid().as_raw()
            || m.nlink() != 1
            || m.mode() & 0o077 != 0
        {
            return Err(Error::Invalid("unsafe metadata cache file"));
        }
        Ok(())
    }

    fn check(&self) -> Result<bool> {
        self.target.confirm(&self.parent)?;
        let current = file::open_at(&self.parent, Path::new(self.leaf), OFlags::PATH, LOCAL)?;
        Self::private(&file::same_file(&self.held, &current)?)?;
        let mut sidecars = false;
        for suffix in ["-wal", "-shm", "-journal"] {
            let name = format!("{}{suffix}", self.leaf);
            match file::open_at(&self.parent, Path::new(&name), OFlags::PATH, LOCAL) {
                Ok(sidecar) => {
                    Self::private(&sidecar.metadata()?)?;
                    sidecars = true;
                },
                Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {},
                Err(e) => return Err(e),
            }
        }
        Ok(sidecars)
    }

    pub(crate) fn connect(&self) -> Result<Connection> {
        self.check()?;
        let db = Connection::open_with_flags(
            self.path.join(self.leaf),
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        self.check()?;
        Ok(db)
    }

    pub(crate) fn reset_thumbnail_index(&self) -> Result<()> {
        if self.leaf != "index.sqlite3" || self.check()? {
            return Err(Error::Invalid("unsafe thumbnail index recovery"));
        }
        let writable = file::open_at(
            &self.parent,
            Path::new(self.leaf),
            OFlags::RDWR | OFlags::NONBLOCK | OFlags::NOCTTY,
            LOCAL,
        )?;
        file::same_file(&self.held, &writable)?;
        if self.check()? {
            return Err(Error::Invalid("thumbnail journal appeared"));
        }
        writable.set_len(0)?;
        Ok(())
    }
}

pub(crate) fn open(dir: &Path) -> Result<Connection> {
    let db = Index::metadata(dir)?.connect()?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs as disk,
        os::unix::fs::{DirBuilderExt, symlink},
    };

    #[test]
    fn redirected_parent_cannot_create_metadata_cache() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let real = tmp.path().join("real");
        let alias = tmp.path().join("alias");
        disk::create_dir(&real)?;
        symlink(&real, &alias)?;
        assert!(
            open(&alias.join("cache")).is_err(),
            "cache creation followed the parent symlink {alias:?}"
        );
        let cache = real.join("cache");
        assert_eq!(
            cache.symlink_metadata().map(|m| m.file_type()).map_err(|e| e.kind()),
            Err(std::io::ErrorKind::NotFound),
            "expected no entry under redirected parent at {cache:?}"
        );
        Ok(())
    }

    #[test]
    fn reject_replaced_index_and_redirected_sidecars() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path().join("cache");
        disk::DirBuilder::new().mode(0o700).create(&dir)?;
        let other = tmp.path().join("sentinel");
        disk::write(&other, b"preserve")?;
        for index in [Index::metadata(&dir)?, Index::thumbnails(&dir)?] {
            for suffix in ["-wal", "-shm", "-journal"] {
                let name = dir.join(format!("{}{suffix}", index.leaf));
                symlink(&other, &name)?;
                assert!(index.connect().is_err(), "accepted redirected {suffix}");
                disk::remove_file(name)?;
            }
            let path = dir.join(index.leaf);
            disk::rename(&path, dir.join(format!("{}.saved", index.leaf)))?;
            disk::write(&path, b"replacement")?;
            assert!(
                matches!(index.connect(), Err(Error::Conflict)),
                "connecting to the replaced index {path:?} did not report a conflict"
            );
            assert!(
                index.reset_thumbnail_index().is_err(),
                "thumbnail recovery accepted the replacement at {path:?}"
            );
            assert_eq!(disk::read(path)?, b"replacement");
        }
        assert_eq!(disk::read(other)?, b"preserve");
        Ok(())
    }
}
