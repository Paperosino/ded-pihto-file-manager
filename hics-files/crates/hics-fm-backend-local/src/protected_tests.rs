//! Inject only the two statx bits on a single fixture inode, never change real FS flags.
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{Follow, LocalIdentity, OpContext, RenameFlags, StatSync, VfsError};
use std::{cell::Cell, fs, os::unix::fs::MetadataExt, path::Path};
pub(super) type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
thread_local! {
    static FLAGS: Cell<Option<(u32,u32,u64,u64)>> = const { Cell::new(None) };
}
pub(super) fn with_flags(mut value: libc::statx) -> libc::statx {
    if let Some((major, minor, ino, flag)) = FLAGS.get() {
        if (major, minor, ino) == (value.stx_dev_major, value.stx_dev_minor, value.stx_ino) {
            value.stx_attributes_mask |= flag;
            value.stx_attributes |= flag;
        }
    }
    value
}
struct Reset;
impl Drop for Reset {
    fn drop(&mut self) {
        FLAGS.set(None);
    }
}
pub(super) fn uri(path: &Path) -> Test<Uri> {
    Ok(Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())?)
}
pub(super) fn stat(path: &Path) -> Test<hics_fm_vfs::StatxLike> {
    Ok(crate::sys::stat_at(
        libc::AT_FDCWD,
        uri(path)?.local_bytes(),
        Follow::NoFollow,
        StatSync::Refresh,
    )?)
}
pub(super) fn id(path: &Path) -> Test<LocalIdentity> {
    stat(path)?.local_identity.ok_or_else(|| "missing fixture identity".into())
}
pub(super) fn refused<T>(path: &Path, mut attempt: impl FnMut() -> Result<T, VfsError>) -> Test {
    let before = fs::symlink_metadata(path)?;
    let expected = uri(path)?;
    let key = id(path)?;
    for (flag, code) in [
        (libc::STATX_ATTR_IMMUTABLE, "vfs.immutable"),
        (libc::STATX_ATTR_APPEND, "vfs.append_only"),
    ] {
        let _reset = Reset;
        FLAGS.set(Some((key.device_major, key.device_minor, key.inode, u64::try_from(flag)?)));
        let error = attempt().err().ok_or("protected mutation succeeded")?;
        assert_eq!(error.ui_error().guidance, code);
        assert!(
            matches!(error,VfsError::Immutable{uri}|VfsError::AppendOnly{uri} if uri==expected),
            "refusal must identify the protected inode's URI"
        );
        let after = fs::symlink_metadata(path)?;
        assert_eq!(
            (after.ino(), after.mode(), after.nlink(), after.ctime(), after.ctime_nsec()),
            (before.ino(), before.mode(), before.nlink(), before.ctime(), before.ctime_nsec())
        );
    }
    Ok(())
}
pub(super) fn fixture(
    directory: bool,
    check: impl FnOnce(&Path, &Uri, LocalIdentity, &OpContext) -> Test,
) -> Test {
    let root = tempfile::tempdir()?;
    let path = root.path().join("source");
    if directory {
        fs::create_dir(&path)?;
    } else {
        fs::write(&path, b"original")?;
    }
    check(&path, &uri(&path)?, id(&path)?, &OpContext::new(DirGeneration(1)))?;
    if !directory {
        assert_eq!(fs::read(path)?, b"original");
    }
    Ok(())
}
#[test]
fn rename_protected_source() -> Test {
    fixture(false, |path, from, identity, cx| {
        let dest = path.with_file_name("new");
        let to = uri(&dest)?;
        for flags in
            [RenameFlags::NoReplace, RenameFlags::NoReplaceChecked { expected_source: identity }]
        {
            refused(path, || {
                crate::rename::rename_inner(from.clone(), to.clone(), flags, cx, |_| {})
            })?;
        }
        assert_eq!(
            fs::symlink_metadata(dest).err().map(|e| e.kind()),
            Some(std::io::ErrorKind::NotFound)
        );
        Ok(())
    })
}
#[test]
fn trash_protected_source() -> Test {
    if std::env::var_os("HICS_PROTECTED_SOURCE_CHILD").is_none() {
        let root = tempfile::tempdir()?;
        let status = std::process::Command::new(std::env::current_exe()?)
            .args(["--exact", "protected_tests::trash_protected_source"])
            .env("HOME", root.path())
            .env("XDG_DATA_HOME", root.path())
            .env("HICS_PROTECTED_SOURCE_CHILD", "1")
            .status()?;
        assert!(status.success(), "isolated trash probe failed");
        assert_eq!(fs::read_dir(root.path())?.count(), 0);
        return Ok(());
    }
    fixture(false, |path, _, identity, _| {
        refused(path, || crate::trash::trash(path))?;
        refused(path, || crate::trash::trash_checked(path, identity))
    })
}
