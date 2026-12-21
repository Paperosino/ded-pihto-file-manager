//! Real stored and deflated members, cut within the data area.
use hics_fm_backend_archive::{Address, Archive};
use std::io::{Cursor, Write};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};
type Test = Result<(), Box<dyn std::error::Error>>;

#[test]
fn thirty_percent_cut_salvages_only_complete_members() -> Test {
    for method in [CompressionMethod::Stored, CompressionMethod::Deflated] {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        let mut payload = Vec::new();
        let mut seed = 1_u32;
        for _ in 0..8192 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            payload.push(seed.to_be_bytes()[0]);
        }
        for i in 0..10 {
            writer.start_file(
                format!("item{i}"),
                SimpleFileOptions::default().compression_method(method),
            )?;
            writer.write_all(&payload)?;
        }
        let mut bytes = writer.finish()?.into_inner();
        let tmp = tempfile::NamedTempFile::new()?;
        let root = format!("archive://{}!/", tmp.path().display());
        let open = |suffix: &str| Archive::open(Address::parse(&format!("{root}{suffix}"), 2)?);
        std::fs::write(tmp.path(), &bytes)?;
        assert!(
            open("")?.list()?.iter().all(|e| !e.truncated),
            "intact {method:?} archive marked truncated"
        );
        bytes.truncate(bytes.len() * 7 / 10);
        std::fs::write(tmp.path(), &bytes)?;
        let rows = open("")?.list()?;
        assert_eq!(rows.len(), 7);
        assert!(
            rows.iter().all(|e| e.truncated),
            "missing TRUNCATED on recovered {method:?} entry"
        );
        for i in 0..7 {
            assert_eq!(open(&format!("item{i}"))?.open_entry()?.into_inner(), payload);
        }
        assert!(
            open("item7")?.open_entry().is_err(),
            "incomplete {method:?} member became readable"
        );
        bytes[14] ^= 1;
        std::fs::write(tmp.path(), &bytes)?;
        assert!(open("item0")?.open_entry().is_err(), "invalid {method:?} CRC accepted");
    }
    Ok(())
}

#[test]
fn damaged_headers_cannot_shadow_or_escape_salvaged_entries() -> Test {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for name in ["badxx", "safe1", "safe2"] {
        writer.start_file(
            name,
            SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
        )?;
        writer.write_all(b"PK\x03\x04inside")?;
    }
    let mut bytes = writer.finish()?.into_inner();
    let tmp = tempfile::NamedTempFile::new()?;
    let root = format!("archive://{}!/", tmp.path().display());
    let open = || Archive::open(Address::parse(&root, 2)?);
    let central = bytes.windows(4).position(|s| s == b"PK\x01\x02").ok_or("no directory")?;
    bytes.truncate(central);
    bytes[30..35].copy_from_slice(b"../xx");
    std::fs::write(tmp.path(), &bytes)?;
    assert_eq!(open()?.list()?.len(), 2);
    let at = bytes.windows(5).position(|s| s == b"safe1").ok_or("missing first")?;
    bytes[at - 16] ^= 1;
    std::fs::write(tmp.path(), &bytes)?;
    assert_eq!(open()?.list()?.len(), 1);
    bytes[at - 16] ^= 1;
    bytes[at..at + 5].copy_from_slice(b"safe2");
    std::fs::write(tmp.path(), &bytes)?;
    assert!(open().is_err(), "duplicate local names must stop recovery");
    Ok(())
}
