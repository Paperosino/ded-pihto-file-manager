//! Keep MIME probes within the selected parent and refuse substituted leaves.
use crate::namespace;
use rustix::fs::{Mode, OFlags};
use std::fs::{File, Metadata};
use std::io::{self, Read};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

// XDG caches are replaceable inputs, not a reason to block the application
// on a FIFO or allocate the whole address space for a bogus sparse file.
const CACHE_LIMIT: u64 = 64 * 1024 * 1024;

pub(super) struct Source<'a> {
    parent: File,
    leaf: &'a [u8],
    // Keep this descriptor open until the readable handle has been checked.
    pin: File,
    pub(super) metadata: Metadata,
}

impl<'a> Source<'a> {
    pub(super) fn pin(path: &'a Path) -> io::Result<Self> {
        let missing = || io::Error::from(io::ErrorKind::InvalidInput);
        let (dir, leaf) = if path == Path::new("/") {
            (path, b".".as_slice())
        } else {
            (
                path.parent().ok_or_else(missing)?,
                path.file_name().ok_or_else(missing)?.as_encoded_bytes(),
            )
        };
        let parent =
            namespace::entry(dir.as_os_str().as_encoded_bytes(), libc::O_PATH | libc::O_DIRECTORY)?;
        let pin = File::from(namespace::beneath(
            &parent,
            leaf,
            OFlags::PATH | OFlags::NOFOLLOW,
            Mode::empty(),
        )?);
        let metadata = pin.metadata()?;
        Ok(Self { parent, leaf, pin, metadata })
    }

    pub(super) fn open(&self) -> io::Result<File> {
        if !self.metadata.is_file() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let file = File::from(namespace::beneath(
            &self.parent,
            self.leaf,
            OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW,
            Mode::empty(),
        )?);
        let current = file.metadata()?;
        let original = self.pin.metadata()?;
        if !current.is_file() || (current.dev(), current.ino()) != (original.dev(), original.ino())
        {
            return Err(io::Error::from_raw_os_error(libc::ESTALE));
        }
        Ok(file)
    }
}
pub(super) fn read_cache(path: &Path) -> io::Result<Vec<u8>> {
    let source = Source::pin(path)?;
    let file = if source.metadata.is_symlink() {
        let target =
            namespace::observe_target(&source.parent, source.leaf, namespace::Observation::Follow)?;
        namespace::reopen_pin(&File::from(target), false)?
    } else {
        source.open()?
    };
    let before = file.metadata()?;
    if !before.is_file() || before.len() > CACHE_LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = Vec::new();
    (&file).take(before.len() + 1).read_to_end(&mut bytes)?;
    let after = file.metadata()?;
    if bytes.len() as u64 != before.len()
        || (before.ctime(), before.ctime_nsec()) != (after.ctime(), after.ctime_nsec())
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

#[test]
fn mime_probe_refuses_substitution_and_retains_parent() -> io::Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().join("live");
    let path = dir.join("item");
    let saved = tmp.path().join("saved");
    std::fs::create_dir(&dir)?;
    std::fs::write(&path, b"first")?;
    let source = Source::pin(&path)?;
    std::fs::rename(&dir, &saved)?;
    std::fs::create_dir(&dir)?;
    std::fs::write(&path, b"other")?;
    let mut body = String::new();
    source.open()?.read_to_string(&mut body)?;
    assert_eq!(body, "first");
    std::fs::remove_file(saved.join("item"))?;
    std::fs::write(saved.join("item"), b"other")?;
    assert_eq!(source.open().err().and_then(|e| e.raw_os_error()), Some(libc::ESTALE));
    Ok(())
}

#[test]
fn mime_cache_bounds_and_redirects() -> io::Result<()> {
    use std::os::{fd::AsRawFd, unix::fs::symlink};
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("mime.cache");
    let regular = tmp.path().join("real");
    std::fs::write(&regular, b"cache")?;
    symlink(&regular, &path)?;
    assert_eq!(read_cache(&path)?, b"cache");
    std::fs::remove_file(&path)?;
    let held = File::open(&regular)?;
    symlink(format!("/proc/thread-self/fd/{}", held.as_raw_fd()), &path)?;
    assert!(read_cache(&path).is_err(), "followed a procfs magic link");
    std::fs::remove_file(&path)?;
    File::create(&path)?.set_len(CACHE_LIMIT + 1)?;
    assert_eq!(read_cache(&path).err().map(|e| e.kind()), Some(io::ErrorKind::InvalidData));
    Ok(())
}
