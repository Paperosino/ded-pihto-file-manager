//! The Trash specification treats an object without a corresponding info file
//! as an emergency. Conversely, a crash may leave metadata with no object to
//! restore. Report both cases without guessing destinations or deleting records.
//!
use super::*;

/// The spec fragment quoted for each rule the tests pin, so a failing assertion
/// points at the requirement rather than at an implementation detail.
#[test]
fn percent_encoding_round_trips_raw_bytes_and_rejects_bad_escapes() {
    // “it SHOULD store the file name as the sequence of bytes produced by the file
    // system, with characters escaped as in URLs”
    let raw: &[u8] = b"/tmp/\xff\xfe name%20#1\n";
    let path = PathBuf::from(OsString::from_vec(raw.to_vec()));
    let encoded = percent_encode(&path);
    assert!(!encoded.contains('\n') && !encoded.contains(' '), "{encoded}");
    assert_eq!(percent_decode(&encoded).ok(), Some(raw.to_vec()));
    assert!(percent_decode("bad%2").is_err(), "a truncated escape must be refused");
    assert!(percent_decode("%zz").is_err(), "non-hexadecimal digits must be refused");
    assert!(percent_decode("%4").is_err(), "a one-digit escape must be refused");
}

#[test]
fn recorded_paths_must_be_absolute_and_free_of_parent_components() {
    // “it MUST not include a “..” directory, and for files not “under” that
    // directory, absolute pathnames must be used.”
    assert!(recorded_path(b"/home/u/x".to_vec()).is_ok(), "an absolute path is recorded");
    assert!(
        recorded_path(b"relative/x".to_vec()).is_err(),
        "a relative path outside the trash directory must be refused"
    );
    assert!(
        recorded_path(b"/a/../etc/passwd".to_vec()).is_err(),
        "a parent component must be refused, not resolved"
    );
    assert!(recorded_path(Vec::new()).is_err(), "an empty path must be refused");
}

#[test]
fn the_shared_trash_permission_rule_needs_the_sticky_bit() {
    // “the implementation MUST, by default, check for the “sticky bit””.
    assert!(usable_shared_directory(0o1777), "the sticky shared trash is usable");
    assert!(!usable_shared_directory(0o755), "sticky required even for private modes");
    assert!(!usable_shared_directory(0o777), "a world-writable root without sticky is refused");
    assert!(!usable_shared_directory(0o775), "a group-writable root is refused");
}

#[test]
fn unescaping_proc_mounts_fields_preserves_raw_bytes() {
    assert_eq!(unescape_mount_path(b"/mnt/a\\040b"), b"/mnt/a b".to_vec());
    assert_eq!(unescape_mount_path(b"/mnt/tab\\011x"), b"/mnt/tab\tx".to_vec());
    assert_eq!(unescape_mount_path(b"/mnt/\\377raw"), b"/mnt/\xffraw".to_vec());
    assert_eq!(unescape_mount_path(b"/mnt/plain"), b"/mnt/plain".to_vec());
}

#[test]
fn stale_trashinfo_entries_are_reported_not_listed() -> Result<(), Box<dyn std::error::Error>> {
    // “If an info file corresponding to a file/directory in $trash/files is not
    // available, this is an emergency case, and MUST be clearly presented as such.”
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir_all(root.join("files"))?;
    fs::create_dir_all(root.join("info"))?;
    fs::write(
        root.join("info/ghost.trashinfo"),
        b"[Trash Info]\nPath=/tmp/ghost\nDeletionDate=2026-01-01T00:00:00\n",
    )?;
    let location = TrashLocation { root: root.to_path_buf(), mount_scoped: false };
    let (entries, problems) = list(&location)?;
    assert!(entries.is_empty(), "an info file without an object is not listed");
    assert_eq!(problems.len(), 1, "an orphan trashinfo must be reported: {problems:?}");
    Ok(())
}

#[test]
fn claim_removal_requires_the_original_open_identity() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let parent = File::open(dir.path())?;
    let path = dir.path().join("entry.trashinfo");
    let file = File::create_new(&path)?;
    let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
    let identity = observe_source(&file, b"", &uri)?;
    let saved = dir.path().join("saved");
    fs::rename(&path, &saved)?;
    fs::write(&path, b"foreign")?;
    assert!(
        matches!(remove_claim(&parent, &path, identity), Err(VfsError::SourceChanged { .. })),
        "claim substitution must report SourceChanged"
    );
    assert_eq!(fs::read(&path)?, b"foreign");
    fs::rename(&saved, &path)?;
    remove_claim(&parent, &path, identity)?;
    hics_fm_test_fs::assert_absent!(path);
    Ok(())
}
