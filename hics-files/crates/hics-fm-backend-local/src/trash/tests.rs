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

fn capture(path: &Path) -> Result<LocalIdentity, Box<dyn std::error::Error>> {
    let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
    let (parent, name) = crate::namespace::split(&uri)?;
    let dir = crate::namespace::open(parent, &uri)?;
    Ok(observe_source(&dir, name.as_bytes(), &uri)?)
}

#[test]
fn replacement_is_refused_before_creating_any_trash_entry() -> Result<(), Box<dyn std::error::Error>>
{
    let fixture = tempfile::tempdir_in(hics_fm_test_fs::disk_scratch()?)?;
    let source = fixture.path().join("selected");
    let saved = fixture.path().join("saved");
    fs::write(&source, b"selected")?;
    let identity = capture(&source)?;
    fs::rename(&source, &saved)?;
    fs::write(&source, b"replacement")?;
    let uri = Uri::from_absolute_bytes(source.as_os_str().as_bytes())?;
    assert!(
        matches!(trash_checked(&source, identity),
        Err(VfsError::SourceChanged { uri: actual }) if actual == uri),
        "replaced leaf did not return SourceChanged for {source:?}"
    );
    assert_eq!(fs::read(&source)?, b"replacement");
    assert_eq!(fs::read(&saved)?, b"selected");
    assert_eq!(fs::read_dir(fixture.path())?.count(), 2);
    Ok(())
}

#[test]
fn missing_leaf_and_parent_report_the_requested_source_changed()
-> Result<(), Box<dyn std::error::Error>> {
    let fixture = tempfile::tempdir_in(hics_fm_test_fs::disk_scratch()?)?;
    let parent = fixture.path().join("parent");
    fs::create_dir(&parent)?;
    let source = parent.join("selected");
    fs::write(&source, b"selected")?;
    let identity = capture(&source)?;
    fs::remove_file(&source)?;
    let uri = Uri::from_absolute_bytes(source.as_os_str().as_bytes())?;
    assert!(
        matches!(trash_checked(&source, identity),
        Err(VfsError::SourceChanged { uri: actual }) if actual == uri),
        "missing leaf did not return SourceChanged for {source:?}"
    );
    fs::remove_dir(&parent)?;
    assert!(
        matches!(trash_checked(&source, identity),
        Err(VfsError::SourceChanged { uri: actual }) if actual == uri),
        "missing parent lost the original path for {source:?}"
    );
    Ok(())
}

#[test]
fn symlink_observation_pins_the_link_and_not_its_referent() -> Result<(), Box<dyn std::error::Error>>
{
    let fixture = tempfile::tempdir_in(hics_fm_test_fs::disk_scratch()?)?;
    let source = fixture.path().join("link");
    let target = fixture.path().join("target");
    fs::write(&target, b"referent")?;
    std::os::unix::fs::symlink("target", &source)?;
    let link_identity = capture(&source)?;
    let target_identity = capture(&target)?;
    assert_ne!(link_identity, target_identity);
    assert!(
        matches!(trash_checked(&source, target_identity), Err(VfsError::SourceChanged { .. })),
        "target identity incorrectly authorized link mutation at {source:?}"
    );
    let uri = Uri::from_absolute_bytes(source.as_os_str().as_bytes())?;
    let (parent, name) = crate::namespace::split(&uri)?;
    let dir = crate::namespace::open(parent, &uri)?;
    let pin = crate::namespace::opened(&dir, &name, libc::O_PATH | libc::O_NOFOLLOW, 0)?;
    fs::remove_file(&target)?;
    assert_eq!(observe_source(&pin, b"", &uri)?, link_identity);
    assert_eq!(capture(&source)?, link_identity);
    assert_eq!(fs::read_link(&source)?, Path::new("target"));
    Ok(())
}

#[test]
fn source_error_mapping_preserves_permission_failures() -> Result<(), Box<dyn std::error::Error>> {
    let uri = Uri::from_absolute_bytes(b"/permission-denied")?;
    let error = VfsError::from_io(io::Error::from_raw_os_error(libc::EACCES), &uri);
    assert!(
        matches!(checked_source_error(error, &uri),
        VfsError::PermissionDenied { uri: actual } if actual == uri),
        "source error mapping lost PermissionDenied for {uri:?}"
    );
    Ok(())
}

#[test]
fn rollback_preserves_replaced_description_and_redirected_directory()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let dir = root.path().join("info");
    fs::create_dir(&dir)?;
    let claim_dir = open_directory(&dir)?;
    let path = dir.join("x.trashinfo");
    fs::write(&path, b"ours")?;
    let held = File::open(&path)?;
    let identity = capture(&path)?;
    let old = root.path().join("previous");
    fs::rename(&dir, &old)?;
    fs::create_dir(&dir)?;
    fs::write(&path, b"foreign directory")?;
    let replaced = old.join("x.trashinfo");
    fs::rename(&replaced, old.join("saved"))?;
    fs::write(&replaced, b"foreign record")?;
    let result = settle_claim(Err(invalid("injected write failure")), || {
        rollback_claim(&claim_dir, &path, identity)
    });
    assert!(result.is_err(), "rollback must propagate failure for {path:?}: {result:?}");
    assert_eq!(fs::read(&path)?, b"foreign directory", "redirected parent {dir:?}");
    assert_eq!(fs::read(&replaced)?, b"foreign record", "replacement at {replaced:?}");
    drop(held);
    Ok(())
}

/// Fallback copying retains the source and reports an explicit partial outcome.
/// A deterministic helper test exercises this without requiring two mounts.
#[test]
fn copy_into_trash_retains_file_and_reports_partial() -> Result<(), VfsError> {
    let root = tempfile::tempdir().map_err(|error| invalid(error.to_string()))?;
    let info_dir = root.path().join("info");
    fs::create_dir_all(&info_dir).map_err(|error| io_error(error, &info_dir))?;
    let source = root.path().join("source.bin");
    let body = vec![7_u8; 40_000];
    fs::write(&source, &body).map_err(|error| io_error(error, &source))?;
    let target = root.path().join("trashed.bin");
    let info_path = info_dir.join("trashed.bin.trashinfo");
    fs::write(&info_path, b"[Trash Info]\n").map_err(|error| io_error(error, &info_path))?;

    let result = copy_into_trash(&source, &target, &info_path, &info_dir);
    assert!(
        matches!(result, Err(VfsError::Published { .. })),
        "retained file needs Published, got {result:?}"
    );
    assert_eq!(fs::read(&source).map_err(|error| io_error(error, &source))?, body);
    assert!(info_path.is_file(), "retained file missing its description {info_path:?}");
    let copied = fs::read(&target).map_err(|error| io_error(error, &target))?;
    assert_eq!(copied, body, "the copy must be byte-identical");
    Ok(())
}

#[test]
fn copy_into_trash_retains_tree_and_reports_partial() -> Result<(), VfsError> {
    let root = tempfile::tempdir().map_err(|error| invalid(error.to_string()))?;
    let info_dir = root.path().join("info");
    fs::create_dir_all(&info_dir).map_err(|error| io_error(error, &info_dir))?;
    let source = root.path().join("tree");
    fs::create_dir_all(source.join("nested/deeper")).map_err(|error| io_error(error, &source))?;
    fs::write(source.join("a.txt"), b"alpha").map_err(|error| io_error(error, &source))?;
    fs::write(source.join("nested/b.txt"), b"beta").map_err(|error| io_error(error, &source))?;
    // A link inside the tree must stay a link, never be followed into the copy.
    std::os::unix::fs::symlink("a.txt", source.join("nested/link"))
        .map_err(|error| io_error(error, &source))?;
    let target = root.path().join("trashed");
    let info_path = info_dir.join("tree.trashinfo");
    fs::write(&info_path, b"[Trash Info]\n").map_err(|error| io_error(error, &info_path))?;

    let result = copy_into_trash(&source, &target, &info_path, &info_dir);
    assert!(
        matches!(result, Err(VfsError::Published { .. })),
        "retained tree needs Published, got {result:?}"
    );
    assert_eq!(fs::read(source.join("a.txt")).map_err(|e| io_error(e, &source))?, b"alpha");
    assert_eq!(fs::read(source.join("nested/b.txt")).map_err(|e| io_error(e, &source))?, b"beta");
    assert_eq!(fs::read_link(source.join("nested/link")).ok(), Some(PathBuf::from("a.txt")));
    assert!(
        source.join("nested/deeper").is_dir(),
        "retirement removed a nested source directory at {source:?}"
    );
    assert!(info_path.is_file(), "retained tree missing its description {info_path:?}");
    assert_eq!(fs::read(target.join("a.txt")).map_err(|e| io_error(e, &target))?, b"alpha");
    assert_eq!(fs::read(target.join("nested/b.txt")).map_err(|e| io_error(e, &target))?, b"beta");
    let link =
        fs::symlink_metadata(target.join("nested/link")).map_err(|e| io_error(e, &target))?;
    assert!(link.file_type().is_symlink(), "a symlink must be recreated, not followed");
    assert_eq!(
        fs::read_link(target.join("nested/link")).ok(),
        Some(std::path::PathBuf::from("a.txt")),
        "the link target is preserved verbatim"
    );
    Ok(())
}

#[test]
fn a_failed_copy_rolls_back_the_claim_and_the_destination() -> Result<(), VfsError> {
    let root = tempfile::tempdir().map_err(|error| invalid(error.to_string()))?;
    let info_dir = root.path().join("info");
    fs::create_dir_all(&info_dir).map_err(|error| io_error(error, &info_dir))?;
    let source = root.path().join("tree");
    fs::create_dir(&source).map_err(|error| io_error(error, &source))?;
    // `target`'s parent does not exist, so `create_dir` fails after the claim.
    let target = root.path().join("missing/trashed");
    let info_path = info_dir.join("tree.trashinfo");
    fs::write(&info_path, b"[Trash Info]\n").map_err(|error| io_error(error, &info_path))?;

    let error = copy_into_trash(&source, &target, &info_path, &info_dir)
        .err()
        .ok_or_else(|| invalid("a copy into a missing parent must fail"))?;
    assert!(!error.to_string().is_empty(), "a refused copy must explain itself to the user");
    assert!(source.is_dir(), "the source directory must be untouched");
    hics_fm_test_fs::assert_absent!(info_path, "the claimed trashinfo must be rolled back");
    hics_fm_test_fs::assert_absent!(target, "nothing may be created at the destination");
    Ok(())
}
mod fallback_copy {
    //! fallback copy tests module (tests).
    use super::super::*;

    #[test]
    fn crossfs_copy_retains_replaced_file_and_reports_partial()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let saved = root.path().join("saved");
        let target = root.path().join("target");
        let info_dir = root.path().join("info");
        fs::create_dir(&info_dir)?;
        let info = info_dir.join("source.trashinfo");
        fs::write(&info, b"info")?;
        fs::write(&source, b"selected")?;
        let result = copy_into_trash_with(&source, &target, || {
            fs::rename(&source, &saved)?;
            fs::write(&source, b"replacement")
        });
        assert!(
            matches!(result, Err(VfsError::Published { .. })),
            "replaced-file fallback did not return Published: {result:?}"
        );
        assert_eq!(fs::read(&source)?, b"replacement");
        assert_eq!(fs::read(&saved)?, b"selected");
        assert_eq!(fs::read(&target)?, b"selected");
        assert!(info.exists(), "replacement left the copy without {info:?}");
        Ok(())
    }

    #[test]
    fn crossfs_copy_retains_uncopied_tree_addition() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        let info_dir = root.path().join("info");
        fs::create_dir(&source)?;
        fs::create_dir(&info_dir)?;
        let info = info_dir.join("source.trashinfo");
        fs::write(&info, b"info")?;
        fs::write(source.join("selected"), b"selected")?;
        let result =
            copy_into_trash_with(&source, &target, || fs::write(source.join("new"), b"uncopied"));
        assert!(
            matches!(result, Err(VfsError::Published { .. })),
            "late child was not reported as partial: {result:?}"
        );
        assert_eq!(fs::read(source.join("new"))?, b"uncopied");
        assert_eq!(fs::read(source.join("selected"))?, b"selected");
        assert_eq!(fs::read(target.join("selected"))?, b"selected");
        hics_fm_test_fs::assert_absent!(target.join("new"));
        assert!(info.exists(), "partial tree lost description {info:?}");
        Ok(())
    }

    #[test]
    fn fallback_copy_does_not_truncate_or_remove_an_occupied_target()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        let info_dir = root.path().join("info");
        fs::create_dir(&info_dir)?;
        let info = info_dir.join("source.trashinfo");
        fs::write(&info, b"info")?;
        fs::write(&source, b"selected")?;
        fs::write(&target, b"other writer")?;
        let result = copy_into_trash(&source, &target, &info, &info_dir);
        assert!(
            matches!(result, Err(VfsError::Io { .. })),
            "occupied file did not return an I/O failure: {result:?}"
        );
        assert_eq!(fs::read(&source)?, b"selected");
        assert_eq!(fs::read(&target)?, b"other writer");
        hics_fm_test_fs::assert_absent!(info, "a foreign target must not acquire our trash entry");
        Ok(())
    }

    #[test]
    fn occupied_directory_does_not_acquire_a_trash_entry() -> Result<(), Box<dyn std::error::Error>>
    {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        let info_dir = root.path().join("info");
        fs::create_dir(&source)?;
        fs::create_dir(&target)?;
        fs::create_dir(&info_dir)?;
        let info = info_dir.join("source.trashinfo");
        fs::write(&info, b"info")?;
        fs::write(target.join("foreign"), b"other writer")?;
        let result = copy_into_trash(&source, &target, &info, &info_dir);
        assert!(
            matches!(result, Err(VfsError::Io { .. })),
            "occupied directory did not return an I/O failure: {result:?}"
        );
        assert!(source.is_dir(), "refusal removed the source directory {source:?}");
        assert_eq!(fs::read(target.join("foreign"))?, b"other writer");
        hics_fm_test_fs::assert_absent!(info, "an occupied directory must not acquire our entry");
        Ok(())
    }

    /// When the copy itself fails before the source is touched, the partial copy is removed
    /// and the source is intact — the safe rollback, which must keep working.
    #[test]
    fn a_failed_copy_rolls_back_and_leaves_the_source_whole()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let source = root.path().join("file.txt");
        std::fs::write(&source, b"payload")?;
        let info_dir = root.path().join("info");
        std::fs::create_dir(&info_dir)?;
        let info_path = info_dir.join("file.txt.trashinfo");
        std::fs::write(&info_path, b"[Trash Info]\nPath=/x\n")?;
        let target = root.path().join("missing").join("file.txt");

        let error = copy_into_trash(&source, &target, &info_path, &info_dir)
            .err()
            .ok_or("copying into a missing directory must fail")?;
        assert!(
            !error.to_string().is_empty(),
            "a refused fallback copy must explain itself to the user"
        );
        assert_eq!(std::fs::read(&source)?, b"payload", "the source is untouched");
        hics_fm_test_fs::assert_absent!(target, "no partial copy is left behind");
        hics_fm_test_fs::assert_absent!(info_path, "the trash info entry is rolled back");
        Ok(())
    }

    #[test]
    fn fallback_pins_both_roots_preserves_raw_links_and_strips_privilege()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("source");
        let dest = temp.path().join("dest");
        let held_source = temp.path().join("held-source");
        let held_dest = temp.path().join("held-dest");
        fs::create_dir_all(source.join("folder"))?;
        fs::create_dir(&dest)?;
        let raw = OsStr::from_bytes(b"folder/name-\xff");
        fs::write(source.join(raw), b"original")?;
        fs::set_permissions(source.join(raw), fs::Permissions::from_mode(0o6755))?;
        let link = OsStr::from_bytes(b"../absent-\xfe");
        std::os::unix::fs::symlink(link, source.join("link"))?;
        let pin = trash_directory(&source)?;
        let dir = trash_directory(&dest)?;
        fs::rename(&source, &held_source)?;
        fs::rename(&dest, &held_dest)?;
        fs::create_dir(&dest)?;
        fs::create_dir(&source)?;
        fs::write(source.join("foreign"), b"unrelated")?;
        let result = fallback_copy(&pin, &dir, c"copy", &source, &dest.join("copy"), || Ok(()));
        assert!(
            matches!(result, Err(VfsError::Published { .. })),
            "fallback cannot claim complete retirement: {result:?}"
        );
        let out = held_dest.join("copy");
        assert_eq!(fs::read(out.join(raw))?, b"original", "wrong source or parent");
        assert_eq!(fs::metadata(out.join(raw))?.mode() & 0o7777, 0o755, "unsafe mode");
        assert_eq!(fs::read_link(out.join("link"))?, Path::new(link), "link bytes");
        assert_eq!(fs::read(held_source.join(raw))?, b"original", "source lost");
        hics_fm_test_fs::assert_absent!(out.join("foreign"), "copied a replacement");
        hics_fm_test_fs::assert_absent!(dest.join("copy"), "wrote through a replacement");
        Ok(())
    }

    #[test]
    fn fallback_special_child_keeps_description_and_both_trees()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("source");
        let dest = temp.path().join("dest");
        let info = temp.path().join("entry.trashinfo");
        fs::create_dir(&source)?;
        fs::write(&info, b"claim")?;
        let _socket = std::os::unix::net::UnixListener::bind(source.join("socket"))?;
        let result = copy_into_trash(&source, &dest, &info, temp.path());
        assert!(
            matches!(result, Err(VfsError::Published { .. })),
            "partial publication lost: {result:?}"
        );
        assert!(source.join("socket").try_exists()? && dest.is_dir(), "partial trees lost");
        assert_eq!(fs::read(info)?, b"claim", "description was discarded");
        Ok(())
    }

    #[test]
    fn fallback_real_second_volume_retains_original() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let Some(second) = hics_fm_test_fs::verified_second_filesystem(
            root.path(),
            "fallback_real_second_volume_retains_original",
        )?
        else {
            return Ok(());
        };
        let other = tempfile::tempdir_in(second)?;
        let source = root.path().join("source");
        let target = other.path().join("copy");
        fs::create_dir(&source)?;
        fs::write(source.join("data"), b"two volumes")?;
        let parent = trash_directory(root.path())?;
        let pin = trash_directory(&source)?;
        let dest = trash_directory(other.path())?;
        let error = rename_noreplace(&parent, OsStr::new("source"), &dest, OsStr::new("copy"))
            .err()
            .ok_or("rename succeeded across volumes")?;
        assert_eq!(error.raw_os_error(), Some(libc::EXDEV), "expected real EXDEV");
        let result = fallback_copy(&pin, &dest, c"copy", &source, &target, || Ok(()));
        assert!(
            matches!(result, Err(VfsError::Published { .. })),
            "expected partial result: {result:?}"
        );
        for root in [&source, &target] {
            assert_eq!(fs::read(root.join("data"))?, b"two volumes", "wrong tree bytes");
        }
        Ok(())
    }
}

mod info_bounds {
    //! info bounds tests module (tests).
    use super::super::*;
    use std::io::Seek;

    fn fixture() -> io::Result<tempfile::TempDir> {
        // Never use the host trash or the machine's /tmp tmpfs.
        tempfile::tempdir_in(hics_fm_test_fs::disk_scratch()?)
    }

    fn exact_limit_body() -> Result<Vec<u8>, std::num::TryFromIntError> {
        let mut body =
            b"[Trash Info]\nPath=/original\nDeletionDate=2026-01-01T00:00:00\n#".to_vec();
        body.resize(usize::try_from(MAX_INFO_BYTES)?, b'x');
        Ok(body)
    }

    #[test]
    fn exact_byte_limit_is_accepted_and_parsed() -> Result<(), Box<dyn std::error::Error>> {
        let root = fixture()?;
        let path = root.path().join("entry.trashinfo");
        let body = exact_limit_body()?;
        fs::write(&path, &body)?;
        let (original, date) = read_info_checked(&path, None)?;
        assert_eq!(original, Path::new("/original"));
        assert_eq!(date, "2026-01-01T00:00:00");
        Ok(())
    }

    #[test]
    fn descriptor_read_rejects_growth_after_metadata_and_stops_at_limit_plus_one()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = fixture()?;
        let path = root.path().join("growing.trashinfo");
        fs::write(&path, exact_limit_body()?)?;
        let mut reader = File::open(&path)?;
        assert_eq!(reader.metadata()?.len(), MAX_INFO_BYTES);
        let mut writer = std::fs::OpenOptions::new().append(true).open(&path)?;
        writer.write_all(&vec![b'x'; usize::try_from(MAX_INFO_BYTES)?])?;
        let error = read_info_body(&reader, &path).err().ok_or("growth must be refused")?;
        assert!(
            matches!(error, VfsError::InvalidInput(ref message)
        if message == "refusing an oversized .trashinfo"),
            "growth above the trashinfo limit at {path:?} returned {error:?}"
        );
        assert_eq!(
            reader.stream_position()?,
            MAX_INFO_BYTES + 1,
            "read-time protection must consume only one overflow sentinel byte"
        );
        assert_eq!(fs::metadata(&path)?.len(), 2 * MAX_INFO_BYTES);
        Ok(())
    }

    #[test]
    fn metadata_precheck_refuses_an_already_oversized_file()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = fixture()?;
        let path = root.path().join("oversized.trashinfo");
        let mut body = exact_limit_body()?;
        body.push(b'x');
        fs::write(&path, &body)?;
        assert!(
            matches!(read_info_checked(&path, None),
        Err(VfsError::InvalidInput(message)) if message == "refusing an oversized .trashinfo"),
            "accepted a trashinfo one byte over the limit at {path:?} or returned the wrong error"
        );
        Ok(())
    }

    #[test]
    fn bounded_read_preserves_invalid_utf8_io_error() -> Result<(), Box<dyn std::error::Error>> {
        let root = fixture()?;
        let path = root.path().join("invalid.trashinfo");
        fs::write(&path, [0xff])?;
        let error = read_info_checked(&path, None).err().ok_or("invalid UTF-8 must be refused")?;
        assert!(
            matches!(error, VfsError::Io { ref source, .. }
        if source.kind() == io::ErrorKind::InvalidData),
            "invalid UTF-8 byte ff at {path:?} must report InvalidData, got {error:?}"
        );
        Ok(())
    }

    fn listed() -> Result<(tempfile::TempDir, TrashEntry), Box<dyn std::error::Error>> {
        let root = fixture()?;
        fs::create_dir(root.path().join("info"))?;
        fs::create_dir(root.path().join("files"))?;
        fs::write(root.path().join("files/a"), b"object")?;
        fs::write(
            root.path().join("info/a.trashinfo"),
            b"[Trash Info]\nPath=/first\nDeletionDate=2026-01-01T00:00:00\n",
        )?;
        let (mut entries, problems) =
            list(&TrashLocation { root: root.path().into(), mount_scoped: false })?;
        assert_eq!(problems, Vec::<String>::new());
        Ok((root, entries.pop().ok_or("missing object")?))
    }

    #[test]
    fn replacement_during_trash_permission_survives() -> Result<(), Box<dyn std::error::Error>> {
        for restore in [true, false] {
            let (root, entry) = listed()?;
            let expected = super::capture(&entry.object_path)?;
            let held = root.path().join("held");
            let destination = root.path().join("restored");
            let description = fs::read(&entry.info_path)?;
            let cx = hics_fm_vfs::OpContext::new(hics_fm_core::DirGeneration(0));
            let swap = || {
                fs::rename(&entry.object_path, &held)
                    .and_then(|()| fs::write(&entry.object_path, b"replacement"))
                    .map_err(|source| VfsError::Io { source, uri: None })
            };
            let result = if restore {
                manage::restore_observed_authorized(
                    &entry,
                    &destination,
                    Some((expected, &cx)),
                    swap,
                )
            } else {
                manage::purge_checked_authorized(&entry, Some(expected), Some(&cx), swap)
            };
            assert!(result.is_err(), "accepted replacement during approval");
            assert_eq!(fs::read(&held)?, b"object");
            assert_eq!(fs::read(&entry.object_path)?, b"replacement");
            assert_eq!(fs::read(&entry.info_path)?, description);
            hics_fm_test_fs::assert_absent!(destination, "published replacement");
        }
        Ok(())
    }

    #[test]
    fn cancelled_lookup_and_restore_preserve_both_names() -> Result<(), Box<dyn std::error::Error>>
    {
        let (root, entry) = listed()?;
        let location = TrashLocation { root: root.path().into(), mount_scoped: false };
        let cx = hics_fm_vfs::OpContext::new(hics_fm_core::DirGeneration(0));
        let expected = super::capture(&entry.object_path)?;
        let description = fs::read(&entry.info_path)?;
        let destination = root.path().join("restored");
        assert_eq!(list_with_context(&location, &cx)?.0.len(), 1);
        cx.cancellation.cancel();
        assert!(
            matches!(discover_all_with_context(&cx), Err(VfsError::Cancelled)),
            "cancelled discover_all_with_context must return Cancelled"
        );
        assert!(
            matches!(list_with_context(&location, &cx), Err(VfsError::Cancelled)),
            "cancelled list_with_context must return Cancelled"
        );
        assert!(
            matches!(purge_checked(&entry, Some(expected), Some(&cx)), Err(VfsError::Cancelled)),
            "cancelled purge_checked must return Cancelled"
        );
        assert!(
            matches!(
                restore_observed(&entry, &destination, Some((expected, &cx))),
                Err(VfsError::Cancelled)
            ),
            "cancelled restore_observed must return Cancelled"
        );
        hics_fm_test_fs::assert_absent!(destination, "cancelled restore created a destination");
        assert_eq!(fs::read(&entry.object_path)?, b"object");
        assert_eq!(fs::read(&entry.info_path)?, description);
        Ok(())
    }

    #[test]
    fn receipt_rechecks_contents_and_refuses_redirected_info()
    -> Result<(), Box<dyn std::error::Error>> {
        let (root, entry) = listed()?;
        let payload = Uri::from_absolute_bytes(entry.object_path.as_os_str().as_bytes())?;
        let parent = root.path().join("info");
        let file = open_info(&trash_directory(&parent)?, &entry.info_path)?;
        let id = observe_source(&file, b"", &payload)?;
        assert!(matches_receipt(&entry, id, &payload)?, "valid receipt rejected");
        let original = fs::read(&entry.info_path)?;
        fs::write(
            &entry.info_path,
            b"[Trash Info]\nPath=/other\nDeletionDate=2026-01-01T00:00:00\n",
        )?;
        assert!(matches_receipt(&entry, id, &payload).is_err(), "accepted same-inode edit");
        fs::write(&entry.info_path, original)?;
        fs::rename(&parent, root.path().join("held"))?;
        std::os::unix::fs::symlink("held", &parent)?;
        assert!(matches_receipt(&entry, id, &payload).is_err(), "accepted redirected parent");
        assert_eq!(fs::read(&entry.object_path)?, b"object");
        Ok(())
    }

    #[test]
    fn record_identity_follows_open_file() -> Result<(), Box<dyn std::error::Error>> {
        let (root, entry) = listed()?;
        let file = open_info(&trash_directory(&root.path().join("info"))?, &entry.info_path)?;
        fs::rename(&entry.info_path, root.path().join("saved"))?;
        fs::write(&entry.info_path, fs::read(root.path().join("saved"))?)?;
        let record = read_record(&file, &entry.info_path, None)?;
        assert_eq!(record.identity, entry.info_identity);
        assert_eq!(record.original, Path::new("/first"));
        assert!(original_path_of(&entry).is_err(), "reused name accepted with new inode");
        Ok(())
    }

    #[test]
    fn changed_record_blocks_mutations() -> Result<(), Box<dyn std::error::Error>> {
        let (root, entry) = listed()?;
        for (path, day) in [("other", "01"), ("first", "02")] {
            let body = format!("[Trash Info]\nPath=/{path}\nDeletionDate=2026-01-{day}T00:00:00\n");
            fs::write(&entry.info_path, &body)?;
            let dst = root.path().join("out");
            assert!(restore(&entry, &dst).is_err(), "restored stale record");
            assert!(purge(&entry).is_err(), "purged stale record");
            hics_fm_test_fs::assert_absent!(dst, "unexpected destination");
            assert_eq!(fs::read(&entry.object_path)?, b"object");
            assert_eq!(fs::read_to_string(&entry.info_path)?, body);
        }
        Ok(())
    }

    #[test]
    fn pinned_parent_survives_info_redirect() -> Result<(), Box<dyn std::error::Error>> {
        let (root, entry) = listed()?;
        let path = root.path().join("info");
        let dir = trash_directory(&path)?;
        fs::rename(&path, root.path().join("old"))?;
        std::os::unix::fs::symlink("old", &path)?;
        assert_eq!(open_info(&dir, &entry.info_path)?.metadata()?.ino(), entry.info_identity.1);
        assert!(remove_info(&entry).is_err(), "removed record through redirected parent");
        assert!(entry.info_path.try_exists()?, "missing original record");
        Ok(())
    }

    #[test]
    fn linked_record_survives_cleanup() -> Result<(), Box<dyn std::error::Error>> {
        let (root, entry) = listed()?;
        let alias = root.path().join("alias");
        fs::hard_link(&entry.info_path, &alias)?;
        assert!(remove_info(&entry).is_err(), "removed linked record");
        assert_eq!(fs::read(&entry.info_path)?, fs::read(alias)?);
        Ok(())
    }

    #[test]
    fn missing_info_directory_reports_survivor() -> Result<(), Box<dyn std::error::Error>> {
        let (root, entry) = listed()?;
        fs::rename(root.path().join("info"), root.path().join("saved"))?;
        let (entries, issues) =
            list(&TrashLocation { root: root.path().into(), mount_scoped: false })?;
        assert_eq!(entries.len(), 0);
        assert_eq!(issues.len(), 1);
        assert!(issues[0].contains("emergency"), "not reported as orphan: {issues:?}");
        assert_eq!(fs::read(entry.object_path)?, b"object");
        Ok(())
    }

    #[test]
    fn redirected_files_refused_before_mutation() -> Result<(), Box<dyn std::error::Error>> {
        let (root, entry) = listed()?;
        let path = root.path().join("files");
        fs::rename(&path, root.path().join("old"))?;
        std::os::unix::fs::symlink("old", &path)?;
        assert!(
            list(&TrashLocation { root: root.path().into(), mount_scoped: false }).is_err(),
            "followed redirected files"
        );
        assert!(purge(&entry).is_err(), "purged through redirect");
        assert!(restore(&entry, &root.path().join("out")).is_err(), "restored through redirect");
        assert_eq!(fs::read(entry.object_path)?, b"object");
        Ok(())
    }

    #[test]
    fn recorded_parent_follows_descriptor_not_old_name() -> Result<(), Box<dyn std::error::Error>> {
        let root = fixture()?;
        let old = root.path().join("old");
        let new = root.path().join("new");
        fs::create_dir(&old)?;
        let dir = open_directory(&old)?;
        let uri = Uri::from_absolute_bytes(old.as_os_str().as_bytes())?;
        fs::rename(&old, &new)?;
        fs::create_dir(&old)?;
        assert_eq!(recorded_source(&dir, c"leaf", &uri)?, new.join("leaf"));
        fs::remove_dir(&new)?;
        assert!(recorded_source(&dir, c"leaf", &uri).is_err(), "recorded detached directory");
        Ok(())
    }

    #[test]
    fn missing_info_and_symlink_are_distinct() -> Result<(), Box<dyn std::error::Error>> {
        let (root, entry) = listed()?;
        fs::remove_file(&entry.info_path)?;
        assert!(
            matches!(original_path_of(&entry), Err(VfsError::NotFound { .. })),
            "missing record lost ENOENT"
        );
        std::os::unix::fs::symlink(root.path().join("files/a"), &entry.info_path)?;
        assert!(
            matches!(original_path_of(&entry),Err(VfsError::Io{source,..}) if source.raw_os_error()==Some(libc::ELOOP)),
            "symlink did not preserve ELOOP"
        );
        Ok(())
    }

    #[test]
    fn listing_refuses_regular_info_directory() -> Result<(), Box<dyn std::error::Error>> {
        let root = fixture()?;
        fs::write(root.path().join("info"), b"invalid")?;
        assert!(
            matches!(list(&TrashLocation{root:root.path().into(),mount_scoped:false}),Err(VfsError::Io{source,..}) if source.raw_os_error()==Some(libc::ENOTDIR)),
            "invalid layout silently became empty"
        );
        Ok(())
    }

    #[test]
    fn protected_trash_pair() -> crate::tests::protected::Test {
        use crate::tests::protected::refused;
        let (root, entry) = listed()?;
        let destination = root.path().join("restored");
        let original = fs::read(&entry.info_path)?;
        for path in [&entry.info_path, &entry.object_path] {
            refused(path, || restore(&entry, &destination))?;
            refused(path, || purge(&entry))?;
            assert_eq!(fs::read(&entry.info_path)?, original);
            assert_eq!(fs::read(&entry.object_path)?, b"object");
            assert_eq!(
                fs::symlink_metadata(&destination).err().map(|e| e.kind()),
                Some(io::ErrorKind::NotFound)
            );
        }
        refused(&entry.info_path, || remove_info(&entry))
    }
}
