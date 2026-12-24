//! Replay deterministic archive fixtures with no host extraction directory.
use super::{Archive, Result, index, invalid, tar_index};
use std::collections::BTreeMap;
use std::io::{Cursor, Write};

#[derive(Default)]
struct FakeVfs(BTreeMap<Vec<u8>, Vec<u8>>);

impl FakeVfs {
    fn unpack(&mut self, data: &[u8], tar: bool) -> Result<()> {
        let mut reader = Cursor::new(data);
        let (records, boundary) = if tar {
            tar_index::load(&mut reader, data.len() as u64, None)?
        } else {
            index::load(&mut reader, None)?
        };
        let mut staged = BTreeMap::new();
        let mut budget = 1_u64 << 20;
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
            let mut bytes = Vec::new();
            Archive::stream(&mut reader, &record, boundary, 4096, None, &mut bytes)?;
            staged.insert(record.path, bytes);
        }
        self.0.append(&mut staged);
        Ok(())
    }
}

type Test = std::result::Result<(), Box<dyn std::error::Error>>;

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
    assert!(fs.unpack(&bytes, false).is_err(), "occupied member accepted");
    assert_eq!(fs.0, original);
    let mut empty = FakeVfs::default();
    empty.unpack(&bytes, false)?;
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
        let result = fs.unpack(&builder.into_inner()?, true);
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
