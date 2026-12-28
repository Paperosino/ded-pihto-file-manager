//! Advisory private thumbnail recency. Never grants authority to delete a file.
//! Call only under private thumbnail session admission, on a blocking worker.
use crate::{Error, Result};
use rusqlite::{Connection, OpenFlags};
use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Convert a configured MiB budget. Reject out-of-range values before multiplication.
pub fn budget(mib: Option<i64>) -> u64 {
    mib.filter(|n| (64..=8192).contains(n)).and_then(|n| u64::try_from(n).ok()).unwrap_or(512)
        * 1024
        * 1024
}

fn database(root: &Path) -> Result<Connection> {
    let owner = rustix::process::geteuid().as_raw();
    let dir = root.symlink_metadata()?;
    if !root.is_absolute() || !dir.is_dir() || dir.uid() != owner || dir.mode() & 0o077 != 0 {
        return Err(Error::Invalid("unsafe thumbnail root"));
    }
    let path = root.join("index.sqlite3");
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .truncate(false)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&path)?;
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let p = root.join(format!("index.sqlite3{suffix}"));
        let m = match p.symlink_metadata() {
            Ok(m) => m,
            Err(e) if !suffix.is_empty() && e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        };
        if !m.is_file() || m.nlink() != 1 || m.uid() != owner || m.mode() & 0o077 != 0 {
            return Err(Error::Invalid("unsafe thumbnail index"));
        }
    }
    let open = || -> rusqlite::Result<Connection> {
        let db = Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        db.busy_timeout(Duration::ZERO)?;
        db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;
            CREATE TABLE IF NOT EXISTS recent(name TEXT PRIMARY KEY,last_used_ns INTEGER NOT NULL) WITHOUT ROWID;")?;
        Ok(db)
    };
    match open() {
        Err(e)
            if matches!(
                e.sqlite_error_code(),
                Some(rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase)
            ) =>
        {
            // Never remove sidecars or rewrite a database still in use.
            if ["-wal", "-shm", "-journal"]
                .iter()
                .any(|s| root.join(format!("index.sqlite3{s}")).try_exists().unwrap_or(true))
            {
                return Err(e.into());
            }
            file.set_len(0)?;
            Ok(open()?)
        },
        other => Ok(other?),
    }
}

#[derive(Default)]
struct Batch {
    root: PathBuf,
    first: Option<Instant>,
    pending: BTreeMap<String, i64>,
}
static BATCH: Mutex<Option<Batch>> = Mutex::new(None);
fn batch() -> std::sync::MutexGuard<'static, Option<Batch>> {
    BATCH.lock().unwrap_or_else(|error| {
        // Discard advisory writes if a root switch or flush was interrupted.
        let mut slot = error.into_inner();
        *slot = None;
        BATCH.clear_poison();
        slot
    })
}
impl Batch {
    fn record(&mut self, root: &Path, name: &str, now: Instant, stamp: i64) -> Result<()> {
        if self.root != root {
            *self = Self { root: root.to_owned(), ..Self::default() };
        }
        self.pending.insert(name.to_owned(), stamp);
        if self.pending.len() < 256
            && now.duration_since(*self.first.get_or_insert(now)) < Duration::from_secs(5)
        {
            return Ok(());
        }
        let rows = std::mem::take(&mut self.pending);
        self.first = None;
        let mut db = database(root)?;
        let tx = db.transaction()?;
        {
            let mut insert=tx.prepare("INSERT INTO recent VALUES(?1,?2) ON CONFLICT(name) DO UPDATE SET last_used_ns=max(last_used_ns,excluded.last_used_ns)")?;
            for (key, time) in rows {
                insert.execute((key, time))?;
            }
        }
        tx.execute("DELETE FROM recent WHERE name IN (SELECT name FROM recent ORDER BY last_used_ns DESC LIMIT -1 OFFSET 2048)",[])?;
        tx.commit()?;
        Ok(())
    }
}
/// # Errors: returns an error when the operation fails.
/// Buffer one access by hashed file name, never by URI.
pub fn touch(root: &Path, name: &str) -> Result<()> {
    if name.len() != 36
        || !name.ends_with(".png")
        || !name.as_bytes().get(..32).is_some_and(|stem| stem.iter().all(u8::is_ascii_hexdigit))
    {
        return Err(Error::Invalid("invalid thumbnail name"));
    }
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    batch().get_or_insert_with(Batch::default).record(
        root,
        name,
        Instant::now(),
        i64::try_from(stamp).unwrap_or(i64::MAX),
    )
}
/// # Errors: returns an error when the operation fails.
/// Combine committed and buffered last-use times for the next private eviction.
pub fn recency(root: &Path) -> Result<BTreeMap<String, i64>> {
    let db = database(root)?;
    let mut query = db.prepare(
        "SELECT name,last_used_ns FROM recent WHERE length(CAST(name AS BLOB))=36 LIMIT 2048",
    )?;
    let mut times = query
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<BTreeMap<String, i64>>>()?;
    if let Some(b) = batch().as_ref().filter(|b| b.root == root) {
        for (k, v) in &b.pending {
            let t = times.entry(k.clone()).or_default();
            *t = (*t).max(*v);
        }
    }
    Ok(times)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn budget_rejects_outliers_and_preserves_endpoints() {
        eprintln!("CHAPTER disk_bytes={}", budget(None));
        for (input, expected) in
            [(None, 512), (Some(32), 512), (Some(9000), 512), (Some(64), 64), (Some(8192), 8192)]
        {
            assert_eq!(budget(input), expected << 20, "MiB input {input:?}");
        }
    }
    #[test]
    fn batches_by_count_and_time_and_recovers_truncated_index() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("thumbs");
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(&root)?;
        let sentinel = temp.path().join("shared.png");
        fs::write(&sentinel, b"shared")?;
        let t = Instant::now();
        let mut batch = Batch::default();
        for n in 0..1000 {
            batch.record(&root, &format!("{n:032x}.png"), t, n)?;
            if n == 254 {
                assert_eq!(fs::read_dir(&root)?.count(), 0, "early transaction at {n}");
            }
        }
        assert_eq!(recency(&root)?.len(), 768, "three groups of 256");
        batch.record(&root, &format!("{:032x}.png", 0), t + Duration::from_secs(5), 2000)?;
        let times = recency(&root)?;
        assert_eq!(times.len(), 1000);
        assert_eq!(times[&format!("{:032x}.png", 0)], 2000);
        {
            let db = database(&root)?;
            assert_eq!(db.query_row("pragma journal_mode", [], |r| r.get::<_, String>(0))?, "wal");
            assert_eq!(db.query_row("pragma synchronous", [], |r| r.get::<_, i64>(0))?, 1);
        }
        fs::OpenOptions::new().write(true).open(root.join("index.sqlite3"))?.set_len(71)?;
        assert_eq!(recency(&root)?.len(), 0, "truncated cache must rebuild");
        assert_eq!(fs::read(sentinel)?, b"shared");
        Ok(())
    }
}
