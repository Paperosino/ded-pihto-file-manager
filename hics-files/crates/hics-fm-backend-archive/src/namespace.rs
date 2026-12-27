//! Descriptor-relative archive I/O. Only the volume entry and the kernel's
//! descriptor directory are allowed to start outside a caller-owned dirfd.
use rustix::fs::{self, AtFlags, Mode, OFlags, ResolveFlags};
use std::{
    fs::File,
    io,
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    path::{Component, Path},
};

pub(super) fn retry<T>(mut call: impl FnMut() -> rustix::io::Result<T>) -> rustix::io::Result<T> {
    for _ in 0..3 {
        match call() {
            Err(rustix::io::Errno::AGAIN) => continue,
            other => return other,
        }
    }
    call()
}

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
    if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let root = File::from(fs::open("/", DIR, Mode::empty())?);
    let rel = path.strip_prefix("/").map_err(|_| io::ErrorKind::InvalidInput)?;
    let rel = if rel.as_os_str().is_empty() { Path::new(".") } else { rel };
    let flags = if flags.contains(OFlags::PATH) { flags } else { flags | OFlags::NONBLOCK };
    Ok(confined(&root, rel, flags, Mode::empty(), ResolveFlags::empty())?)
}

// Resolve the ordinary "self" symlink inside a verified procfs. NO_XDEV
// also excludes bind mounts over this process's fd directory.
fn descriptors() -> io::Result<File> {
    let proc = File::from(fs::open("/proc", DIR | OFlags::NOFOLLOW, Mode::empty())?);
    if fs::fstatfs(&proc)?.f_type != libc::PROC_SUPER_MAGIC {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(File::from(retry(|| {
        fs::openat2(&proc, c"self/fd", DIR, Mode::empty(), WALK | ResolveFlags::NO_XDEV)
    })?))
}

// dup shares the original seek position and write access. Only the final
// kernel-generated decimal component may traverse a magic link. Keep the
// source borrowed across that lookup and compare identity before handoff.
#[must_use = "check the decoder input before starting a subprocess"]
pub(super) fn read_pin(file: &File) -> io::Result<File> {
    let before = file.metadata()?;
    if !before.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let dir = descriptors()?;
    let name = file.as_raw_fd().to_string();
    let input = File::from(retry(|| {
        fs::openat2(
            &dir,
            name.as_str(),
            OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK,
            Mode::empty(),
            ResolveFlags::empty(),
        )
    })?);
    let after = input.metadata()?;
    if !after.is_file() || (before.dev(), before.ino()) != (after.dev(), after.ino()) {
        return Err(io::Error::from_raw_os_error(libc::ESTALE));
    }
    Ok(input)
}

pub(super) fn link_anonymous(file: &File, parent: &File, leaf: &[u8]) -> crate::Result<()> {
    if leaf.is_empty() || leaf.contains(&b'/') || matches!(leaf, b"." | b"..") {
        return crate::invalid("invalid publication leaf");
    }
    match fs::linkat(file, c"", parent, leaf, AtFlags::EMPTY_PATH) {
        Ok(()) => return Ok(()),
        // Some kernels require CAP_DAC_READ_SEARCH for AT_EMPTY_PATH.
        Err(rustix::io::Errno::NOENT | rustix::io::Errno::PERM | rustix::io::Errno::INVAL) => {},
        Err(error) => return Err(error.into()),
    }
    let dir = descriptors()?;
    let name = file.as_raw_fd().to_string();
    fs::linkat(&dir, name.as_str(), parent, leaf, AtFlags::SYMLINK_FOLLOW)?;
    Ok(())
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
