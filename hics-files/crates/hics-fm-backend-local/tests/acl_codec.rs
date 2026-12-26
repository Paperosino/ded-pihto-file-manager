//! Real ACL codec and default-ACL non-retroactivity checks.
#[path = "../src/sys/fixture_acl.rs"]
pub mod fixture_acl;
use fixture_acl::{acl, compare, set_acl};
use hics_fm_backend_local::{LocalBackend, PosixAcl};
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{AclEntry, AclKind, Follow, OpContext, StatSync, VfsBackend, VfsError};
use std::ffi::CString;
use std::fs::{self, File};
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

fn raw_access(file: &File) -> io::Result<Vec<u8>> {
    let name = CString::new("system.posix_acl_access")?;
    let mut buffer = vec![0u8; 64 * 1024];
    let length = rustix::fs::fgetxattr(file, name.as_c_str(), buffer.as_mut_slice())?;
    buffer.truncate(length);
    Ok(buffer)
}

fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}

/// REQ-META-053: every one of 50 ACLs the kernel itself wrote must survive parse/encode
/// byte-for-byte, including its mask. setfacl/libacl creates the independent fixtures.
#[test]
fn fifty_real_acl_round_trips_preserve_order_and_mask() -> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("codec.txt");
    fs::write(&path, b"acl codec")?;
    let file = File::open(&path)?;
    let perms = ["---", "--x", "-w-", "-wx", "r--", "r-x", "rw-", "rwx"];
    let mut checked = 0;
    for index in 0..50 {
        let first = perms[index % perms.len()];
        let second = perms[(index / perms.len()) % perms.len()];
        let mask = perms[(index * 3) % perms.len()];
        let text =
            format!("u::rw-,u:1000:{first},u:1001:{second},g::r--,g:2000:{first},m::{mask},o::r--");
        let text = CString::new(text)?;
        if let Err(error) = set_acl(&file, text.as_c_str()) {
            if matches!(error.raw_os_error(), Some(libc::EOPNOTSUPP | libc::ENOSYS)) {
                hics_fm_core::test_support::skipped(
                    "fifty_real_acl_round_trips_preserve_order_and_mask",
                    "temporary filesystem does not support POSIX ACLs",
                );
                return Ok(());
            }
            return Err(error.into());
        }
        let raw = raw_access(&file)?;
        let parsed = PosixAcl::parse(&raw)?;
        assert_eq!(
            parsed.encode()?,
            raw,
            "real ACL {index} changed after parse/encode (raw bytes {raw:02x?})"
        );
        checked += 1;
    }
    assert_eq!(checked, 50, "not all 50 independent ACL fixtures were checked");
    Ok(())
}

/// The encoder validates before any syscall. These are shapes the kernel would refuse.
#[test]
fn validation_rejects_duplicate_missing_and_misordered_entries() {
    let invalid = [
        (
            "missing other",
            vec![
                AclEntry { tag: 1, id: None, permissions: 7 },
                AclEntry { tag: 4, id: None, permissions: 5 },
            ],
        ),
        (
            "named user without mask",
            vec![
                AclEntry { tag: 1, id: None, permissions: 7 },
                AclEntry { tag: 2, id: Some(1000), permissions: 4 },
                AclEntry { tag: 4, id: None, permissions: 5 },
                AclEntry { tag: 32, id: None, permissions: 5 },
            ],
        ),
        (
            "duplicate named user",
            vec![
                AclEntry { tag: 1, id: None, permissions: 7 },
                AclEntry { tag: 2, id: Some(1000), permissions: 4 },
                AclEntry { tag: 2, id: Some(1000), permissions: 2 },
                AclEntry { tag: 4, id: None, permissions: 5 },
                AclEntry { tag: 16, id: None, permissions: 7 },
                AclEntry { tag: 32, id: None, permissions: 5 },
            ],
        ),
        (
            "id on base entry",
            vec![
                AclEntry { tag: 1, id: Some(1), permissions: 7 },
                AclEntry { tag: 4, id: None, permissions: 5 },
                AclEntry { tag: 32, id: None, permissions: 5 },
            ],
        ),
        (
            "mask before group object",
            vec![
                AclEntry { tag: 1, id: None, permissions: 7 },
                AclEntry { tag: 16, id: None, permissions: 7 },
                AclEntry { tag: 4, id: None, permissions: 5 },
                AclEntry { tag: 32, id: None, permissions: 5 },
            ],
        ),
    ];
    for (name, entries) in invalid {
        let result = PosixAcl::new(entries).encode();
        assert!(result.is_err(), "invalid ACL shape accepted: {name}");
    }
}

/// A filesystem without POSIX ACLs must surface as unavailable, not as an empty ACL.
#[tokio::test]
async fn unsupported_filesystem_has_no_accessible_acl() -> Result<(), Box<dyn std::error::Error>> {
    if !Path::new("/proc/version").exists() {
        hics_fm_core::test_support::skipped(
            "unsupported_filesystem_has_no_accessible_acl",
            "procfs /proc/version is not available",
        );
        return Ok(());
    }
    let uri = Uri::parse("file:///proc/version")?;
    let backend = LocalBackend;
    let stat = backend.stat(&uri, Follow::Follow, StatSync::Refresh, context()).await?;
    let expected = stat.local_identity.ok_or("missing proc version identity")?;
    let inspection = hics_fm_backend_local::inspect_file(uri, expected, context()).await?;
    assert_eq!(
        inspection.acl_access, None,
        "procfs reported an access ACL even though it has no POSIX ACL support"
    );
    Ok(())
}

/// A real foreign-owner file must be refused by the kernel and classified as permission denied.
#[tokio::test]
async fn foreign_owner_acl_change_is_permission_denied() -> Result<(), Box<dyn std::error::Error>> {
    let own = fs::metadata("/proc/self")?;
    if own.uid() == 0 {
        hics_fm_core::test_support::skipped(
            "foreign_owner_acl_change_is_permission_denied",
            "root can change foreign-owner ACLs; the denial path needs an unprivileged run",
        );
        return Ok(());
    }
    let uid = own.uid();
    // Only the disposable guest has this executable and kernel command line.
    let root;
    let path = if std::env::current_exe()? == Path::new("/usr/bin/acl-test")
        && fs::read_to_string("/proc/cmdline")?
            .split_whitespace()
            .any(|arg| arg == "hics.acl_guest=1")
    {
        assert_eq!(uid, 1000, "unexpected guest user");
        let fixture = std::path::PathBuf::from("/foreign-acl-fixture");
        assert_eq!(fs::symlink_metadata(&fixture)?.uid(), 0, "unexpected guest owner");
        fixture
    } else {
        root = tempfile::tempdir()?;
        let path = root.path().join("foreign-owned.txt");
        File::create_new(&path)?.set_permissions(fs::Permissions::from_mode(0o644))?;
        let gid = own.gid();
        let status = std::process::Command::new("unshare")
            .args([
                "--user",
                &format!("--map-users=0:{uid}:1"),
                "--map-users=1:100000:1",
                &format!("--map-groups=0:{gid}:1"),
                "--map-groups=1:100000:1",
                "chown",
                "--",
                "1:1",
            ])
            .arg(&path)
            .status();
        if !status.is_ok_and(|status| status.success()) {
            if std::env::var_os("HICS_FM_TEST_ACL_KERNEL").is_some() {
                let status = std::process::Command::new(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../scripts/test-acl-guest.sh"
                ))
                .arg(std::env::current_exe()?)
                .status()?;
                assert!(status.success(), "isolated ACL fixture failed: {status}");
                return Ok(());
            }
            hics_fm_core::test_support::skipped(
                "foreign_owner_acl_change_is_permission_denied",
                "unprivileged subordinate-UID map is not available",
            );
            return Ok(());
        }
        path
    };
    assert_ne!(fs::metadata(&path)?.uid(), uid, "fixture file is still owned by the caller");
    let uri = Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())?;
    let backend = LocalBackend;
    let stat = backend.stat(&uri, Follow::NoFollow, StatSync::Refresh, context()).await?;
    let expected = stat.local_identity.ok_or("missing foreign file identity")?;
    let before = hics_fm_backend_local::inspect_file(uri.clone(), expected, context()).await?;
    let previous = before.acl_access.clone().ok_or("fixture ACL was unreadable")?;
    let changed = vec![
        AclEntry { tag: 1, id: None, permissions: 7 },
        AclEntry { tag: 4, id: None, permissions: 5 },
        AclEntry { tag: 32, id: None, permissions: 5 },
    ];
    let result = backend
        .set_acl_checked(&uri, expected, AclKind::Access, previous, changed, context())
        .await;
    assert!(
        matches!(result, Err(VfsError::PermissionDenied { .. })),
        "foreign-owner ACL edit returned {result:?}, expected PermissionDenied"
    );
    let after = hics_fm_backend_local::inspect_file(uri, expected, context()).await?;
    assert_eq!(
        after.acl_access, before.acl_access,
        "a denied ACL change modified the foreign-owned file"
    );
    Ok(())
}

/// REQ-META-056: an existing child must keep its mode and ACL when the parent default changes.
#[tokio::test]
async fn changing_default_acl_does_not_rewrite_an_existing_child()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let directory = root.path().join("parent");
    fs::create_dir(&directory)?;
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o755))?;
    let child = directory.join("child.txt");
    fs::write(&child, b"existing child")?;
    fs::set_permissions(&child, fs::Permissions::from_mode(0o640))?;
    let child_file = File::open(&child)?;
    let child_before = acl(&child_file)?;
    let child_mode_before = fs::metadata(&child)?.mode();
    let uri = Uri::from_absolute_bytes(directory.as_os_str().as_encoded_bytes())?;
    let backend = LocalBackend;
    let stat = backend.stat(&uri, Follow::NoFollow, StatSync::Refresh, context()).await?;
    let expected = stat.local_identity.ok_or("missing parent identity")?;
    let before = hics_fm_backend_local::inspect_file(uri.clone(), expected, context()).await?;
    assert_eq!(before.acl_default, Some(Vec::new()), "fixture started with a default ACL");
    let entries = vec![
        AclEntry { tag: 1, id: None, permissions: 7 },
        AclEntry { tag: 2, id: Some(65534), permissions: 4 },
        AclEntry { tag: 4, id: None, permissions: 5 },
        AclEntry { tag: 16, id: None, permissions: 4 },
        AclEntry { tag: 32, id: None, permissions: 5 },
    ];
    backend
        .set_acl_checked(
            &uri,
            expected,
            AclKind::Default,
            before.acl_default.ok_or("missing previous default ACL")?,
            entries.clone(),
            context(),
        )
        .await?;
    let after = hics_fm_backend_local::inspect_file(uri, expected, context()).await?;
    assert_eq!(after.acl_default, Some(entries), "default ACL was not installed");
    let child_after = acl(&child_file)?;
    let child_mode_after = fs::metadata(&child)?.mode();
    assert_eq!(child_mode_after, child_mode_before, "existing child mode changed retroactively");
    assert_eq!(compare(&child_before, &child_after), 0, "existing child ACL changed retroactively");
    Ok(())
}
