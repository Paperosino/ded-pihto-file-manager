//! Publish a complete copy while preserving the original under the staging name.
mod stage;
use super::{OpContext, Step, Uri, VfsError};
use hics_fm_vfs::{Follow, LocalIdentity, StatSync, StatxLike, exchange::Version};
use stage::{Phase, Snapshot};
use std::{fs::File, io, os::fd::AsRawFd};

pub(super) struct Pair {
    pub staged: LocalIdentity,
    pub original: LocalIdentity,
    pub parent: LocalIdentity,
}

fn stat(dir: &File, name: &[u8]) -> io::Result<StatxLike> {
    crate::sys::stat_at(dir.as_raw_fd(), name, Follow::NoFollow, StatSync::Refresh)
}

fn matches(entry: &StatxLike, expected: LocalIdentity) -> bool {
    entry.local_identity.is_some_and(|id| expected.matches_observation(id))
}

impl Pair {
    pub(super) fn publish(
        self,
        from: &Uri,
        to: &Uri,
        cx: &OpContext,
        mut observe: impl FnMut(Step),
        authorize: impl FnOnce() -> Result<(), VfsError>,
    ) -> Result<bool, VfsError> {
        let (path, staged) = crate::namespace::split(from)?;
        let (dest, original) = crate::namespace::split(to)?;
        if path != dest || staged == original {
            return Err(VfsError::InvalidInput("exchange requires distinct siblings".into()));
        }
        let Some(dir) = crate::namespace::local_entry(path, libc::O_PATH | libc::O_DIRECTORY)
            .map_err(|e| VfsError::from_io(e, to))?
            .filter(|f| !crate::mounted_read::remote(f))
        else {
            return Err(VfsError::Unsupported { op: "local exchange", scheme: "file" });
        };
        let parent = stat(&dir, b"").map_err(|e| VfsError::from_io(e, to))?;
        let parent_uri =
            Uri::from_absolute_bytes(path).map_err(|e| VfsError::InvalidInput(e.to_string()))?;
        for guard in [&cx.destination_guard, &cx.rename_source_guard].into_iter().flatten() {
            if guard.0 != parent_uri || !matches(&parent, guard.1) {
                return Err(VfsError::DestinationChanged { uri: to.clone() });
            }
        }
        if !matches(&parent, self.parent) {
            return Err(VfsError::DestinationChanged { uri: to.clone() });
        }
        let sync = crate::namespace::opened(&dir, c".", libc::O_RDONLY | libc::O_DIRECTORY, 0)
            .map_err(|e| VfsError::from_io(e, to))?;
        let pin = |name: &std::ffi::CStr, uri: &Uri| {
            crate::name_policy::check(&dir, name.to_bytes(), uri)?;
            let fd = crate::namespace::opened(&dir, name, libc::O_PATH | libc::O_NOFOLLOW, 0)
                .map_err(|e| VfsError::from_io(e, uri))?;
            let entry = stat(&fd, b"").map_err(|e| VfsError::from_io(e, uri))?;
            crate::sys::removal::preflight(entry.attributes, entry.attributes_mask, uri)?;
            Ok::<_, VfsError>((fd, entry))
        };
        let (staged_pin, new) = pin(&staged, from)?;
        let (_original_pin, old) = pin(&original, to)?;
        if !matches(&new, self.staged) {
            return Err(VfsError::SourceChanged { uri: from.clone() });
        }
        if !matches(&old, self.original) || old.local_identity == new.local_identity {
            return Err(VfsError::DestinationChanged { uri: to.clone() });
        }
        let source_changed = || VfsError::SourceChanged { uri: from.clone() };
        let target_changed = || VfsError::DestinationChanged { uri: to.clone() };
        let staged_version = Version::capture(&new).ok_or_else(source_changed)?;
        let original_version = Version::capture(&old).ok_or_else(target_changed)?;
        if cx.exchange_guard.as_ref().is_some_and(|guard| guard.original != original_version) {
            return Err(target_changed());
        }
        let expected = Snapshot::read(&staged_pin, from, cx, Phase::Prepare)?;
        observe(Step::Pinned);
        authorize()?;
        cx.check()?;
        if Snapshot::read(&staged_pin, from, cx, Phase::Verify)? != expected {
            return Err(source_changed());
        }
        let current = stat(&dir, staged.as_bytes()).map_err(|e| VfsError::from_io(e, from))?;
        if Version::capture(&current) != Some(staged_version) {
            return Err(source_changed());
        }
        let current = stat(&dir, original.as_bytes()).map_err(|e| VfsError::from_io(e, to))?;
        if Version::capture(&current) != Some(original_version) {
            return Err(target_changed());
        }
        // Linux has no inode-conditional exchange. Retain both names even if an
        // external writer wins the final race. Do not retry or auto-reverse it.
        observe(Step::NameChecked);
        cx.check()?;
        let fd = dir.as_raw_fd();
        if crate::linux::rename(fd, &staged, fd, &original, libc::RENAME_EXCHANGE) != 0 {
            let error = io::Error::last_os_error();
            if matches!(error.raw_os_error(), Some(libc::ENOSYS | libc::EOPNOTSUPP | libc::EINVAL))
            {
                return Err(VfsError::Unsupported { op: "atomic exchange", scheme: "file" });
            }
            return Err(VfsError::from_io(error, to));
        }
        observe(Step::Committed);
        let confirm = || -> io::Result<()> {
            sync.sync_all()?;
            let published =
                Snapshot::read(&staged_pin, to, cx, Phase::Confirm).map_err(io::Error::other)?;
            if !expected.same_after_exchange(published)
                || stat(&dir, staged.as_bytes())?.local_identity != old.local_identity
                || stat(&dir, original.as_bytes())?.local_identity != new.local_identity
            {
                return Err(io::Error::other("exchanged objects changed during publication"));
            }
            Ok(())
        };
        confirm().map_err(|source| VfsError::Published { uri: to.clone(), source })?;
        Ok(true)
    }
}
