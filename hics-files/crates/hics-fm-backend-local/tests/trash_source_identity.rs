//! Deterministic substitutions before the checked trash call, not a syscall race.
//! The parent gives a single-test child a private environment; no test mutates env.
use hics_fm_backend_local::trash;
use hics_fm_vfs::{LocalIdentity, VfsError};
use std::{
    error::Error,
    fs,
    os::unix::fs::{MetadataExt, symlink},
    path::{Path, PathBuf},
    process::Command,
};

type TestResult = Result<(), Box<dyn Error>>;

// Capture from lstat independently of the backend, before any substitution. Weak
// optional fields are permitted by LocalIdentity's observation contract.
fn identity(path: &Path) -> Result<LocalIdentity, Box<dyn Error>> {
    let metadata = fs::symlink_metadata(path)?;
    Ok(LocalIdentity {
        device_major: libc::major(metadata.dev()),
        device_minor: libc::minor(metadata.dev()),
        inode: metadata.ino(),
        mount_id: None,
        birth: None,
    })
}

fn assert_empty_trash(data: &Path) -> TestResult {
    for name in ["files", "info"] {
        let path = data.join("Trash").join(name);
        match fs::read_dir(&path) {
            Ok(mut entries) => assert!(entries.next().is_none(), "published entry in {path:?}"),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

#[test]
fn checked_trash_acceptance_in_private_process() -> TestResult {
    if let Some(root) = std::env::var_os("HICS_CHECKED_TRASH_FIXTURE") {
        return checked_trash_identity_child(PathBuf::from(root));
    }
    // Explicit disk scratch: do not let tempfile fall back to a RAM-backed /tmp.
    let fixture = tempfile::Builder::new()
        .prefix("checked-trash-identity-")
        .tempdir_in(hics_fm_test_fs::disk_scratch()?)?;
    let output = Command::new(std::env::current_exe()?)
        .args(["--exact", "checked_trash_acceptance_in_private_process", "--nocapture"])
        .env("HICS_CHECKED_TRASH_FIXTURE", fixture.path())
        .env("XDG_DATA_HOME", fixture.path().join("data"))
        .env("HOME", fixture.path())
        .env("TMPDIR", fixture.path())
        .output()?;
    assert!(
        output.status.success(),
        "checked-trash child failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

fn checked_trash_identity_child(root: PathBuf) -> TestResult {
    let data = root.join("data");
    fs::create_dir(&data)?;
    trash::install_data_home(data.clone())?;

    // Captured regular file is kept alive at saved, precluding inode reuse.
    let source = root.join("selected");
    let saved = root.join("saved");
    fs::write(&source, b"selected original")?;
    let captured = identity(&source)?;
    fs::rename(&source, &saved)?;
    fs::write(&source, b"unselected replacement")?;
    let replacement = identity(&source)?;
    assert_ne!(captured.inode, replacement.inode, "fixture must replace the inode");
    let result = trash::trash_checked(&source, captured);
    // Check independent bytes/inodes before classifying the returned error: the
    // compatibility adapter must fail because it moved an unselected object.
    assert!(fs::symlink_metadata(&source).is_ok(), "checked trash moved the replacement inode");
    assert_eq!(fs::read(&source)?, b"unselected replacement", "replacement was moved");
    assert_eq!(identity(&source)?, replacement);
    assert_eq!(fs::read(&saved)?, b"selected original");
    assert_eq!(identity(&saved)?, captured);
    assert!(matches!(result, Err(VfsError::SourceChanged { .. })), "{result:?}");
    assert_empty_trash(&data)?;

    // A vanished name must not publish an orphan info record either.
    fs::remove_file(&source)?;
    let result = trash::trash_checked(&source, captured);
    assert!(matches!(result, Err(VfsError::SourceChanged { .. })), "{result:?}");
    assert_eq!(fs::read(&saved)?, b"selected original");
    assert_empty_trash(&data)?;

    // Two distinct symlinks to the SAME referent distinguish lstat from stat.
    let target = root.join("referent");
    let link = root.join("selected-link");
    let saved_link = root.join("saved-link");
    fs::write(&target, b"referent must survive")?;
    let target_identity = identity(&target)?;
    symlink(&target, &link)?;
    let link_identity = identity(&link)?;
    fs::rename(&link, &saved_link)?;
    symlink(&target, &link)?;
    let new_link_identity = identity(&link)?;
    assert_ne!(link_identity.inode, new_link_identity.inode);
    let result = trash::trash_checked(&link, link_identity);
    assert_eq!(identity(&link)?, new_link_identity);
    assert_eq!(identity(&saved_link)?, link_identity);
    assert_eq!(fs::read_link(&link)?, target);
    assert_eq!(fs::read_link(&saved_link)?, target);
    assert!(matches!(result, Err(VfsError::SourceChanged { .. })), "{result:?}");
    assert_empty_trash(&data)?;

    // Positive symlink control: move the link inode, never the referent inode.
    let trashed_link = trash::trash_checked(&saved_link, link_identity)?;
    assert_eq!(identity(&trashed_link.trashed)?, link_identity);
    assert!(
        fs::symlink_metadata(&trashed_link.trashed)?.file_type().is_symlink(),
        "trashed link was dereferenced at {:?}",
        trashed_link.trashed
    );
    assert_eq!(fs::read_link(&trashed_link.trashed)?, target);
    assert_eq!(identity(&target)?, target_identity);
    assert_eq!(fs::read(&target)?, b"referent must survive");
    assert!(trashed_link.info.is_file(), "missing link description {:?}", trashed_link.info);
    hics_fm_test_fs::assert_absent!(saved_link, "link survived under original name");

    // Positive regular-file control proves this is not an always-refuse guard.
    let trashed = trash::trash_checked(&saved, captured)?;
    assert_eq!(identity(&trashed.trashed)?, captured);
    assert_eq!(fs::read(&trashed.trashed)?, b"selected original");
    assert!(trashed.info.is_file(), "missing description for {:?}", trashed.trashed);
    hics_fm_test_fs::assert_absent!(saved, "saved name survived");
    Ok(())
}
