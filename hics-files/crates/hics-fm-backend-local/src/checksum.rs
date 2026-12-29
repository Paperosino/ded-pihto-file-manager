//! On-demand CRC32C of the complete logical byte stream, including holes.
use crate::{metadata::EntryPath, sys};
use hics_fm_core::Uri;
use hics_fm_vfs::{EntryKind, Follow, LocalIdentity, OpContext, StatSync, VfsError};
use std::{fs::File, io::Read, os::fd::AsRawFd};

/// Compute only on explicit request. Never reopen a user pathname for reading.
pub async fn checksum_crc32c(
    uri: Uri,
    expected: LocalIdentity,
    cx: OpContext,
) -> Result<u32, VfsError> {
    crate::blocking::run_read(cx, move |worker| compute(&uri, expected, worker, |_| {}, || {}))
        .await
}

fn compute(
    uri: &Uri,
    expected: LocalIdentity,
    cx: &OpContext,
    mut after_block: impl FnMut(usize),
    after_read: impl FnOnce(),
) -> Result<u32, VfsError> {
    cx.check()?;
    if !uri.is_local() {
        return Err(VfsError::InvalidInput("local file required".into()));
    }
    let error = |e| VfsError::from_io(e, uri);
    let changed = || VfsError::SourceChanged { uri: uri.clone() };
    let path = EntryPath::new(uri.local_bytes()).map_err(error)?;
    let pin = path.open_entry().map_err(error)?;
    let observe = |f: &File| {
        cx.check()?;
        let stat =
            sys::stat_at(f.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh).map_err(error)?;
        if stat.kind != EntryKind::File
            || !stat.local_identity.is_some_and(|id| expected.matches_observation(id))
        {
            return Err(changed());
        }
        Ok((stat.size.ok_or_else(changed)?, stat.ctime.ok_or_else(changed)?, stat.mtime))
    };
    let before = observe(&pin)?;
    cx.check()?;
    let mut file = crate::namespace::reopen_pin(&pin, false).map_err(error)?;
    const CRC: crc::Crc<u32> = crc::Crc::<u32>::new(&crc::CRC_32_ISCSI);
    let mut digest = CRC.digest();
    let mut buf = vec![0; 128 * 1024];
    let mut left = before.0;
    while left > 0 {
        cx.check()?;
        let n = usize::try_from(left).unwrap_or(usize::MAX).min(buf.len());
        let count = file.read(buf.get_mut(..n).ok_or_else(changed)?).map_err(error)?;
        if count == 0 {
            return Err(changed());
        }
        digest.update(buf.get(..count).ok_or_else(changed)?);
        left -= count as u64;
        after_block(count);
    }
    cx.check()?;
    if file.read(&mut [0u8; 1]).map_err(error)? != 0 {
        return Err(changed());
    }
    after_read();
    cx.check()?;
    let live = EntryPath::new(uri.local_bytes()).map_err(error)?.open_entry().map_err(error)?;
    if observe(&file)? != before || observe(&live)? != before {
        return Err(changed());
    }
    cx.check()?;
    Ok(digest.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::ffi::OsStrExt};
    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn known_vectors_and_cancelled_read() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("input");
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        let cx = OpContext::new(hics_fm_core::DirGeneration(1));
        for (data, expected) in [("", 0), ("123456789", 0xe3069283)] {
            fs::write(&path, data)?;
            let id = EntryPath::new(uri.local_bytes())?
                .observe(Follow::NoFollow, StatSync::Refresh)?
                .local_identity
                .ok_or("identity")?;
            assert_eq!(compute(&uri, id, &cx, |_| {}, || {})?, expected, "CRC32C {data}");
            let stop = OpContext::new(hics_fm_core::DirGeneration(1));
            stop.cancellation.cancel();
            assert!(
                matches!(compute(&uri, id, &stop, |_| {}, || {}), Err(VfsError::Cancelled)),
                "cancelled before reading"
            );
            assert_eq!(fs::read(&path)?, data.as_bytes());
        }
        let data = vec![0x5a; 256 * 1024];
        fs::write(&path, &data)?;
        let id = EntryPath::new(uri.local_bytes())?
            .observe(Follow::NoFollow, StatSync::Refresh)?
            .local_identity
            .ok_or("identity")?;
        let mut blocks = Vec::new();
        let stop = cx.child();
        let result = compute(
            &uri,
            id,
            &stop,
            |count| {
                blocks.push(count);
                stop.cancellation.cancel();
            },
            || {},
        );
        assert!(matches!(result, Err(VfsError::Cancelled)), "mid-stream: {result:?}");
        assert_eq!(blocks, [128 * 1024], "read past first block after cancellation");
        assert!(cx.check().is_ok(), "child cancellation escaped to parent");
        assert_eq!(
            compute(&uri, id, &cx, |_| {}, || {})?,
            crc::Crc::<u32>::new(&crc::CRC_32_ISCSI).checksum(&data),
            "uncancelled control must include both blocks"
        );
        Ok(())
    }

    #[test]
    fn replacement_and_symlink_are_rejected() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("input");
        fs::write(&path, b"original")?;
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        let cx = OpContext::new(hics_fm_core::DirGeneration(1));
        let id = EntryPath::new(uri.local_bytes())?
            .observe(Follow::NoFollow, StatSync::Refresh)?
            .local_identity
            .ok_or("identity")?;
        let saved = dir.path().join("saved");
        let outcome = compute(
            &uri,
            id,
            &cx,
            |_| {},
            || {
                assert!(fs::rename(&path, &saved).is_ok(), "retain inode");
                assert!(fs::write(&path, b"replaced").is_ok(), "replace with same size");
            },
        );
        assert!(
            matches!(outcome, Err(VfsError::SourceChanged { .. })),
            "replacement cannot inherit digest"
        );
        fs::remove_file(&path)?;
        std::os::unix::fs::symlink(&saved, &path)?;
        assert!(
            matches!(compute(&uri, id, &cx, |_| {}, || {}), Err(VfsError::SourceChanged { .. })),
            "never follow substituted link"
        );
        Ok(())
    }
}
