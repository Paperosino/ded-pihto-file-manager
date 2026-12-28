//! Replay deterministic archive fixtures with no host extraction directory.
use super::{Archive, Result, archive_worker, index, invalid, tar_index};
use std::collections::BTreeMap;
use std::io::{self, Cursor, Write};

const MAX_BYTES: usize = 1 << 20;

/// The three archive parser targets specified by F-02 through F-04.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum ArchiveFormat {
    /// F-02: ZIP central directory and member data.
    Zip,
    /// F-03: TAR headers and member data.
    Tar,
    /// F-04: 7z decoder followed by the same TAR parser used by the worker.
    SevenZip,
}

// Even a dishonest decoded size cannot make an in-memory sink unbounded.
#[derive(Default)]
struct BoundedBytes(Vec<u8>);

#[derive(Default)]
struct FakeVfs(BTreeMap<Vec<u8>, Vec<u8>>);

#[cfg(test)]
type Test = std::result::Result<(), Box<dyn std::error::Error>>;
impl Write for BoundedBytes {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.len() > MAX_BYTES.saturating_sub(self.0.len()) {
            return Err(io::ErrorKind::StorageFull.into());
        }
        self.0.extend_from_slice(data);
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl FakeVfs {
    fn unpack(&mut self, data: &[u8], format: ArchiveFormat) -> Result<()> {
        if data.len() > MAX_BYTES {
            return invalid("fixture exceeds input budget");
        }
        let mut tar = BoundedBytes::default();
        let data = if matches!(format, ArchiveFormat::SevenZip) {
            archive_worker::decode_7z(Cursor::new(data), data.len() as u64, &mut tar)
                .map_err(|_| super::Error::Invalid("7z decode refused"))?;
            if tar.0.len() < 1024 {
                return invalid("7z decoder did not produce TAR");
            }
            tar.0.as_slice()
        } else {
            data
        };
        let mut reader = Cursor::new(data);
        let (records, boundary) = if matches!(format, ArchiveFormat::Zip) {
            index::load(&mut reader, None)?
        } else {
            tar_index::load(&mut reader, data.len() as u64, None)?
        };
        let mut staged = BTreeMap::new();
        let mut budget = MAX_BYTES as u64;
        for record in records {
            if record.dir {
                continue;
            }
            if record.size > budget
                || self.0.contains_key(&record.path)
                || staged.contains_key(&record.path)
            {
                return invalid("fixture exceeds budget or conflicts");
            }
            budget -= record.size;
            let mut bytes = BoundedBytes::default();
            Archive::stream(&mut reader, &record, boundary, 4096, None, &mut bytes)?;
            if bytes.0.len() as u64 != record.size {
                return invalid("extracted member size mismatch");
            }
            staged.insert(record.path, bytes.0);
        }
        self.0.append(&mut staged);
        Ok(())
    }
}

/// Exercise the real decoders with only a bounded memory destination. The
/// oracle detects an early publication on failure and unsafe successful paths.
#[cfg(feature = "archive-fuzz")]
pub fn fuzz_extract(data: &[u8], format: ArchiveFormat) {
    let mut fs = FakeVfs::default();
    fs.0.insert(b"preexisting".to_vec(), b"unchanged".to_vec());
    let original = fs.0.clone();
    if fs.unpack(data, format).is_err() {
        assert_eq!(fs.0, original, "failed extraction published a member");
        return;
    }
    assert_eq!(
        fs.0.get(b"preexisting".as_slice()).map(Vec::as_slice),
        Some(b"unchanged".as_slice()),
        "existing member overwritten"
    );
    let mut bytes = 0usize;
    for (name, value) in &fs.0 {
        assert!(
            !name.contains(&0) && !name.contains(&b'\\') && name.len() <= 4096,
            "noncanonical archive name"
        );
        for part in name.split(|b| *b == b'/') {
            assert!(
                !part.is_empty()
                    && part != b"."
                    && part != b".."
                    && part.len() <= 255
                    && !(part.get(1) == Some(&b':')
                        && part.first().is_some_and(u8::is_ascii_alphabetic)),
                "archive member escaped memory root"
            );
        }
        bytes += value.len();
    }
    assert!(bytes <= MAX_BYTES + b"unchanged".len(), "memory destination exceeded budget");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zip_conflict_never_publishes_earlier_members() -> Test {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for path in ["one", "two"] {
            writer.start_file(path, zip::write::SimpleFileOptions::default())?;
            writer.write_all(path.as_bytes())?;
        }
        let bytes = writer.finish()?.into_inner();
        let mut fs = FakeVfs::default();
        fs.0.insert(b"two".to_vec(), b"old".to_vec());
        let original = fs.0.clone();
        assert!(fs.unpack(&bytes, ArchiveFormat::Zip).is_err(), "occupied member accepted");
        assert_eq!(fs.0, original);
        let mut empty = FakeVfs::default();
        empty.unpack(&bytes, ArchiveFormat::Zip)?;
        assert_eq!(empty.0.len(), 2);
        assert_eq!(empty.0[b"one".as_slice()], b"one");
        assert_eq!(empty.0[b"two".as_slice()], b"two");
        Ok(())
    }

    #[test]
    fn tar_link_refusal_preserves_entire_namespace() -> Test {
        for link in [false, true] {
            let mut builder = tar::Builder::new(Vec::new());
            let mut header = tar::Header::new_gnu();
            header.set_size(4);
            header.set_mode(0o600);
            header.set_cksum();
            builder.append_data(&mut header, "folder/file", b"data".as_slice())?;
            if link {
                let mut symlink = tar::Header::new_gnu();
                symlink.set_entry_type(tar::EntryType::Symlink);
                symlink.set_size(0);
                builder.append_link(&mut symlink, "link", "/etc/passwd")?;
            }
            let mut fs = FakeVfs::default();
            fs.0.insert(b"previous".to_vec(), b"kept".to_vec());
            let mut expected = fs.0.clone();
            let result = fs.unpack(&builder.into_inner()?, ArchiveFormat::Tar);
            if link {
                assert!(result.is_err(), "link accepted");
            } else {
                result?;
                expected.insert(b"folder/file".to_vec(), b"data".to_vec());
            }
            assert_eq!(fs.0, expected);
        }
        Ok(())
    }

    #[test]
    fn seven_zip_refusal_preserves_entire_namespace() -> Test {
        // Synthetic entries; the fixture writer is independent of the worker's TAR adapter.
        let fixture = |name: &str| -> TestBytes {
            let mut writer = sevenz_rust::SevenZWriter::new(Cursor::new(Vec::new()))?;
            writer.set_encrypt_header(false);
            for (path, data) in [("one", b"first".as_slice()), (name, b"second".as_slice())] {
                let mut entry = sevenz_rust::SevenZArchiveEntry::new();
                entry.name = path.to_owned();
                writer.push_archive_entry(entry, Some(Cursor::new(data)))?;
            }
            Ok(writer.finish()?.into_inner())
        };
        type TestBytes = std::result::Result<Vec<u8>, Box<dyn std::error::Error>>;
        let valid = fixture("two")?;
        let mut fs = FakeVfs::default();
        fs.0.insert(b"two".to_vec(), b"old".to_vec());
        let original = fs.0.clone();
        assert!(fs.unpack(&valid, ArchiveFormat::SevenZip).is_err(), "occupied 7z member accepted");
        assert_eq!(fs.0, original, "7z conflict changed destination");
        let unsafe_name = fixture("../outside")?;
        assert!(
            fs.unpack(&unsafe_name, ArchiveFormat::SevenZip).is_err(),
            "escaping 7z member accepted"
        );
        assert_eq!(fs.0, original, "unsafe 7z member changed destination");
        let truncated = valid.get(..valid.len() / 2).ok_or("fixture length")?;
        assert!(fs.unpack(truncated, ArchiveFormat::SevenZip).is_err(), "truncated 7z accepted");
        assert_eq!(fs.0, original, "truncated 7z changed destination");
        let mut empty = FakeVfs::default();
        empty.unpack(&valid, ArchiveFormat::SevenZip)?;
        assert_eq!(empty.0.len(), 2, "7z member count");
        assert_eq!(empty.0.get(b"one".as_slice()).map(Vec::as_slice), Some(b"first".as_slice()));
        assert_eq!(empty.0.get(b"two".as_slice()).map(Vec::as_slice), Some(b"second".as_slice()));
        Ok(())
    }

    #[test]
    fn bounded_sink_refuses_overflow_without_partial_append() -> Test {
        let mut sink = BoundedBytes::default();
        sink.write_all(&vec![1; MAX_BYTES])?;
        assert_eq!(sink.write(&[2]).map_err(|error| error.kind()), Err(io::ErrorKind::StorageFull));
        assert_eq!(sink.0.len(), MAX_BYTES);
        assert!(sink.0.iter().all(|byte| *byte == 1), "refused write altered prior bytes");
        Ok(())
    }
}
