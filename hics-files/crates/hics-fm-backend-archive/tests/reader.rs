//! Archive URI, snapshot and seek contracts on real files.
use hics_fm_backend_archive::{Address, Archive, Error};
use hics_fm_vfs::VfsError;
use std::io::{Read, Seek, SeekFrom, Write};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};
type Test = Result<(), Box<dyn std::error::Error>>;

#[test]
fn raw_addresses_round_trip_and_depth_is_bounded() -> Test {
    let root = Address::parse("archive:///a%21%20%23%25.zip!/", 2)?;
    for name in [
        "!",
        "x%2F",
        "name with spaces",
        "папка",
        "%",
        "#",
        "e\u{301}",
        "é",
        "a.b",
        "~",
        "_",
        "x&y",
        "東京",
        "a+b",
        ";",
        "x?y",
        "@home",
        "123",
        "a\nb",
        "<name>",
    ] {
        let encoded = root.entry_uri(name.as_bytes(), false);
        let address = Address::parse(&encoded, 2)?;
        assert_eq!(address.entry_uri(name.as_bytes(), false), encoded, "name {name:?}");
        assert_eq!(encoded.matches('!').count(), 1, "unescaped delimiter in {encoded}");
    }
    let triple = "archive://archive%3A%2F%2Farchive%3A%2F%2F%2Fa.zip!/b.zip!/c.zip!/x";
    let result = Address::parse(triple, 2);
    assert!(
        matches!(result, Err(Error::Vfs(VfsError::Unsupported { .. }))),
        "depth 3 allowed with limit 2: {result:?}"
    );
    assert_eq!(Address::parse(triple, 3)?.entry_uri(b"x", false), triple);
    Ok(())
}

#[test]
fn stored_and_deflated_entries_seek_backwards_and_detect_changed_archive() -> Test {
    for method in [CompressionMethod::Stored, CompressionMethod::Deflated] {
        let mut file = tempfile::NamedTempFile::new()?;
        let mut writer = ZipWriter::new(file.as_file_mut());
        writer
            .start_file("nested/test", SimpleFileOptions::default().compression_method(method))?;
        writer.write_all(b"first second")?;
        writer.finish()?;
        let base = format!("archive://{}!/", file.path().display());
        let dir = Archive::open(Address::parse(&base, 2)?)?;
        let mut archive = Archive::open(Address::parse(&format!("{base}nested/test"), 2)?)?;
        let mut reader = archive.open_entry()?;
        let mut data = [0u8; 5];
        reader.seek(SeekFrom::Start(6))?;
        reader.read_exact(&mut data)?;
        assert_eq!(&data, b"secon");
        reader.rewind()?;
        reader.read_exact(&mut data)?;
        assert_eq!(&data, b"first");
        file.as_file_mut().set_len(0)?;
        let failure = dir.list().err().ok_or("truncated archive still listed")?;
        assert!(
            failure.to_string().contains("changed"),
            "expected changed archive for {method:?}, got {failure}"
        );
        assert!(archive.open_entry().is_err(), "re-read truncated {method:?} archive");
    }
    Ok(())
}
