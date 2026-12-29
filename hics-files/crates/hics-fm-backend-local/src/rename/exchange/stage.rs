//! Bounded, no-follow traversal of the prepared object. Never recurse on the call stack.
use super::{File, OpContext, Uri, VfsError, stat};
use hics_fm_vfs::{EntryKind, exchange::Version};
use rustix::fs::{Dir, Mode, OFlags, ResolveFlags};
use std::{collections::BTreeMap, io::Read};

#[derive(PartialEq, Eq)]
struct Entry {
    version: Version,
    digest: Option<[u8; 32]>,
}

#[derive(PartialEq, Eq)]
pub(super) struct Snapshot(BTreeMap<Vec<u8>, Entry>);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Phase {
    Prepare,
    Verify,
    Confirm,
}

const STRICT: ResolveFlags = ResolveFlags::NO_XDEV.union(ResolveFlags::NO_SYMLINKS);

fn changed(uri: &Uri) -> VfsError {
    VfsError::SourceChanged { uri: uri.clone() }
}

fn version(pin: &File, uri: &Uri) -> Result<Version, VfsError> {
    let entry = stat(pin, b"").map_err(|e| VfsError::from_io(e, uri))?;
    Version::capture(&entry).ok_or_else(|| changed(uri))
}

// Timestamps can coincide even after an equal-length rewrite. Compare bytes
// using a streaming digest, never allocating the advertised size of a file.
fn digest(
    pin: &File,
    before: Version,
    uri: &Uri,
    cx: &OpContext,
    staged: bool,
    buffer: &mut [u8],
) -> Result<[u8; 32], VfsError> {
    use gio::glib::{Checksum, ChecksumType};
    let fail = |e| VfsError::from_io(e, uri);
    let mut file = crate::namespace::reopen_pin(pin, false).map_err(fail)?;
    if staged {
        let flags = rustix::fs::fcntl_getfl(&file).map_err(|e| fail(e.into()))?;
        rustix::fs::fcntl_setfl(&file, flags | OFlags::NOATIME).map_err(|e| fail(e.into()))?;
    }
    let mut sum = Checksum::new(ChecksumType::Sha256).ok_or_else(|| changed(uri))?;
    let mut remaining = before.size;
    while remaining != 0 {
        cx.check()?;
        let n = file.read(buffer).map_err(fail)?;
        if n == 0 {
            return Err(changed(uri));
        }
        remaining = remaining.checked_sub(n as u64).ok_or_else(|| changed(uri))?;
        sum.update(buffer.get(..n).ok_or_else(|| changed(uri))?);
    }
    if version(pin, uri)? != before {
        return Err(changed(uri));
    }
    sum.digest().try_into().map_err(|_| changed(uri))
}

fn source_digest(
    uri: &Uri,
    identity: hics_fm_vfs::LocalIdentity,
    size: u64,
    cx: &OpContext,
    buffer: &mut [u8],
) -> Result<[u8; 32], VfsError> {
    if !uri.is_local() || crate::mounted_read::isolate(std::slice::from_ref(uri)) {
        return Err(changed(uri));
    }
    let pin = if cx.portal_sources.is_some() {
        crate::prepare::pin_copy_source(uri, cx)?
    } else {
        crate::namespace::local_entry(uri.local_bytes(), libc::O_PATH | libc::O_NOFOLLOW)
            .map_err(|e| VfsError::from_io(e, uri))?
            .ok_or_else(|| changed(uri))?
    };
    if crate::mounted_read::remote(&pin) {
        return Err(changed(uri));
    }
    let current = version(&pin, uri)?;
    if current.kind != EntryKind::File
        || !identity.matches_observation(current.identity)
        || current.size != size
    {
        return Err(changed(uri));
    }
    digest(&pin, current, uri, cx, false, buffer)
}

impl Snapshot {
    pub(super) fn same_after_exchange(&self, mut published: Self) -> bool {
        // Exchanging the root itself changes its ctime. No child was renamed.
        let key = b"".as_slice();
        if let (Some(before), Some(after)) = (self.0.get(key), published.0.get_mut(key)) {
            after.version.changed = before.version.changed;
        }
        self == &published
    }

    pub(super) fn read(
        root: &File,
        uri: &Uri,
        cx: &OpContext,
        phase: Phase,
    ) -> Result<Self, VfsError> {
        let guard = cx.exchange_guard.as_deref().filter(|_| phase != Phase::Confirm);
        let mut entries = BTreeMap::new();
        let mut buffer = vec![0; 128 * 1024];
        let mut pending = vec![Vec::<u8>::new()];
        let mut budget = 32 * 1024 * 1024usize;
        let mut slots = 99_999usize;
        let fail = |e: rustix::io::Errno| VfsError::from_io(e.into(), uri);
        while let Some(path) = pending.pop() {
            cx.check()?;
            let child;
            let pin = if path.is_empty() {
                root
            } else {
                child = File::from(
                    crate::namespace::confined(
                        root,
                        path.as_slice(),
                        OFlags::PATH | OFlags::NOFOLLOW,
                        Mode::empty(),
                        STRICT,
                    )
                    .map_err(fail)?,
                );
                &child
            };
            let current = version(pin, uri)?;
            let prepared = if let Some(guard) = guard {
                let item = guard.staged.get(&path).ok_or_else(|| changed(uri))?;
                if item.version != current {
                    return Err(changed(uri));
                }
                Some(item)
            } else {
                None
            };
            let digest = match current.kind {
                EntryKind::Directory => {
                    let dir = crate::namespace::confined(
                        pin,
                        c".",
                        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOATIME,
                        Mode::empty(),
                        STRICT,
                    )
                    .map_err(fail)?;
                    let mut children = Dir::new(dir).map_err(fail)?;
                    while let Some(entry) = children.read() {
                        cx.check()?;
                        let entry = entry.map_err(fail)?;
                        let name = entry.file_name().to_bytes();
                        if name == b"." || name == b".." {
                            continue;
                        }
                        slots = slots.checked_sub(1).ok_or_else(|| changed(uri))?;
                        budget = budget
                            .checked_sub(path.len() + 1 + name.len())
                            .ok_or_else(|| changed(uri))?;
                        let mut next = path.clone();
                        if !next.is_empty() {
                            next.push(b'/');
                        }
                        next.extend_from_slice(name);
                        pending.push(next);
                    }
                    if version(pin, uri)? != current {
                        return Err(changed(uri));
                    }
                    None
                },
                EntryKind::File => {
                    // For a completed Qt copy the expected bytes come from the
                    // selected source, not a possibly edited staging pathname.
                    let value = if let Some(item) = prepared.filter(|_| phase == Phase::Prepare) {
                        let (source, id) = item.source.as_ref().ok_or_else(|| changed(uri))?;
                        source_digest(source, *id, current.size, cx, &mut buffer)?
                    } else {
                        digest(pin, current, uri, cx, true, &mut buffer)?
                    };
                    Some(value)
                },
                EntryKind::Symlink if !path.is_empty() => None,
                _ => return Err(changed(uri)),
            };
            if entries.insert(path, Entry { version: current, digest }).is_some() {
                return Err(changed(uri));
            }
        }
        if guard.is_some_and(|g| entries.len() != g.staged.len()) {
            return Err(changed(uri));
        }
        Ok(Self(entries))
    }
}
