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
    let mut writer = OpenOptions::new().append(true).open(&path)?;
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
