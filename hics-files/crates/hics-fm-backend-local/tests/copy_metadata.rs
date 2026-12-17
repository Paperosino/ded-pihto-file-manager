//! Real xattrs/access ACLs are copied before atomic publication, without CLI helpers.
#[path = "../src/sys/fixture_acl.rs"]
pub mod fixture_acl;
use fixture_acl::{acl, compare, set_acl, set_default};
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{CopyFileOptions, OpContext, VfsBackend};
use std::{
    ffi::{CStr, CString},
    fs::{File, Permissions},
    io,
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, PermissionsExt},
    },
    path::Path,
};
type TestResult = Result<(), Box<dyn std::error::Error>>;
fn same_acl(first: &File, second: &File) -> TestResult {
    let (first, second) = (acl(first)?, acl(second)?);
    assert_eq!(compare(&first, &second), 0);
    Ok(())
}
fn attr(file: &File, name: &CStr, value: &[u8]) -> io::Result<()> {
    rustix::fs::fsetxattr(file, name, value, rustix::fs::XattrFlags::empty())?;
    Ok(())
}
fn value(file: &File, name: &CStr) -> io::Result<Vec<u8>> {
    let mut buffer = vec![0; 64 * 1024];
    let n = rustix::fs::fgetxattr(file, name, buffer.as_mut_slice())?;
    buffer.truncate(n);
    Ok(buffer)
}
fn uri(path: &Path) -> Result<Uri, hics_fm_core::UriError> {
    Uri::from_absolute_bytes(path.as_os_str().as_bytes())
}
fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}
#[tokio::test]
async fn binary_empty_and_raw_name_attributes_survive_with_private_mode() -> TestResult {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::write(&source, b"payload")?;
    let file = File::open(&source)?;
    let raw = CString::new(b"user.\xff".as_slice())?;
    attr(&file, c"user.binary", &[0, 255, 1, 0, 128])?;
    attr(&file, c"user.empty", b"")?;
    attr(&file, &raw, b"raw name")?;
    let mut options = CopyFileOptions::private_data();
    options.preserve_xattrs = true;
    LocalBackend.copy_file(&uri(&source)?, &uri(&target)?, options, context()).await?;
    let copied = File::open(&target)?;
    assert_eq!(value(&copied, c"user.binary")?, [0, 255, 1, 0, 128]);
    assert_eq!(value(&copied, c"user.empty")?, b"");
    assert_eq!(value(&copied, &raw)?, b"raw name");
    assert_eq!(copied.metadata()?.mode() & 0o777, 0o600);
    assert_eq!(std::fs::read(target)?, b"payload");
    Ok(())
}
#[tokio::test]
async fn access_acl_mask_and_attributes_are_preserved_through_libacl() -> TestResult {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::write(&source, b"payload")?;
    let file = File::open(&source)?;
    set_acl(&file, c"u::rw-,u:42042:rwx,g::rwx,m::r--,o::---")?;
    attr(&file, c"user.mark", b"metadata")?;
    attr(&file, c"user.\xff", b"\x00\xfe")?;
    file.set_permissions(Permissions::from_mode(0o6750))?;
    let mut options = CopyFileOptions::private_data();
    options.preserve_mode = true;
    options.preserve_acl = true;
    options.preserve_xattrs = true;
    options.preserve_times = true;
    options.strict_durability = true;
    let before = file.metadata()?;
    LocalBackend.copy_file(&uri(&source)?, &uri(&target)?, options, context()).await?;
    let copied = File::open(target)?;
    same_acl(&file, &copied)?;
    assert_eq!(
        copied.metadata()?.mode() & 0o7777,
        before.mode() & 0o7777,
        "access ACL plus SUID/SGID/sticky mode after copy"
    );
    assert_eq!(value(&copied, c"user.mark")?, b"metadata");
    assert_eq!(value(&copied, c"user.\xff")?, b"\x00\xfe");
    assert_eq!(
        (copied.metadata()?.mtime(), copied.metadata()?.mtime_nsec()),
        (before.mtime(), before.mtime_nsec())
    );
    Ok(())
}
#[tokio::test]
async fn minimal_source_acl_replaces_inherited_named_access() -> TestResult {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let destination = root.path().join("destination");
    std::fs::write(&source, b"payload")?;
    std::fs::set_permissions(&source, Permissions::from_mode(0o640))?;
    std::fs::create_dir(&destination)?;
    set_default(&destination, c"u::rwx,u:42042:rwx,g::rwx,m::rwx,o::---")?;
    let target = destination.join("target");
    let mut options = CopyFileOptions::private_data();
    options.preserve_mode = true;
    options.preserve_acl = true;
    LocalBackend.copy_file(&uri(&source)?, &uri(&target)?, options, context()).await?;
    same_acl(&File::open(source)?, &File::open(target)?)?;
    Ok(())
}
#[tokio::test]
async fn acl_and_xattr_preservation_are_independent_options() -> TestResult {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    std::fs::write(&source, b"payload")?;
    let file = File::open(&source)?;
    set_acl(&file, c"u::rw-,u:42042:rwx,g::rwx,m::r--,o::---")?;
    attr(&file, c"user.mark", b"metadata")?;
    let first = root.path().join("acl-only");
    let mut options = CopyFileOptions::private_data();
    options.preserve_mode = true;
    options.preserve_acl = true;
    LocalBackend.copy_file(&uri(&source)?, &uri(&first)?, options, context()).await?;
    let output = File::open(first)?;
    same_acl(&file, &output)?;
    assert_eq!(
        value(&output, c"user.mark").err().and_then(|e| e.raw_os_error()),
        Some(libc::ENODATA)
    );
    let second = root.path().join("xattr-only");
    let mut options = CopyFileOptions::private_data();
    options.preserve_xattrs = true;
    LocalBackend.copy_file(&uri(&source)?, &uri(&second)?, options, context()).await?;
    let output = File::open(second)?;
    assert_eq!(value(&output, c"user.mark")?, b"metadata");
    assert_eq!(output.metadata()?.mode() & 0o777, 0o600);
    let (source_acl, target_acl) = (acl(&file)?, acl(&output)?);
    assert_eq!(compare(&source_acl, &target_acl), 1);
    Ok(())
}

#[tokio::test]
async fn selected_chmod_refreshes_extended_acl_mask_from_held_file() -> TestResult {
    let root = tempfile::tempdir()?;
    let path = root.path().join("named-acl");
    let file = File::create(&path)?;
    set_acl(&file, c"u::rw-,u:42042:rwx,g::rwx,m::r--,o::---")?;
    let selected = hics_fm_backend_local::linux::observed_identity(&file).ok_or("identity")?;
    let (change, acl) =
        hics_fm_backend_local::set_selected_mode(uri(&path)?, selected, 0o620, false, context())
            .await?;
    let snapshot = acl.ok_or("lost extended ACL after chmod")?;
    assert_eq!(snapshot.group, Some(2), "effective group must reflect the new write-only mask");
    assert_eq!(
        hics_fm_core::symbolic_mode_with_acl(change.applied, snapshot.extended),
        "rw--w----+",
        "ACL marker after saving mode 0620"
    );
    assert_eq!(file.metadata()?.mode() & 0o777, 0o620, "returned mode must match disk");
    Ok(())
}

#[tokio::test]
async fn own_special_mode_is_applied_after_data_and_owner() -> TestResult {
    let root = tempfile::tempdir()?;
    let source = root.path().join("setuid-source");
    let target = root.path().join("setuid-target");
    std::fs::write(&source, b"privileged payload")?;
    std::fs::set_permissions(&source, Permissions::from_mode(0o5750))?;
    let owner = File::open(&source)?.metadata()?;
    let mut options = CopyFileOptions::private_data();
    options.preserve_mode = true;
    options.preserve_owner = true;
    options.allow_metadata_warnings = true;
    let receipt =
        LocalBackend.copy_file(&uri(&source)?, &uri(&target)?, options, context()).await?;
    assert!(receipt.warnings.is_empty(), "an own SUID copy must not report metadata loss");
    let copied = File::open(&target)?;
    let meta = copied.metadata()?;
    assert_eq!(std::fs::read(&target)?, b"privileged payload");
    assert_eq!(meta.mode() & 0o7777, 0o5750, "own SUID and sticky mode must survive final chmod");
    assert_eq!(meta.uid(), owner.uid(), "the source owner must be preserved");
    assert_eq!(meta.gid(), owner.gid(), "the source group must be preserved");
    Ok(())
}

#[tokio::test]
async fn foreign_owner_attempt_removes_special_bits_and_reports_it() -> TestResult {
    // A root-owned executable is readable by the test user and exercises the real
    // EPERM path of fchown without requiring privilege to create the fixture.
    let source = ["/usr/bin/passwd", "/usr/bin/su", "/bin/su", "/bin/mount"]
        .into_iter()
        .map(Path::new)
        .find(|path| {
            std::fs::symlink_metadata(path).is_ok_and(|meta| {
                meta.is_file()
                    && meta.uid() == 0
                    && meta.mode() & 0o4000 != 0
                    && std::fs::File::open(path).is_ok()
            })
        });
    let Some(source) = source else {
        hics_fm_core::test_support::skipped(
            "foreign_owner_attempt_removes_special_bits_and_reports_it",
            "no readable root-owned SUID fixture executable",
        );
        return Ok(());
    };
    let root = tempfile::tempdir()?;
    let target = root.path().join("foreign-suid-target");
    let source_meta = std::fs::metadata(source)?;
    let mut options = CopyFileOptions::private_data();
    options.preserve_mode = true;
    options.preserve_owner = true;
    options.allow_metadata_warnings = true;
    let receipt = LocalBackend.copy_file(&uri(source)?, &uri(&target)?, options, context()).await?;
    let meta = std::fs::metadata(&target)?;
    if hics_fm_backend_local::linux::effective_uid() == 0 {
        assert_eq!(meta.uid(), 0, "root can preserve the source owner");
        assert_eq!(meta.gid(), source_meta.gid(), "root can preserve the source group");
        assert_eq!(meta.mode() & 0o6000, 0o4000, "root keeps the SUID bit after chown");
        assert!(!receipt.warnings.owner_denied, "root must not report a refused chown");
    } else {
        assert_ne!(meta.uid(), source_meta.uid(), "unprivileged chown cannot change the owner");
        assert_eq!(
            meta.mode() & 0o6000,
            0,
            "a foreign SUID/SGID file must not execute as its new user"
        );
        assert!(receipt.warnings.owner_denied, "the refused ownership change must be reported");
        assert!(receipt.warnings.special_bits_cleared, "the removed special bits must be reported");
    }
    Ok(())
}

#[tokio::test]
async fn foreign_group_attempt_removes_sgid_and_reports_it() -> TestResult {
    let source = ["/usr/bin/wall", "/usr/bin/write", "/usr/bin/plocate"]
        .into_iter()
        .map(Path::new)
        .find(|path| {
            std::fs::symlink_metadata(path).is_ok_and(|meta| {
                meta.is_file()
                    && meta.uid() == 0
                    && meta.mode() & 0o2000 != 0
                    && std::fs::File::open(path).is_ok()
            })
        });
    let Some(source) = source else {
        hics_fm_core::test_support::skipped(
            "foreign_group_attempt_removes_sgid_and_reports_it",
            "no readable root-owned SGID fixture executable",
        );
        return Ok(());
    };
    let root = tempfile::tempdir()?;
    let target = root.path().join("foreign-sgid-target");
    let mut options = CopyFileOptions::private_data();
    options.preserve_mode = true;
    options.preserve_owner = true;
    options.allow_metadata_warnings = true;
    let receipt = LocalBackend.copy_file(&uri(source)?, &uri(&target)?, options, context()).await?;
    let meta = std::fs::metadata(&target)?;
    if hics_fm_backend_local::linux::effective_uid() == 0 {
        assert_eq!(meta.uid(), 0, "root can preserve the source uid");
        assert_eq!(
            meta.gid(),
            std::fs::metadata(source)?.gid(),
            "root can preserve the source gid"
        );
    } else {
        assert_ne!(meta.uid(), 0, "an unprivileged copy cannot adopt root ownership");
        assert_eq!(meta.mode() & 0o2000, 0, "foreign SGID must not be retained");
        assert!(receipt.warnings.owner_denied, "the refused ownership change must be reported");
        assert!(receipt.warnings.special_bits_cleared, "the removed SGID bit must be reported");
    }
    Ok(())
}

#[tokio::test]
async fn sticky_bit_is_preserved_without_suid_or_sgid() -> TestResult {
    let root = tempfile::tempdir()?;
    let source = root.path().join("sticky-source");
    let target = root.path().join("sticky-target");
    std::fs::write(&source, b"sticky payload")?;
    std::fs::set_permissions(&source, Permissions::from_mode(0o1755))?;
    let mut options = CopyFileOptions::private_data();
    options.preserve_mode = true;
    options.preserve_owner = true;
    options.allow_metadata_warnings = true;
    let receipt =
        LocalBackend.copy_file(&uri(&source)?, &uri(&target)?, options, context()).await?;
    let meta = std::fs::metadata(&target)?;
    assert_eq!(meta.mode() & 0o7777, 0o1755, "sticky bit without SUID/SGID after copy");
    assert!(receipt.warnings.is_empty(), "a preserved sticky bit must not be reported as loss");
    Ok(())
}

#[tokio::test]
async fn private_mode_policy_still_drops_all_special_bits() -> TestResult {
    let root = tempfile::tempdir()?;
    let source = root.path().join("special-source");
    let target = root.path().join("special-target");
    std::fs::write(&source, b"private payload")?;
    std::fs::set_permissions(&source, Permissions::from_mode(0o7755))?;
    let receipt = LocalBackend
        .copy_file(&uri(&source)?, &uri(&target)?, CopyFileOptions::private_data(), context())
        .await?;
    let meta = std::fs::metadata(&target)?;
    assert_eq!(meta.mode() & 0o7777, 0o600, "private policy must ignore source special bits");
    assert!(receipt.warnings.is_empty(), "private mode is intentional, not a metadata loss");
    Ok(())
}
