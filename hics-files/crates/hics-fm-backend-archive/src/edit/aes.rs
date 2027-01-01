//! WinZip AE-2 creation, with encryption and authentication delegated to zip.
mod tree;
use super::*;
use hics_fm_vfs::LocalIdentity;
use std::{os::unix::fs::FileExt, path::PathBuf};
pub use tree::AesPlan;

/// Create an AES-256 ZIP from selected regular files. Member names remain public.
pub fn create_aes_zip(
    target: &Path,
    sources: &[PathBuf],
    identities: &[LocalIdentity],
    password: &str,
    ctx: &OpContext,
) -> Result<()> {
    if target.extension() != Some(OsStr::new("zip"))
        || sources.is_empty()
        || sources.len() != identities.len()
        || u64::try_from(sources.len())? > crate::MAX_ARCHIVE_CONFIGURED_ENTRIES
        || password.is_empty()
        || password.len() > 64 * 1024
    {
        return Err("invalid encrypted ZIP request".into());
    }
    AesPlan::scan(sources, identities, ctx)?.create(target, password, 0, ctx)
}

pub(super) fn write(
    file: &mut File,
    tree: &AesPlan,
    password: &str,
    level: u8,
    ctx: &OpContext,
) -> Result<()> {
    let mut store = BTreeSet::new();
    for attempt in 0..2 {
        file.rewind()?;
        file.set_len(0)?;
        let output = Checked(&mut *file, ctx);
        let mut out = ZipWriter::new(io::BufWriter::with_capacity(crate::DEFAULT_CHUNK, output));
        tree.write_entries(&mut out, password, level, &store, ctx)?;
        out.finish()?.flush()?;
        ctx.check()?;
        file.rewind()?;
        let mut archive = zip::ZipArchive::new(io::BufReader::new(&*file))?;
        if archive.len() != tree.count() {
            return Err("encrypted ZIP member count mismatch".into());
        }
        let mut retry = false;
        for i in 0..archive.len() {
            ctx.check()?;
            let item = archive.by_index_raw(i)?;
            if item.is_dir() {
                continue;
            }
            let stored = item.compression() == zip::CompressionMethod::Stored;
            let size = item.compressed_size().checked_sub(28).ok_or("short AES payload")?;
            if stored && size != item.size() {
                return Err("incorrect AES-256 payload length".into());
            }
            // A highly compressible member must still pass the ordinary reader's ratio gate.
            if !stored && item.size() > 0 && item.size() >= size.saturating_mul(100) {
                store.insert(i);
                retry = true;
            }
            normalize(file, item.header_start(), false, stored)?;
            normalize(file, item.central_header_start(), true, stored)?;
        }
        if !retry {
            return tree.verify(ctx);
        }
        if attempt != 0 {
            return Err("excessive expansion ratio".into());
        }
    }
    Err("encrypted ZIP not completed".into())
}

// zip 9 chooses AE-1 from 20 bytes onward. AE-2 uses the same authenticated
// payload but suppresses the plaintext CRC in BOTH headers. Refuse an unfamiliar
// writer layout instead of publishing mixed metadata or touching member data.
fn normalize(file: &File, offset: u64, central: bool, stored: bool) -> Result<()> {
    use index::word;
    let (signature, fixed, flags) =
        if central { (b"PK\x01\x02", 46, 8) } else { (b"PK\x03\x04", 30, 6) };
    let mut header = [0; 46];
    let header = header.get_mut(..fixed).ok_or("invalid ZIP header length")?;
    file.read_exact_at(header, offset)?;
    if !header.starts_with(signature)
        || word(header, flags)? & 9 != 1
        || word(header, flags + 2)? != 99
    {
        return Err("unexpected encrypted ZIP header".into());
    }
    let start = offset + u64::try_from(fixed)? + u64::from(word(header, flags + 20)?);
    let mut extra = vec![0; usize::from(word(header, flags + 22)?)];
    file.read_exact_at(&mut extra, start)?;
    let mut version = None;
    let mut i = 0;
    while i < extra.len() {
        let kind = word(&extra, i)?;
        let len = usize::from(word(&extra, i + 2)?);
        i += 4;
        let field = extra.get(i..i + len).ok_or("short ZIP extra field")?;
        if kind == 0x9901 {
            if version.is_some()
                || !matches!(word(field, 0)?, 1 | 2)
                || field.get(2..) != Some([b'A', b'E', 3, if stored { 0 } else { 8 }, 0].as_slice())
            {
                return Err("unexpected AES metadata".into());
            }
            version = Some(start + u64::try_from(i)?);
        }
        i += len;
    }
    file.write_all_at(&2_u16.to_le_bytes(), version.ok_or("missing AES metadata")?)?;
    file.write_all_at(&[0; 4], offset + u64::try_from(flags + 8)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::DirGeneration;
    use std::fs as disk;

    pub(super) fn identity(path: &Path) -> Result<LocalIdentity> {
        let m = disk::metadata(path)?;
        Ok(LocalIdentity {
            device_major: fs::major(m.dev()),
            device_minor: fs::minor(m.dev()),
            inode: m.ino(),
            mount_id: None,
            birth: None,
        })
    }

    #[test]
    fn encrypted_zip_round_trip_and_collision() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let target = dir.path().join("archive.zip");
        let ctx = OpContext::new(DirGeneration(1));
        let paths = ["empty", "small", "large"].map(|name| dir.path().join(name));
        let data = [vec![], vec![1; 19], vec![2; 65_537]];
        for (path, payload) in paths.iter().zip(&data) {
            disk::write(path, payload)?;
        }
        let ids = paths.iter().map(|p| identity(p)).collect::<Result<Vec<_>>>()?;
        let create = || create_aes_zip(&target, &paths, &ids, "тест", &ctx);
        create()?;
        let bytes = disk::read(&target)?;
        assert!(create().is_err(), "must not overwrite the first encrypted ZIP");
        assert_eq!(disk::read(&target)?, bytes, "collision changed original");
        let mut archive = zip::ZipArchive::new(io::Cursor::new(&bytes))?;
        assert_eq!(archive.len(), 3);
        for (i, payload) in data.iter().enumerate() {
            assert!(archive.by_index(i).is_err(), "unencrypted ZIP member");
            let mut item = archive.by_index_decrypt(i, "тест".as_bytes())?;
            assert_eq!(item.crc32(), 0, "AE-2 must suppress the plaintext CRC");
            for (offset, fixed, crc) in
                [(item.header_start(), 30, 14), (item.central_header_start(), 46, 16)]
            {
                let base = usize::try_from(offset)?;
                assert_eq!(&bytes[base + crc..base + crc + 4], &[0; 4]);
                let extra = base + fixed + item.name_raw().len();
                assert_eq!(&bytes[extra..extra + 11], b"\x01\x99\x07\0\x02\0AE\x03\0\0");
            }
            let mut plain = Vec::new();
            item.read_to_end(&mut plain)?;
            assert_eq!(&plain, payload, "decryption did not recover member {i}");
        }
        Ok(())
    }

    #[test]
    fn encrypted_zip_refusal_leaves_no_parts() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let target = dir.path().join("archive.zip");
        let ctx = OpContext::new(DirGeneration(1));
        let paths = [dir.path().join("source")];
        disk::write(&paths[0], b"data")?;
        let id = identity(&paths[0])?;
        let create = |id, password: &str| create_aes_zip(&target, &paths, &[id], password, &ctx);
        assert!(create(id, "").is_err(), "empty secret");
        assert!(create(id, &"x".repeat(65_537)).is_err(), "oversized secret");
        assert!(
            create(LocalIdentity { inode: id.inode ^ 1, ..id }, "test").is_err(),
            "changed source"
        );
        ctx.cancellation.cancel();
        assert!(create(id, "test").is_err(), "cancelled request");
        let entries = disk::read_dir(dir.path())?
            .map(|e| e.map(|v| v.path()))
            .collect::<io::Result<Vec<_>>>()?;
        assert_eq!(entries, paths, "refused operation left artifacts");
        Ok(())
    }
}
