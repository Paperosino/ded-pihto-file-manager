//! Descriptor-relative archive I/O. Only the volume entry and the kernel's
//! descriptor directory are allowed to start outside a caller-owned dirfd.
use rustix::fs::{self, Mode, OFlags, ResolveFlags};
use std::{
    fs::File,
    io,
    path::{Component, Path, PathBuf},
};

pub(super) use hics_fm_vfs::resolution::{read_pin, retry};

const WALK: ResolveFlags = ResolveFlags::BENEATH.union(ResolveFlags::NO_MAGICLINKS);
const DIR: OFlags = OFlags::PATH.union(OFlags::DIRECTORY).union(OFlags::CLOEXEC);

#[must_use = "use the pinned descriptor or propagate the lookup error"]
pub(super) fn confined(
    dir: &File,
    name: impl rustix::path::Arg + Copy,
    flags: OFlags,
    mode: Mode,
    extra: ResolveFlags,
) -> rustix::io::Result<File> {
    retry(|| {
        fs::openat2(
            dir,
            name,
            flags | OFlags::CLOEXEC,
            mode,
            WALK | ResolveFlags::NO_SYMLINKS | extra,
        )
    })
    .map(File::from)
}

#[must_use = "use the pinned descriptor or propagate the lookup error"]
pub(super) fn entry(path: &Path, flags: OFlags) -> io::Result<File> {
    VolumeEntry::new(path)?.open(flags)
}

// Re-resolve the complete relative path on the same volume entry. Pinning
// just the last directory would hide a rename of one of its ancestors.
pub(super) struct VolumeEntry {
    root: File,
    relative: PathBuf,
}
impl VolumeEntry {
    pub(super) fn new(path: &Path) -> io::Result<Self> {
        if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let root = File::from(fs::open("/", DIR, Mode::empty())?);
        let rel = path.strip_prefix("/").map_err(|_| io::ErrorKind::InvalidInput)?;
        let relative = if rel.as_os_str().is_empty() { PathBuf::from(".") } else { rel.to_owned() };
        Ok(Self { root, relative })
    }
    #[must_use = "check the confined open result before using an archive"]
    pub(super) fn open(&self, flags: OFlags) -> io::Result<File> {
        let flags = if flags.contains(OFlags::PATH) { flags } else { flags | OFlags::NONBLOCK };
        Ok(confined(
            &self.root,
            self.relative.as_path(),
            flags,
            Mode::empty(),
            ResolveFlags::empty(),
        )?)
    }
}

pub(super) fn link_anonymous(file: &File, parent: &File, leaf: &[u8]) -> crate::Result<()> {
    if leaf.is_empty() || leaf.contains(&b'/') || matches!(leaf, b"." | b"..") {
        return crate::invalid("invalid publication leaf");
    }
    hics_fm_vfs::resolution::link_anonymous(file, parent, leaf).map_err(|error| {
        // Preserve the typed syscall cause carried by indexed member failures.
        match rustix::io::Errno::from_io_error(&error) {
            Some(errno) => crate::Error::System(errno),
            None => error.into(),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Seek, Write},
        os::unix::fs::symlink,
    };

    #[test]
    fn decoder_pin_survives_replacement_without_sharing_access() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("source");
        let mut writer = File::create_new(&path)?;
        writer.write_all(b"archive")?;
        std::fs::remove_file(&path)?;
        std::fs::write(&path, b"other")?;
        let mut first = read_pin(&writer)?;
        let mut second = read_pin(&writer)?;
        let mut bytes = Vec::new();
        first.read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"archive", "decoder observed the replacement");
        assert_eq!(writer.stream_position()?, 7, "decoder moved writer cursor");
        assert_eq!(second.stream_position()?, 0, "decoder cursors are shared");
        assert_eq!(
            second.write(b"x").err().and_then(|e| e.raw_os_error()),
            Some(libc::EBADF),
            "decoder gained write access"
        );
        let dir = File::open(temp.path())?;
        assert!(read_pin(&dir).is_err(), "directory accepted as decoder input");
        Ok(())
    }

    #[test]
    fn archive_entry_and_publication_are_confined() -> crate::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let base = root.join("base");
        std::fs::create_dir(&base)?;
        let outside = root.join("outside");
        std::fs::write(&outside, b"other")?;
        symlink(&outside, base.join("link"))?;
        symlink(&base, root.join("alias"))?;
        std::fs::write(base.join("item"), b"archive")?;
        for path in [base.join("link"), base.join("../outside"), root.join("alias/item")] {
            assert!(entry(&path, OFlags::RDONLY).is_err(), "followed {path:?}");
        }
        let parent = entry(&base, OFlags::PATH | OFlags::DIRECTORY)?;
        let file = entry(&base.join("item"), OFlags::RDONLY)?;
        assert!(link_anonymous(&file, &parent, b"../escaped").is_err(), "linked above root");
        assert!(link_anonymous(&file, &parent, b"link").is_err(), "replaced existing symlink");
        assert_eq!(std::fs::read(base.join("link"))?, b"other", "changed external file");
        assert_eq!(
            std::fs::symlink_metadata(root.join("escaped")).err().map(|e| e.kind()),
            Some(io::ErrorKind::NotFound),
            "escaped publication"
        );
        Ok(())
    }
}
