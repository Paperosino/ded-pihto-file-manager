//! Descriptor-relative navigation across ordinary symlinks. An EXDEV from
//! BENEATH is not permission to repeat the lookup with a weaker mask.
use super::ProcPin;
use crate::listing_volume::pinned_mount_id;
use rustix::{
    fs::{Mode, OFlags, ResolveFlags, openat2, readlinkat},
    io::Errno,
};
use std::{
    fs::File,
    io,
    os::{
        fd::OwnedFd,
        unix::{ffi::OsStrExt, fs::MetadataExt},
    },
    path::PathBuf,
};

fn errno(error: io::Error) -> Errno {
    Errno::from_io_error(&error).unwrap_or(Errno::IO)
}

fn root() -> rustix::io::Result<File> {
    super::entry(b"/", libc::O_DIRECTORY | libc::O_PATH).map_err(errno)
}

fn location(dir: &File) -> rustix::io::Result<(u64, u64, u64)> {
    let stat = dir.metadata().map_err(errno)?;
    Ok((stat.dev(), stat.ino(), pinned_mount_id(dir).map_err(errno)?))
}

// Do not open ".." outside a BENEATH boundary. Descend from the process
// root without following any redirect and check that the resulting parent
// still contains our actual directory, including its mount, before use.
pub(super) fn ascend(dir: &File, mask: ResolveFlags) -> rustix::io::Result<File> {
    let pin = ProcPin::new(dir).map_err(errno)?;
    let path = pin.path().map_err(errno)?;
    let mut relative = path.strip_prefix("/").map_err(|_| Errno::STALE)?.to_owned();
    let upper = ascend_from(&root()?, dir, &mut relative, mask)?;
    if pin.path().map_err(errno)? != path {
        return Err(Errno::STALE);
    }
    Ok(upper)
}

/// Rewalk from a known anchor instead of requesting a procfs name. Keep
/// only the raw breadcrumb bytes, not a descriptor per path component.
fn ascend_from(
    anchor: &File,
    dir: &File,
    relative: &mut PathBuf,
    mask: ResolveFlags,
) -> rustix::io::Result<File> {
    let expected = location(dir)?;
    if relative.as_os_str().is_empty() {
        if location(anchor)? != expected {
            return Err(Errno::STALE);
        }
        return anchor.try_clone().map_err(errno);
    }
    let parent = relative.parent().ok_or(Errno::STALE)?;
    let leaf = relative.file_name().ok_or(Errno::STALE)?;
    let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let strict = ResolveFlags::BENEATH | ResolveFlags::NO_MAGICLINKS | ResolveFlags::NO_SYMLINKS;
    let upper = if parent.as_os_str().is_empty() {
        anchor.try_clone().map_err(errno)?
    } else {
        File::from(openat2(anchor, parent, flags, Mode::empty(), strict)?)
    };
    if mask.contains(ResolveFlags::NO_XDEV) && pinned_mount_id(&upper).map_err(errno)? != expected.2
    {
        return Err(Errno::XDEV);
    }
    let check = File::from(openat2(&upper, leaf, flags, Mode::empty(), strict | mask)?);
    if location(&check)? != expected {
        return Err(Errno::STALE);
    }
    relative.pop();
    Ok(upper)
}

fn step_up(
    anchor: Option<&File>,
    dir: &File,
    relative: &mut PathBuf,
    mask: ResolveFlags,
) -> rustix::io::Result<File> {
    match anchor {
        Some(root) => ascend_from(root, dir, relative, mask),
        None => ascend(dir, mask),
    }
}

/// This path is only reached for regular browsing, never anchored scans.
/// Pin each symlink before reading its literal bytes. Do not interpret
/// procfs magic-link text as a pathname. Preserve raw names and trailing
/// slash directory checks, with bounded symlink depth and path expansion.
pub(super) fn redirect(
    parent: &File,
    name: &[u8],
    mask: ResolveFlags,
) -> rustix::io::Result<OwnedFd> {
    walk(parent, name, mask, None)
}

/// Resolve an absolute entry whose fast lookup crossed a symlink boundary.
/// Keep the requested access and creation flags private to the terminal open.
/// This route is never used for anchored directory operations.
pub(super) fn enter(
    root: &File,
    path: &[u8],
    flags: OFlags,
    mode: Mode,
    mask: ResolveFlags,
) -> rustix::io::Result<OwnedFd> {
    walk(root, path, mask, Some((flags, mode)))
}

fn walk(
    parent: &File,
    name: &[u8],
    mask: ResolveFlags,
    terminal: Option<(OFlags, Mode)>,
) -> rustix::io::Result<OwnedFd> {
    let mut dir = parent.try_clone().map_err(errno)?;
    let mut relative = PathBuf::new();
    let mut anchor = terminal.map(|_| parent.try_clone().map_err(errno)).transpose()?;
    let mut remaining = name.to_vec();
    let mut links = 0;
    loop {
        let (part, suffix) = remaining
            .split_at(remaining.iter().position(|&b| b == b'/').unwrap_or(remaining.len()));
        let leaf = if part.is_empty() { b".".as_slice() } else { part };
        if let Some((flags, mode)) = terminal.filter(|_| suffix.is_empty()) {
            let strict = mask | ResolveFlags::NO_SYMLINKS;
            if part == b".." {
                return openat2(
                    step_up(anchor.as_ref(), &dir, &mut relative, mask)?,
                    c".",
                    flags,
                    mode,
                    strict,
                );
            }
            // Let the kernel enforce CREATE|EXCL and NOFOLLOW before trying
            // to expand a link. Never run a side effect through a new link.
            match openat2(&dir, leaf, flags, mode, strict) {
                Err(Errno::LOOP) if !flags.contains(OFlags::NOFOLLOW) => {},
                result => return result,
            }
        }
        let next = if part == b".." {
            step_up(anchor.as_ref(), &dir, &mut relative, mask)?
        } else {
            File::from(openat2(
                &dir,
                leaf,
                OFlags::PATH | OFlags::CLOEXEC | OFlags::NOFOLLOW,
                Mode::empty(),
                mask,
            )?)
        };
        let stat = next.metadata().map_err(errno)?;
        if stat.is_symlink() {
            if links >= 40 || rustix::fs::fstatfs(&next)?.f_type == libc::PROC_SUPER_MAGIC {
                return Err(Errno::LOOP);
            }
            links += 1;
            let mut target = readlinkat(&next, c"", Vec::new())?.into_bytes();
            if target.is_empty() {
                return Err(Errno::NOENT);
            }
            if target.len().saturating_add(suffix.len()) >= 4096 {
                return Err(Errno::NAMETOOLONG);
            }
            if target.starts_with(b"/") {
                if anchor.is_none() {
                    anchor = Some(root()?);
                }
                relative.clear();
                dir = anchor.as_ref().ok_or(Errno::STALE)?.try_clone().map_err(errno)?;
            }
            target.extend_from_slice(suffix);
            remaining = target;
        } else if let Some(tail) = suffix.strip_prefix(b"/") {
            if !stat.is_dir() {
                return Err(Errno::NOTDIR);
            }
            if anchor.is_some() && !matches!(leaf, b"." | b"..") {
                relative.push(std::ffi::OsStr::from_bytes(leaf));
                if relative.as_os_str().as_bytes().len() >= 4096 {
                    return Err(Errno::NAMETOOLONG);
                }
            }
            dir = next;
            remaining = tail.to_vec();
        } else {
            // The final link disappeared between ELOOP and the metadata
            // probe. A caller requesting data must never receive O_PATH.
            if terminal.is_some() {
                return Err(Errno::STALE);
            }
            return Ok(next.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn rooted_ascent_clamps_links_and_rejects_replaced_leaf() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = File::open(temp.path())?;
        let child = temp.path().join("child");
        fs::create_dir(&child)?;
        let pinned = File::open(&child)?;
        fs::write(temp.path().join("result"), b"inside")?;
        symlink("/child/./../../result", child.join("link"))?;
        let mask = ResolveFlags::BENEATH | ResolveFlags::NO_MAGICLINKS;
        let fd =
            enter(&root, b"child/link", OFlags::RDONLY | OFlags::CLOEXEC, Mode::empty(), mask)?;
        assert_eq!(std::io::read_to_string(File::from(fd))?, "inside");
        fs::rename(&child, temp.path().join("moved"))?;
        fs::create_dir(&child)?;
        let mut relative = PathBuf::from("child");
        let result = ascend_from(&root, &pinned, &mut relative, mask);
        assert!(matches!(result, Err(Errno::STALE)), "accepted a replaced directory: {result:?}");
        Ok(())
    }
}
