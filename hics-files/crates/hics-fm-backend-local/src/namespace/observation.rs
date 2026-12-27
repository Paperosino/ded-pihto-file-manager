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
    os::{fd::OwnedFd, unix::fs::MetadataExt},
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
    let root = root()?;
    let expected = location(dir)?;
    if path == std::path::Path::new("/") {
        return if location(&root)? == expected { Ok(root) } else { Err(Errno::STALE) };
    }
    let parent = path.parent().ok_or(Errno::STALE)?.strip_prefix("/").map_err(|_| Errno::STALE)?;
    let leaf = path.file_name().ok_or(Errno::STALE)?;
    let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let strict = ResolveFlags::BENEATH | ResolveFlags::NO_MAGICLINKS | ResolveFlags::NO_SYMLINKS;
    let upper = if parent.as_os_str().is_empty() {
        root
    } else {
        File::from(openat2(&root, parent, flags, Mode::empty(), strict)?)
    };
    if mask.contains(ResolveFlags::NO_XDEV) && pinned_mount_id(&upper).map_err(errno)? != expected.2
    {
        return Err(Errno::XDEV);
    }
    let check = File::from(openat2(&upper, leaf, flags, Mode::empty(), strict | mask)?);
    if location(&check)? != expected || pin.path().map_err(errno)? != path {
        return Err(Errno::STALE);
    }
    Ok(upper)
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
    let mut remaining = name.to_vec();
    let mut links = 0;
    loop {
        let (part, suffix) = remaining
            .split_at(remaining.iter().position(|&b| b == b'/').unwrap_or(remaining.len()));
        let leaf = if part.is_empty() { b".".as_slice() } else { part };
        if let Some((flags, mode)) = terminal.filter(|_| suffix.is_empty()) {
            let strict = mask | ResolveFlags::NO_SYMLINKS;
            if part == b".." {
                return openat2(ascend(&dir, mask)?, c".", flags, mode, strict);
            }
            // Let the kernel enforce CREATE|EXCL and NOFOLLOW before trying
            // to expand a link. Never run a side effect through a new link.
            match openat2(&dir, leaf, flags, mode, strict) {
                Err(Errno::LOOP) if !flags.contains(OFlags::NOFOLLOW) => {},
                result => return result,
            }
        }
        let next = if part == b".." {
            ascend(&dir, mask)?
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
                dir = if terminal.is_some() { parent.try_clone().map_err(errno)? } else { root()? };
            }
            target.extend_from_slice(suffix);
            remaining = target;
        } else if let Some(tail) = suffix.strip_prefix(b"/") {
            if !stat.is_dir() {
                return Err(Errno::NOTDIR);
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
