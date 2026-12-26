//! info bounds tests module (tests).
use super::*;
use std::io::Seek;

fn fixture() -> io::Result<tempfile::TempDir> {
    // Never use the host trash or the machine's /tmp tmpfs.
    tempfile::tempdir_in("/var/tmp/dpfm")
}

fn exact_limit_body() -> Result<Vec<u8>, std::num::TryFromIntError> {
    let mut body = b"[Trash Info]\nPath=/original\nDeletionDate=2026-01-01T00:00:00\n#".to_vec();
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
fn metadata_precheck_refuses_an_already_oversized_file() -> Result<(), Box<dyn std::error::Error>> {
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
    let (entries, issues) = list(&TrashLocation { root: root.path().into(), mount_scoped: false })?;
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
fn protected_trash_pair() -> crate::protected_tests::Test {
    use crate::protected_tests::refused;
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
