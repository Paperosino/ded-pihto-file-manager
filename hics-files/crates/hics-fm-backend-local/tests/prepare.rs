//! Descriptor preparation is pinned, byte-preserving, and does not read special files.
use hics_fm_backend_local::{LocalBackend, PreparedOpen};
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{OpContext, VfsError};
use std::{
    ffi::OsString,
    fs,
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::{FileExt, PermissionsExt, symlink},
        net::UnixListener,
    },
    time::Instant,
};

fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}

#[tokio::test]
async fn pinned_document_survives_path_replacement() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let name = OsString::from_vec(vec![b'd', 0xff]);
    let path = dir.path().join(&name);
    fs::write(&path, b"original")?;
    let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
    let PreparedOpen::File(prepared) = LocalBackend.prepare_open(&uri, context()).await? else {
        return Err("not a document".into());
    };
    assert!(!prepared.chooser_recommended, "ordinary document incorrectly requested the chooser");
    assert!(!prepared.executable, "ordinary document was treated as an executable launch target");
    fs::write(dir.path().join("new"), b"replacement")?;
    fs::rename(dir.path().join("new"), &path)?;
    let mut bytes = [0; 8];
    assert_eq!(prepared.file.read_at(&mut bytes, 0)?, 8);
    assert_eq!(&bytes, b"original");
    Ok(())
}

#[tokio::test]
async fn links_risk_indicators_and_special_files() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("launcher.desktop"), b"[Desktop Entry]\nExec=untrusted\n")?;
    fs::write(dir.path().join("script.txt"), b"#!/bin/sh\n")?;
    fs::write(dir.path().join("executable"), b"#!/bin/sh\nexit 0\n")?;
    fs::set_permissions(dir.path().join("executable"), fs::Permissions::from_mode(0o744))?;
    symlink("launcher.desktop", dir.path().join("alias.txt"))?;
    symlink("missing", dir.path().join("broken"))?;
    symlink(".", dir.path().join("directory"))?;
    let socket = UnixListener::bind(dir.path().join("socket"))?;
    for name in ["launcher.desktop", "script.txt", "executable", "alias.txt"] {
        let uri = Uri::from_absolute_bytes(dir.path().join(name).as_os_str().as_bytes())?;
        let PreparedOpen::File(prepared) = LocalBackend.prepare_open(&uri, context()).await? else {
            return Err("not a file".into());
        };
        assert!(prepared.chooser_recommended, "{name}");
        assert_eq!(prepared.executable, name == "executable", "executable launch flag for {name}");
    }
    let uri = |name: &str| Uri::from_absolute_bytes(dir.path().join(name).as_os_str().as_bytes());
    let PreparedOpen::Directory(directory) =
        LocalBackend.prepare_open(&uri("directory")?, context()).await?
    else {
        return Err("not a directory handle".into());
    };
    assert!(
        directory.metadata()?.is_dir(),
        "prepared directory descriptor points to a non-directory"
    );
    assert!(
        matches!(
            LocalBackend.prepare_open(&uri("socket")?, context()).await,
            Err(VfsError::Unsupported { .. })
        ),
        "socket was not refused as Unsupported"
    );
    assert!(
        matches!(
            LocalBackend.prepare_open(&uri("broken")?, context()).await,
            Err(VfsError::NotFound { .. })
        ),
        "dangling link did not report NotFound"
    );
    symlink("second", dir.path().join("first"))?;
    symlink("first", dir.path().join("second"))?;
    let cycle = LocalBackend.prepare_open(&uri("first")?, context()).await.err();
    assert!(
        matches!(&cycle, Some(VfsError::Io { source, .. }) if source.raw_os_error() == Some(libc::ELOOP)),
        "two-link cycle must retain ELOOP, got {cycle:?}"
    );
    drop(socket);
    Ok(())
}

#[tokio::test]
async fn activation_cancel_and_deadline_prevent_work() -> Result<(), Box<dyn std::error::Error>> {
    let uri = Uri::from_absolute_bytes(b"/missing-activation-fixture")?;
    let cancelled = context();
    cancelled.cancellation.cancel();
    assert!(
        matches!(LocalBackend.prepare_open(&uri, cancelled).await, Err(VfsError::Cancelled)),
        "cancelled open did not report Cancelled"
    );
    let mut expired = context();
    expired.deadline = Some(Instant::now());
    assert!(
        matches!(LocalBackend.prepare_open(&uri, expired).await, Err(VfsError::Timeout)),
        "expired open did not report Timeout"
    );
    Ok(())
}

#[tokio::test]
async fn external_grant_is_read_only_and_pinned() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("selected");
    fs::write(&path, b"granted")?;
    let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
    let PreparedOpen::File(grant) = LocalBackend.prepare_external_file(&uri, context()).await?
    else {
        return Err("expected regular file".into());
    };
    assert!(!grant.writable, "external grant advertised writable");
    assert_eq!(
        grant.file.write_at(b"x", 0).err().and_then(|e| e.raw_os_error()),
        Some(libc::EBADF),
        "write reached selected object"
    );
    fs::rename(&path, dir.path().join("old"))?;
    fs::write(&path, b"changed")?;
    let mut bytes = [0; 7];
    grant.file.read_exact_at(&mut bytes, 0)?;
    assert_eq!(&bytes, b"granted", "replacement changed descriptor");
    fs::remove_file(&path)?;
    symlink("old", &path)?;
    for item in [path.as_path(), dir.path()] {
        let target = Uri::from_absolute_bytes(item.as_os_str().as_bytes())?;
        assert!(
            matches!(
                LocalBackend.prepare_external_file(&target, context()).await,
                Err(VfsError::Unsupported { .. })
            ),
            "external selection accepted a directory or link"
        );
    }
    Ok(())
}

#[tokio::test]
async fn root_owned_executable_requires_foreign_owner_confirmation()
-> Result<(), Box<dyn std::error::Error>> {
    if rustix::process::geteuid().as_raw() == 0 {
        hics_fm_core::test_support::skipped(
            "root_owned_executable_requires_foreign_owner_confirmation",
            "running as root cannot produce a foreign UID",
        );
        return Ok(());
    }
    let source = std::path::Path::new("/usr/bin/true");
    if !source.is_file() {
        hics_fm_core::test_support::skipped(
            "root_owned_executable_requires_foreign_owner_confirmation",
            "no readable root-owned executable on this host",
        );
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    symlink(source, dir.path().join("foreign.txt"))?;
    let uri = Uri::from_absolute_bytes(dir.path().join("foreign.txt").as_os_str().as_bytes())?;
    let PreparedOpen::File(prepared) = LocalBackend.prepare_open(&uri, context()).await? else {
        return Err("not a file".into());
    };
    assert!(
        prepared.foreign_owner,
        "root-owned symlink target was reported as owned by the current user"
    );
    assert!(prepared.executable, "root-owned executable lacked launch eligibility");
    assert!(prepared.chooser_recommended, "foreign executable did not require an explicit choice");
    Ok(())
}

#[tokio::test]
async fn magic_parent_is_rejected_across_local_routes() -> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_vfs::{Follow, ListOptions, StatSync, VfsBackend};
    use std::os::fd::AsRawFd;
    let root = tempfile::tempdir()?;
    let actual = root.path().join("actual");
    fs::create_dir(&actual)?;
    let raw = OsString::from_vec(vec![b'x', 0xff]);
    fs::write(actual.join(&raw), b"safe")?;
    let held = fs::File::open(&actual)?;
    let magic = root.path().join("magic");
    symlink(format!("/proc/self/fd/{}", held.as_raw_fd()), &magic)?;
    let ordinary = root.path().join("ordinary");
    symlink(&actual, &ordinary)?;
    let uri = |path: &std::path::Path| Uri::from_absolute_bytes(path.as_os_str().as_bytes());
    let file = uri(&magic.join(&raw))?;
    let dir = uri(&magic)?;
    let backend = LocalBackend;
    assert!(
        backend.stat(&dir, Follow::NoFollow, StatSync::Refresh, context()).await.is_ok(),
        "link itself must remain inspectable"
    );
    assert!(
        backend.stat(&dir, Follow::Follow, StatSync::Refresh, context()).await.is_err(),
        "stat followed magic leaf"
    );
    assert!(
        backend.stat(&file, Follow::NoFollow, StatSync::Refresh, context()).await.is_err(),
        "stat followed magic parent"
    );
    assert!(backend.open_read(&file, context()).await.is_err(), "read followed magic parent");
    assert!(
        backend.prepare_open(&file, context()).await.is_err(),
        "activation followed magic parent"
    );
    assert!(
        backend.prepare_external_file(&file, context()).await.is_err(),
        "external grant followed magic parent"
    );
    let mut listing = backend.list(&dir, ListOptions::default(), context())?;
    assert!(matches!(listing.next().await, Some(Err(_))), "listing accepted magic link");
    drop(listing);
    assert!(
        backend.mkdir(&uri(&magic.join("created"))?, 0o700, context()).await.is_err(),
        "mkdir followed magic parent"
    );
    hics_fm_test_fs::assert_absent!(actual.join("created"), "created a child through magic parent");
    let subdir = actual.join("subdir");
    fs::create_dir(&subdir)?;
    assert!(
        backend.filesystem_space(&uri(&magic.join("subdir"))?, context()).await.is_err(),
        "free space followed magic parent"
    );
    let normal = uri(&ordinary.join(&raw))?;
    backend.filesystem_space(&uri(&ordinary.join("subdir"))?, context()).await?;
    backend.open_read(&normal, context()).await?;
    backend.stat(&uri(&ordinary)?, Follow::Follow, StatSync::Refresh, context()).await?;
    let PreparedOpen::File(grant) = backend.prepare_external_file(&normal, context()).await? else {
        return Err("missing file".into());
    };
    let mut bytes = [0; 4];
    grant.file.read_exact_at(&mut bytes, 0)?;
    assert_eq!(&bytes, b"safe", "ordinary link must preserve raw name");
    Ok(())
}

#[tokio::test]
async fn execute_bits_alone_do_not_make_a_document_launchable()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    for (name, data, ask) in [
        ("image.jpg", b"\xff\xd8\xff\xe0\x00\x10JFIF\0".as_slice(), false),
        ("note", b"plain text", false),
        ("fake", b"#! \n", true),
        ("broken", b"\x7fELF", true),
        ("relative", b"#!tool\n", true),
    ] {
        let path = dir.path().join(name);
        fs::write(&path, data)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o777))?;
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        let PreparedOpen::File(file) = LocalBackend.prepare_open(&uri, context()).await? else {
            return Err("not a file".into());
        };
        assert!(!file.executable, "offered to launch {name}");
        assert_eq!(file.chooser_recommended, ask, "unexpected chooser for {name}");
    }
    Ok(())
}
