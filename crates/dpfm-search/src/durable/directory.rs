//! Keep one pinned slot across Tantivy readers, writers and merge workers.
//! MmapDirectory alone canonicalizes its root, losing an original dirfd.
use super::slot;
use rustix::fs::{self, Mode, OFlags};
use std::{
    ffi::CString,
    fs::File,
    io::{self, Read, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{FileExt, MetadataExt},
    },
    path::Path,
    sync::Arc,
};
use tantivy::directory::{
    AntiCallToken, Directory, DirectoryLock, FileHandle, Lock, OwnedBytes, TerminatingWrite,
    WatchCallback, WatchCallbackList, WatchHandle, WritePtr,
    error::{DeleteError, LockError, OpenReadError, OpenWriteError},
};

#[derive(Clone)]
pub(super) struct Catalog {
    dir: Arc<File>,
    callbacks: Arc<WatchCallbackList>,
}
struct Writer(File);

#[derive(Debug)]
struct Segment {
    file: File,
    len: usize,
}

impl tantivy::HasLen for Segment {
    fn len(&self) -> usize {
        self.len
    }
}

impl FileHandle for Segment {
    fn read_bytes(&self, range: std::ops::Range<usize>) -> io::Result<OwnedBytes> {
        if range.start > range.end || range.end > self.len {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let offset = u64::try_from(range.start).map_err(io::Error::other)?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(range.len()).map_err(io::Error::other)?;
        bytes.resize(range.len(), 0);
        self.file.read_exact_at(&mut bytes, offset)?;
        Ok(OwnedBytes::new(bytes))
    }
}

impl std::fmt::Debug for Catalog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Catalog")
    }
}
impl Catalog {
    pub(super) fn new(dir: &File) -> io::Result<Self> {
        slot::marker(dir)?;
        Ok(Self { dir: Arc::new(dir.try_clone()?), callbacks: Arc::default() })
    }
    fn file(&self, path: &Path, flags: OFlags) -> io::Result<File> {
        let mode =
            if flags.contains(OFlags::CREATE) { Mode::RUSR | Mode::WUSR } else { Mode::empty() };
        let f = slot::child(&self.dir, &leaf(path)?, flags, mode)?;
        let meta = f.metadata()?;
        if !meta.is_file() || meta.nlink() != 1 || meta.uid() != rustix::process::geteuid().as_raw()
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(f)
    }
    fn read(&self, path: &Path) -> Result<File, OpenReadError> {
        self.file(path, OFlags::RDONLY).map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                OpenReadError::FileDoesNotExist(path.to_owned())
            } else {
                OpenReadError::wrap_io_error(e, path.to_owned())
            }
        })
    }
}
impl Write for Writer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}
impl TerminatingWrite for Writer {
    fn terminate_ref(&mut self, _: AntiCallToken) -> io::Result<()> {
        self.flush()?;
        self.0.sync_data()
    }
}
impl Directory for Catalog {
    fn get_file_handle(&self, path: &Path) -> Result<Arc<dyn FileHandle>, OpenReadError> {
        let file = self.read(path)?;
        // Keep the admitted inode even across publication and unlink. Positional
        // reads share no cursor and never reopen a pathname in a merge thread.
        let len = file
            .metadata()
            .and_then(|m| usize::try_from(m.len()).map_err(io::Error::other))
            .map_err(|e| OpenReadError::wrap_io_error(e, path.to_owned()))?;
        Ok(Arc::new(Segment { file, len }))
    }
    fn delete(&self, path: &Path) -> Result<(), DeleteError> {
        leaf(path)
            .and_then(|name| Ok(fs::unlinkat(&*self.dir, &name, fs::AtFlags::empty())?))
            .map_err(|e| {
                if e.kind() == io::ErrorKind::NotFound {
                    DeleteError::FileDoesNotExist(path.to_owned())
                } else {
                    DeleteError::IoError { filepath: path.to_owned(), io_error: Arc::new(e) }
                }
            })
    }
    fn exists(&self, path: &Path) -> Result<bool, OpenReadError> {
        match self.read(path) {
            Ok(_) => Ok(true),
            Err(OpenReadError::FileDoesNotExist(_)) => Ok(false),
            Err(e) => Err(e),
        }
    }
    fn open_write(&self, path: &Path) -> Result<WritePtr, OpenWriteError> {
        let file =
            self.file(path, OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY).map_err(|e| {
                if e.kind() == io::ErrorKind::AlreadyExists {
                    OpenWriteError::FileAlreadyExists(path.to_owned())
                } else {
                    OpenWriteError::wrap_io_error(e, path.to_owned())
                }
            })?;
        Ok(io::BufWriter::new(Box::new(Writer(file))))
    }
    fn atomic_read(&self, path: &Path) -> Result<Vec<u8>, OpenReadError> {
        let mut bytes = Vec::new();
        self.read(path)?
            .read_to_end(&mut bytes)
            .map_err(|e| OpenReadError::wrap_io_error(e, path.to_owned()))?;
        Ok(bytes)
    }
    fn atomic_write(&self, path: &Path, data: &[u8]) -> io::Result<()> {
        let name = leaf(path)?;
        crate::publication::publish(
            &self.dir,
            name.to_str().map_err(io::Error::other)?,
            data,
            || Ok(fs::RenameFlags::empty()),
        )
        .map_err(|error| match error {
            crate::SearchError::Io(e) => e,
            crate::SearchError::System(e) | crate::SearchError::Publish(e) => e.into(),
            other => io::Error::other(other),
        })?;
        if path == Path::new("meta.json") {
            drop(self.callbacks.broadcast());
        }
        Ok(())
    }
    fn sync_directory(&self) -> io::Result<()> {
        self.dir.sync_all()
    }
    fn acquire_lock(&self, lock: &Lock) -> Result<DirectoryLock, LockError> {
        let f = self
            .file(&lock.filepath, OFlags::CREATE | OFlags::WRONLY)
            .map_err(LockError::wrap_io_error)?;
        let kind = if lock.is_blocking {
            fs::FlockOperation::LockExclusive
        } else {
            fs::FlockOperation::NonBlockingLockExclusive
        };
        fs::flock(&f, kind).map_err(|e| {
            if e == rustix::io::Errno::AGAIN {
                LockError::LockBusy
            } else {
                LockError::wrap_io_error(e.into())
            }
        })?;
        Ok(DirectoryLock::from(Box::new(f)))
    }
    fn watch(&self, callback: WatchCallback) -> tantivy::Result<WatchHandle> {
        Ok(self.callbacks.subscribe(callback))
    }
}
fn leaf(path: &Path) -> io::Result<CString> {
    let bytes = path.as_os_str().as_bytes();
    if matches!(bytes, b"" | b"." | b"..") || bytes.contains(&b'/') {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(CString::new(bytes)?)
}

#[test]
fn catalog_writes_and_mappings_survive_slot_replacement() -> super::Result<()> {
    let root = tempfile::tempdir()?;
    let parent = File::open(root.path())?;
    let pin = slot::create(&parent, false)?;
    let catalog = Catalog::new(&pin)?;
    let key = Path::new("one");
    catalog.atomic_write(key, b"before")?;
    let segment = catalog.open_read(key).map_err(io::Error::other)?;
    let live = root.path().join("catalog-v3");
    let saved = root.path().join("saved");
    std::fs::rename(&live, &saved)?;
    slot::create(&parent, false)?;
    std::fs::write(live.join(key), b"foreign")?;
    catalog.atomic_write(key, b"after")?;
    assert_eq!(&*segment.slice(1..4).read_bytes()?, b"efo");
    assert_eq!(&*segment.read_bytes()?, b"before");
    for _ in 0..2 {
        let files = slot::files(&catalog.dir)?;
        assert!(
            files.iter().any(|(name, meta)| name == "one" && meta.len() == 5),
            "catalog cursor lost the five-byte entry in the original slot"
        );
    }
    assert_eq!(catalog.atomic_read(key).map_err(io::Error::other)?, b"after");
    assert_eq!(std::fs::read(saved.join(key))?, b"after");
    assert!(
        catalog.atomic_write(Path::new("../one"), b"escape").is_err(),
        "accepted parent traversal"
    );
    assert!(slot::retire(&parent, c"catalog-v3", &pin).is_err(), "retired unmeasured replacement");
    assert_eq!(std::fs::read(live.join(key))?, b"foreign");
    assert_eq!(std::fs::read(saved.join(key))?, b"after");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segment_rejects_overrun_and_truncated_reads() -> io::Result<()> {
        let mut file = tempfile::tempfile()?;
        file.write_all(b"abc")?;
        let segment = Segment { file, len: 3 };
        assert_eq!(&*segment.read_bytes(3..3)?, b"");
        assert_eq!(
            segment.read_bytes(1..4).err().map(|e| e.kind()),
            Some(io::ErrorKind::InvalidInput)
        );
        segment.file.set_len(1)?;
        assert_eq!(
            segment.read_bytes(0..3).err().map(|e| e.kind()),
            Some(io::ErrorKind::UnexpectedEof)
        );
        Ok(())
    }
}
