//! Descriptor-anchored permission changes (REQ-META-005, REQ-META-046/047/048).
//!
//! A permission change is a mutation, so it follows the rules of every other mutation in
//! this backend: it runs on the blocking pool under the caller's cancellation, and it acts
//! on an **already open descriptor** through `fchmod(2)` rather than on a path name. A path
//! would be re-resolved by the kernel at the moment of the call, so a rename that happened
//! while the dialog was open could make the change land on whatever now has that name.
//!
//! Two refusals are deliberate and happen before the syscall, because the kernel would
//! either accept the wrong thing or report only a bare errno:
//!
//! * a symbolic link has no permissions of its own on Linux (`chmod` follows the link and
//!   changes the *target*), so the request is refused and the dialog says why
//!   (REQ-META-047);
//! * special-mode files (FIFOs, sockets, device nodes) are not mode-editable here: the
//!   dialog does not offer a bit grid for them.
//!
//! Everything else that can go wrong is the kernel's answer, classified into a
//! [`PermissionFailure`] so the interface can name the cause instead of a generic "error"
//! (REQ-META-048).

use crate::mounted_read::access::{self, Target};
use hics_fm_core::Uri;
use hics_fm_vfs::{Follow, OpContext, PermissionChange, StatSync, VfsError};
use std::{
    future::Future,
    io,
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    pin::Pin,
};

/// The permission bits a person can set from the dialog: the nine `rwx` bits.
pub(crate) const NORMAL_BITS: u32 = 0o777;

/// `S_ISUID`, `S_ISGID`, `S_ISVTX`. Shown, and changed only by an explicit request.
pub(crate) const SPECIAL_BITS: u32 = 0o7000;

/// Why a permission change did not happen.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PermissionFailure {
    /// The entry is a symbolic link; its permissions are not changeable (REQ-META-047).
    Symlink,
    /// A FIFO, socket, device node or other special entry: not handled here.
    Unsupported,
    /// `EPERM` while the caller is not the owner of the file.
    NotOwner,
    /// `EPERM` although the caller *is* the owner: the filesystem or an LSM refuses.
    Refused,
    /// `EACCES` on the path.
    NoAccess,
    /// `EROFS`: the volume is read-only.
    ReadOnly,
    /// The directory entry was replaced between opening and changing.
    Changed,
    /// Any other kernel error. The errno is kept rather than a message: display text is
    /// chosen by the interface, not by the backend.
    Other(i32),
}

impl PermissionFailure {
    /// Classify an `fchmod` failure. `owner` is whether the caller owns the file, which is
    /// what separates "you are not the owner" from "this filesystem will not do it".
    fn from_io(error: io::Error, owner: bool) -> Self {
        match error.raw_os_error() {
            Some(libc::EPERM) if owner => Self::Refused,
            Some(libc::EPERM) => Self::NotOwner,
            Some(libc::EACCES) => Self::NoAccess,
            Some(libc::EROFS) => Self::ReadOnly,
            Some(libc::ELOOP) => Self::Symlink,
            // A descriptor that has outlived its name describes no entry any more.
            Some(libc::ENOENT | libc::ESTALE) => Self::Changed,
            Some(errno) => Self::Other(errno),
            None => Self::Other(libc::EIO),
        }
    }

    /// The backend error the interface maps to a sentence.
    fn into_vfs_error(self, uri: &Uri) -> VfsError {
        match self {
            Self::NotOwner => VfsError::PermissionDenied { uri: uri.clone() },
            Self::ReadOnly => VfsError::from_io(io::Error::from_raw_os_error(libc::EROFS), uri),
            Self::Changed => VfsError::SourceChanged { uri: uri.clone() },
            Self::Symlink | Self::Unsupported => {
                VfsError::Unsupported { op: "chmod", scheme: "file" }
            },
            other => {
                let errno = match other {
                    Self::NoAccess => libc::EACCES,
                    Self::Other(code) => code,
                    _ => libc::EPERM,
                };
                VfsError::Io { source: io::Error::from_raw_os_error(errno), uri: Some(uri.clone()) }
            },
        }
    }
}

/// Change the permissions of the entry at `uri` through a held descriptor.
pub(crate) fn set_mode(
    uri: Uri,
    mode: u32,
    keep_special_bits: bool,
    context: OpContext,
) -> Pin<Box<dyn Future<Output = Result<PermissionChange, VfsError>> + Send + Sync>> {
    hics_fm_vfs::boxed_request(async move {
        access::mode(uri, None, mode, keep_special_bits, context).await.map(|v| v.0)
    })
}

/// Apply a change only to the selection inspected by the properties dialog.
/// Refresh the access mask from the same descriptor even if its name was replaced.
pub async fn set_selected_mode(
    uri: Uri,
    expected: hics_fm_vfs::LocalIdentity,
    mode: u32,
    keep_special_bits: bool,
    context: OpContext,
) -> Result<(PermissionChange, Option<hics_fm_vfs::AclSnapshot>), VfsError> {
    set_guarded_mode(uri, expected, None, mode, keep_special_bits, context).await
}
pub(crate) async fn set_guarded_mode(
    uri: Uri,
    expected: hics_fm_vfs::LocalIdentity,
    previous: Option<u32>,
    mode: u32,
    keep_special_bits: bool,
    context: OpContext,
) -> Result<(PermissionChange, Option<hics_fm_vfs::AclSnapshot>), VfsError> {
    access::mode(uri, Some((expected, previous)), mode, keep_special_bits, context).await
}

pub(crate) fn path_error(e: io::Error, uri: &Uri) -> VfsError {
    PermissionFailure::from_io(e, true).into_vfs_error(uri)
}

#[cfg(test)]
fn change(
    uri: &Uri,
    mode: u32,
    keep_special_bits: bool,
    ctx: &OpContext,
) -> Result<PermissionChange, VfsError> {
    change_checked(uri, mode, keep_special_bits, None, || Ok(()), ctx).map(|(change, _)| change)
}

#[cfg(test)]
fn change_checked(
    uri: &Uri,
    mode: u32,
    keep_special_bits: bool,
    selected: Option<(hics_fm_vfs::LocalIdentity, Option<u32>)>,
    before_open: impl FnOnce() -> io::Result<()>,
    ctx: &OpContext,
) -> Result<(PermissionChange, std::fs::File), VfsError> {
    let path = Target::direct(uri).map_err(|e| path_error(e, uri))?;
    perform(uri, mode, keep_special_bits, selected, before_open, ctx, path)
}
pub(crate) fn perform(
    uri: &Uri,
    mode: u32,
    keep_special_bits: bool,
    selected: Option<(hics_fm_vfs::LocalIdentity, Option<u32>)>,
    before_open: impl FnOnce() -> io::Result<()>,
    ctx: &OpContext,
    path: Target,
) -> Result<(PermissionChange, std::fs::File), VfsError> {
    let failure = |failure: PermissionFailure| failure.into_vfs_error(uri);
    // Observe the entry itself — not its target — so a symbolic link is recognised as one
    // and a file whose name now points elsewhere is not edited by accident (REQ-META-047).
    let observed =
        path.observe().map_err(|error| failure(PermissionFailure::from_io(error, true)))?;
    if observed.kind == hics_fm_vfs::EntryKind::Symlink {
        return Err(failure(PermissionFailure::Symlink));
    }
    if !matches!(observed.kind, hics_fm_vfs::EntryKind::File | hics_fm_vfs::EntryKind::Directory) {
        return Err(failure(PermissionFailure::Unsupported));
    }
    if let Some((selected, _)) = selected {
        if !observed.local_identity.is_some_and(|id| selected.matches_observation(id)) {
            return Err(failure(PermissionFailure::Changed));
        }
    }
    crate::sys::removal::preflight(observed.attributes, observed.attributes_mask, uri)?;
    let current = observed.mode.ok_or_else(|| failure(PermissionFailure::Changed))?;
    // `fchown`-like privilege rules are the kernel's; this is only used to pick the right
    // `EPERM` sentence after the call fails.
    let owner = observed.uid.is_some_and(caller_owns);
    let target = (mode & NORMAL_BITS) | if keep_special_bits { current & SPECIAL_BITS } else { 0 };
    let expected = observed.local_identity.ok_or_else(|| failure(PermissionFailure::Changed))?;
    path.authorize()?;
    before_open().map_err(|error| failure(PermissionFailure::from_io(error, true)))?;
    let file = path
        .open_held(uri, expected)
        .map_err(|error| failure(PermissionFailure::from_io(error, true)))?;
    // The descriptor was opened after the observation; a rename in between would make the
    // two describe different objects, and the change would land on the new one.
    // Identity alone does not detect an intervening owner change or a
    // revoked setgid bit on the same inode. Never restore stale special bits.
    let held = crate::sys::stat_at(file.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
        .map_err(|error| failure(PermissionFailure::from_io(error, owner)))?;
    if !held.local_identity.is_some_and(|actual| expected.matches_observation(actual))
        || held.kind != observed.kind
        || held.uid.is_none()
        || held.uid != observed.uid
        || held.gid.is_none()
        || held.gid != observed.gid
        || held.mode != Some(current)
        || selected
            .is_some_and(|(_, previous)| previous.is_some_and(|bits| bits != (current & 0o7777)))
    {
        return Err(failure(PermissionFailure::Changed));
    }
    crate::sys::removal::preflight(held.attributes, held.attributes_mask, uri)?;
    // REQ-META-046: `fchmod` on the held descriptor, never `chmod(path)`. The descriptor
    // was opened with `O_NOFOLLOW`, so it cannot refer to a symbolic link whose target the
    // kernel would silently change instead.
    let bits = mode_t(target).ok_or_else(|| failure(PermissionFailure::Other(libc::EINVAL)))?;
    // SAFETY: live descriptor owned by `file`; `bits` is the raw permission word.
    ctx.check()?;
    if crate::linux::chmod(&file, bits) != 0 {
        return Err(failure(PermissionFailure::from_io(io::Error::last_os_error(), owner)));
    }
    // Read back from the same descriptor: the kernel may have dropped a bit (a set-gid on a
    // file whose group the caller is not in is cleared by the kernel), and the dialog must
    // show what is true rather than what was requested (`fstat` works on any descriptor).
    let after =
        file.metadata().map_err(|source| VfsError::Published { uri: uri.clone(), source })?;
    let applied = after.mode() & 0o7777;
    Ok((
        PermissionChange {
            requested: target & 0o7777,
            applied,
            special_bits_cleared: (target & SPECIAL_BITS) & !applied != 0,
        },
        file,
    ))
}

/// `mode_t` from the permission word, refusing a value the type cannot hold.
fn mode_t(mode: u32) -> Option<libc::mode_t> {
    libc::mode_t::try_from(mode).ok()
}

/// Whether the caller owns a file with `owner` as its uid. Root holds `CAP_FOWNER`, so it
/// may change permissions on anything; that is a fact about the caller, not about the file.
fn caller_owns(owner: u32) -> bool {
    // SAFETY: `geteuid` takes no arguments and cannot fail.
    let euid = crate::linux::effective_uid();
    euid == 0 || euid == owner
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::{fs::File, os::unix::fs::PermissionsExt};

    fn uri_of(path: &std::path::Path) -> Result<Uri, Box<dyn std::error::Error>> {
        Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes()).map_err(Into::into)
    }

    fn change_for(
        path: &std::path::Path,
        mode: u32,
        keep: bool,
    ) -> Result<PermissionChange, Box<dyn std::error::Error>> {
        Ok(change(&uri_of(path)?, mode, keep, &OpContext::new(hics_fm_core::DirGeneration(1)))?)
    }

    #[tokio::test]
    async fn stale_properties_selection_refuses_replacement()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("item");
        let original = File::create(&path)?;
        let selected = crate::linux::observed_identity(&original).ok_or("identity")?;
        std::fs::rename(&path, root.path().join("old"))?;
        let replacement = File::create(&path)?;
        replacement.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        let result = set_selected_mode(
            uri_of(&path)?,
            selected,
            0o644,
            false,
            OpContext::new(hics_fm_core::DirGeneration(1)),
        )
        .await;
        assert!(
            matches!(result, Err(VfsError::SourceChanged { .. })),
            "stale selection accepted: {result:?}"
        );
        assert_eq!(
            replacement.metadata()?.mode() & 0o777,
            0o600,
            "replacement must remain private"
        );
        Ok(())
    }

    #[test]
    fn revoked_setgid_is_not_reapplied_to_the_same_inode() -> Result<(), Box<dyn std::error::Error>>
    {
        let root = tempfile::tempdir()?;
        let path = root.path().join("selected");
        let file = File::create(&path)?;
        file.set_permissions(std::fs::Permissions::from_mode(0o2750))?;
        assert_eq!(file.metadata()?.mode() & 0o7777, 0o2750);
        let result = change_checked(
            &uri_of(&path)?,
            0o755,
            true,
            None,
            || file.set_permissions(std::fs::Permissions::from_mode(0o750)),
            &OpContext::new(hics_fm_core::DirGeneration(1)),
        );
        assert!(
            matches!(result, Err(VfsError::SourceChanged { .. })),
            "revoking setgid on the same inode must count as a source change"
        );
        assert_eq!(file.metadata()?.mode() & 0o7777, 0o750);
        Ok(())
    }

    #[test]
    fn replacement_before_open_keeps_both_modes() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("selected");
        let saved = root.path().join("saved");
        let other = root.path().join("replacement");
        for file in [&path, &other] {
            File::create(file)?.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
        let result = change_checked(
            &uri_of(&path)?,
            0o644,
            false,
            None,
            || {
                std::fs::rename(&path, &saved)?;
                std::fs::rename(&other, &path)
            },
            &OpContext::new(hics_fm_core::DirGeneration(1)),
        );
        assert!(
            matches!(result, Err(VfsError::SourceChanged { .. })),
            "changed selection must reject chmod: {result:?}"
        );
        for file in [path, saved] {
            assert_eq!(file.metadata()?.mode() & 0o777, 0o600, "unexpected chmod on {file:?}");
        }
        Ok(())
    }

    #[test]
    fn socket_swap_is_rejected_before_io_open() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("selected");
        let saved = root.path().join("saved");
        File::create(&path)?.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        let result = change_checked(
            &uri_of(&path)?,
            0o644,
            false,
            None,
            || {
                std::fs::rename(&path, &saved)?;
                let _listener = std::os::unix::net::UnixListener::bind(&path)?;
                Ok(())
            },
            &OpContext::new(hics_fm_core::DirGeneration(1)),
        );
        // An ordinary open of a socket would fail with ENXIO before the identity check.
        assert!(
            matches!(result, Err(VfsError::SourceChanged { .. })),
            "unexpected swap result: {result:?}"
        );
        assert_eq!(saved.metadata()?.mode() & 0o777, 0o600);
        Ok(())
    }

    /// The ordinary path: a regular file's nine bits change on disk.
    #[test]
    fn a_regular_file_changes_its_bits_on_disk() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let file = root.path().join("plain.txt");
        std::fs::write(&file, b"x")?;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644))?;
        let change = change_for(&file, 0o640, true)?;
        assert_eq!(change.applied, 0o640);
        assert!(!change.special_bits_cleared, "ordinary chmod reported clearing special bits");
        assert_eq!(std::fs::metadata(&file)?.permissions().mode() & 0o7777, 0o640);
        Ok(())
    }

    /// A change that keeps the special bits must not strip a set-gid nobody asked about.
    #[test]
    fn keeping_special_bits_preserves_setgid() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let file = root.path().join("shared.sh");
        std::fs::write(&file, b"#!/bin/sh\n")?;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o2755))?;
        let before = std::fs::metadata(&file)?.permissions().mode() & 0o7777;
        // A filesystem that refuses the bit for this user cannot be the oracle.
        if before & 0o2000 == 0 {
            return Ok(());
        }
        change_for(&file, 0o755, true)?;
        assert_eq!(std::fs::metadata(&file)?.permissions().mode() & 0o7777, 0o2755);
        Ok(())
    }

    /// Clearing the special bits is an explicit request, and it does clear them.
    #[test]
    fn dropping_special_bits_is_explicit() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let file = root.path().join("tool.sh");
        std::fs::write(&file, b"#!/bin/sh\n")?;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o4755))?;
        if std::fs::metadata(&file)?.permissions().mode() & 0o4000 == 0 {
            return Ok(());
        }
        change_for(&file, 0o755, false)?;
        assert_eq!(std::fs::metadata(&file)?.permissions().mode() & 0o7777, 0o755);
        Ok(())
    }

    /// A directory is editable too: the dialog shows a bit grid for folders.
    #[test]
    fn a_directory_changes_its_bits() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let folder = root.path().join("sub");
        std::fs::create_dir(&folder)?;
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755))?;
        assert_eq!(change_for(&folder, 0o750, true)?.applied, 0o750);
        assert_eq!(std::fs::metadata(&folder)?.permissions().mode() & 0o7777, 0o750);
        Ok(())
    }

    /// REQ-META-047: a link is refused and its **target** keeps its bits.
    #[test]
    fn a_symlink_is_refused_and_its_target_is_untouched() -> Result<(), Box<dyn std::error::Error>>
    {
        let root = tempfile::tempdir()?;
        let target = root.path().join("target.txt");
        std::fs::write(&target, b"x")?;
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o644))?;
        let link = root.path().join("link.txt");
        std::os::unix::fs::symlink(&target, &link)?;
        let refused = change_for(&link, 0o600, false);
        assert!(
            matches!(refused, Err(error) if matches!(error.downcast_ref::<VfsError>(), Some(VfsError::Unsupported { .. }))),
            "symlink chmod must return Unsupported"
        );
        assert_eq!(std::fs::metadata(&target)?.permissions().mode() & 0o7777, 0o644);
        Ok(())
    }

    /// A FIFO is not mode-editable here.
    #[test]
    fn a_fifo_is_refused() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let fifo = root.path().join("pipe");
        let name = std::ffi::CString::new(fifo.as_os_str().as_encoded_bytes())?;
        rustix::fs::mkfifoat(
            rustix::fs::CWD,
            name.as_c_str(),
            rustix::fs::Mode::from_bits_retain(0o644),
        )
        .map_err(io::Error::from)?;
        // The precondition must differ from the requested mode even with umask 077.
        std::fs::set_permissions(&fifo, std::fs::Permissions::from_mode(0o644))?;
        let refused = change_for(&fifo, 0o600, false);
        assert!(
            matches!(refused, Err(error) if matches!(error.downcast_ref::<VfsError>(), Some(VfsError::Unsupported { .. }))),
            "FIFO chmod must return Unsupported"
        );
        let mode = std::fs::metadata(&fifo)?.permissions().mode() & 0o7777;
        assert_eq!(mode, 0o644, "the refused FIFO must be unchanged");
        Ok(())
    }

    /// The wrong `O_PATH` guess must fail loudly, not quietly edit the wrong object.
    ///
    /// The first draft of this module opened the entry `O_PATH`, believing `fchmod` accepts
    /// such a descriptor. The kernel answers `EBADF` (measured, kernel 6.x), so no change
    /// happened at all. This test pins that fact so a future "optimisation" back to
    /// `O_PATH` cannot pass silently.
    #[test]
    fn an_o_path_descriptor_cannot_be_chmoded() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let file = root.path().join("path-only.txt");
        std::fs::write(&file, b"x")?;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644))?;
        let name = std::ffi::CString::new(file.as_os_str().as_encoded_bytes())?;
        let path_only = File::from(crate::sys::open_at(None, &name, libc::O_PATH, 0)?);
        let status = crate::linux::chmod(&path_only, 0o600);
        let errno = io::Error::last_os_error().raw_os_error();
        assert_eq!(status, -1);
        assert_eq!(errno, Some(libc::EBADF));
        assert_eq!(std::fs::metadata(&file)?.permissions().mode() & 0o7777, 0o644);
        Ok(())
    }

    /// A missing entry is a failure, never a silent success.
    #[test]
    fn a_missing_entry_fails() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        assert!(
            change_for(&root.path().join("absent.txt"), 0o600, false).is_err(),
            "chmod accepted absent.txt with mode 0600"
        );
        Ok(())
    }

    /// The owner check picks the true `EPERM` sentence (REQ-META-048).
    #[test]
    fn eperm_is_classified_by_ownership() {
        let denied = || io::Error::from_raw_os_error(libc::EPERM);
        assert_eq!(PermissionFailure::from_io(denied(), false), PermissionFailure::NotOwner);
        assert_eq!(PermissionFailure::from_io(denied(), true), PermissionFailure::Refused);
        assert_eq!(
            PermissionFailure::from_io(io::Error::from_raw_os_error(libc::EROFS), true),
            PermissionFailure::ReadOnly
        );
        assert_eq!(
            PermissionFailure::from_io(io::Error::from_raw_os_error(libc::EACCES), true),
            PermissionFailure::NoAccess
        );
    }

    /// A file with no read permission for others is still editable by its owner.
    #[test]
    fn a_file_without_read_permission_is_still_editable() -> Result<(), Box<dyn std::error::Error>>
    {
        let root = tempfile::tempdir()?;
        let file = root.path().join("closed.txt");
        std::fs::write(&file, b"x")?;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600))?;
        // Read-back and the descriptor open must both succeed while the file is `0o400`.
        let applied = change_for(&file, 0o400, true)?.applied;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600))?;
        assert_eq!(applied, 0o400);
        Ok(())
    }

    #[test]
    fn protected_mode() -> crate::tests::protected::Test {
        crate::tests::protected::fixture(false, |path, uri, _, cx| {
            crate::tests::protected::refused(path, || change(uri, 0o400, false, cx))
        })
    }
}
