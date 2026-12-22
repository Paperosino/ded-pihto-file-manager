//! Public-API integration checks for REQ-META-073 open-count rate limiting.
use hics_fm_meta::opened;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::{
    fs::{self, File},
    os::unix::fs::MetadataExt,
    path::Path,
};

const OPENED: &str = "user.hics.opened";
const SENTINEL: &str = "user.hics.sentinel";
const SENTINEL_VALUE: &[u8] = b"keep-me";
const CONTENT: &[u8] = b"document bytes that must stay intact\n";

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn attr(file: &File, name: &str) -> Result<Option<Vec<u8>>, rustix::io::Errno> {
    let mut buffer = [0_u8; 128];
    match rustix::fs::fgetxattr(file, name, buffer.as_mut_slice()) {
        Err(rustix::io::Errno::NODATA) => Ok(None),
        Err(error) => Err(error),
        Ok(length) => {
            let value = buffer.get(..length).ok_or(rustix::io::Errno::RANGE)?;
            Ok(Some(value.to_vec()))
        },
    }
}

fn attr_text(file: &File, name: &str) -> Result<Option<String>, Box<dyn std::error::Error>> {
    let Some(raw) = attr(file, name)? else {
        return Ok(None);
    };
    Ok(Some(String::from_utf8(raw)?))
}

fn sqlite_count(cache: &Path, file: &File) -> Result<Option<String>, Box<dyn std::error::Error>> {
    let meta = file.metadata()?;
    let db = Connection::open_with_flags(
        cache.join("meta.sqlite"),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    let count = db
        .query_row(
            "SELECT value FROM own_attr WHERE dev=? AND ino=? AND field=?",
            params![
                i64::from_ne_bytes(meta.dev().to_ne_bytes()),
                i64::from_ne_bytes(meta.ino().to_ne_bytes()),
                "local.opened",
            ],
            |row| row.get(0),
        )
        .optional()?;
    Ok(count)
}

#[test]
fn ten_rapid_opens_across_hardlink_increment_once_and_mirror_xattr() -> TestResult {
    let root = tempfile::tempdir()?;
    let path = root.path().join("document.txt");
    let alias = root.path().join("document-hardlink.txt");
    fs::write(&path, CONTENT)?;
    fs::hard_link(&path, &alias)?;
    let first = File::open(&path)?;
    let second = File::open(&alias)?;
    let cache = root.path().join("cache");

    for open in 0..10 {
        let incremented = opened::record(&cache, if open % 2 == 0 { &first } else { &second })?;
        assert_eq!(
            incremented,
            open == 0,
            "rapid open {open} across hardlink aliases must increment only the first time"
        );
    }

    assert_eq!(
        attr_text(&first, OPENED)?.as_deref(),
        Some("1"),
        "user.hics.opened must mirror the single count after ten rapid hardlinked opens"
    );
    assert_eq!(
        attr_text(&second, OPENED)?.as_deref(),
        Some("1"),
        "user.hics.opened must be readable through the hardlink alias too"
    );
    assert_eq!(
        sqlite_count(&cache, &first)?.as_deref(),
        Some("1"),
        "SQLite open count must stay at one after ten rapid opens"
    );
    assert_eq!(fs::read(&path)?, CONTENT, "ten opens must not change the document contents");
    assert_eq!(fs::read(&alias)?, CONTENT, "ten opens must not change the hardlink contents");
    Ok(())
}

#[test]
fn portable_42_with_fresh_cache_becomes_43_and_suppressed_repeat_keeps_state() -> TestResult {
    let root = tempfile::tempdir()?;
    let path = root.path().join("migrated.txt");
    fs::write(&path, CONTENT)?;
    let file = File::open(&path)?;
    rustix::fs::fsetxattr(&file, OPENED, b"42", rustix::fs::XattrFlags::CREATE)?;
    rustix::fs::fsetxattr(&file, SENTINEL, SENTINEL_VALUE, rustix::fs::XattrFlags::CREATE)?;
    let cache = root.path().join("fresh-cache");

    assert!(
        opened::record(&cache, &file)?,
        "first open with a fresh cache and portable value 42 must increment"
    );
    assert_eq!(
        attr_text(&file, OPENED)?.as_deref(),
        Some("43"),
        "pre-existing portable value 42 with a fresh cache must become 43"
    );
    let before_count = sqlite_count(&cache, &file)?;
    assert_eq!(
        before_count.as_deref(),
        Some("43"),
        "SQLite count must mirror the incremented portable value 43"
    );
    assert_eq!(
        attr(&file, SENTINEL)?.as_deref(),
        Some(SENTINEL_VALUE),
        "the sentinel xattr must survive the first open"
    );
    let before = file.metadata()?;

    assert!(!opened::record(&cache, &file)?, "a repeated open inside 60 s must be suppressed");

    assert_eq!(
        attr_text(&file, OPENED)?.as_deref(),
        Some("43"),
        "the suppressed repeat must not rewrite user.hics.opened"
    );
    assert_eq!(
        attr(&file, SENTINEL)?.as_deref(),
        Some(SENTINEL_VALUE),
        "the suppressed repeat must leave the sentinel xattr unchanged"
    );
    assert_eq!(
        sqlite_count(&cache, &file)?,
        before_count,
        "the suppressed repeat must leave the SQLite count unchanged"
    );
    let after = file.metadata()?;
    assert_eq!(
        (after.ctime(), after.ctime_nsec(), after.mtime(), after.mtime_nsec()),
        (before.ctime(), before.ctime_nsec(), before.mtime(), before.mtime_nsec()),
        "the suppressed repeat must not write any file metadata"
    );
    assert_eq!(
        fs::read(&path)?,
        CONTENT,
        "the suppressed repeat must not change the document contents"
    );
    Ok(())
}
