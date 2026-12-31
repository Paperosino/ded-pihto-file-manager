//! On-demand checksums of the complete logical byte stream, including holes.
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
    after_block: impl FnMut(usize),
    after_read: impl FnOnce(),
) -> Result<u32, VfsError> {
    const CRC: crc::Crc<u32> = crc::Crc::<u32>::new(&crc::CRC_32_ISCSI);
    let mut digest = CRC.digest();
    read_verified(
        uri,
        Some(expected),
        cx,
        || EntryPath::new(uri.local_bytes())?.open_entry(),
        |bytes| {
            digest.update(bytes);
            Ok(())
        },
        after_block,
        after_read,
    )?;
    Ok(digest.finalize())
}

/// Hash a relative regular file below a previously observed local directory.
/// A manifest never grants authority to follow links or enter another mount.
pub async fn checksum_sha256_at(
    root: Uri,
    directory: LocalIdentity,
    relative: Vec<u8>,
    expected: Option<LocalIdentity>,
    cx: OpContext,
) -> Result<String, VfsError> {
    use sha2::{Digest, Sha256};
    let digest =
        checksum_stream(root, directory, relative, expected, cx, Sha256::new(), |digest, data| {
            digest.update(data);
            Ok(())
        })
        .await?;
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for byte in digest.finalize() {
        write!(hex, "{byte:02x}")
            .map_err(|_| VfsError::InvalidInput("checksum encoding".into()))?;
    }
    Ok(hex)
}

/// Read an explicitly selected UTF-8 checksum list, bounded even when the file grows.
pub async fn checksum_manifest_at(
    root: Uri,
    directory: LocalIdentity,
    relative: Vec<u8>,
    expected: LocalIdentity,
    cx: OpContext,
) -> Result<String, VfsError> {
    let bytes = checksum_stream(
        root,
        directory,
        relative,
        Some(expected),
        cx,
        Vec::new(),
        |bytes, block| {
            if bytes.len() + block.len() > 1024 * 1024 {
                return Err(VfsError::InvalidInput("checksum list too large".into()));
            }
            bytes.extend_from_slice(block);
            Ok(())
        },
    )
    .await?;
    String::from_utf8(bytes).map_err(|_| VfsError::InvalidInput("checksum list encoding".into()))
}

async fn checksum_stream<T: Send + 'static>(
    root: Uri,
    directory: LocalIdentity,
    relative: Vec<u8>,
    expected: Option<LocalIdentity>,
    cx: OpContext,
    mut state: T,
    mut consume: impl FnMut(&mut T, &[u8]) -> Result<(), VfsError> + Send + 'static,
) -> Result<T, VfsError> {
    use rustix::fs::{Mode, OFlags, ResolveFlags};

    if !root.is_local()
        || relative.contains(&0)
        || relative.split(|b| *b == b'/').any(|p| matches!(p, b"" | b"." | b".."))
    {
        return Err(VfsError::InvalidInput("unsafe checksum path".into()));
    }
    crate::blocking::run_read(cx, move |worker| {
        let open = || {
            let parent = crate::namespace::local_entry(
                root.local_bytes(),
                libc::O_PATH | libc::O_DIRECTORY,
            )?
            .ok_or_else(|| std::io::Error::from_raw_os_error(libc::EXDEV))?;
            let stat = sys::stat_at(parent.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)?;
            if !stat.local_identity.is_some_and(|id| directory.matches_observation(id)) {
                return Err(std::io::Error::from_raw_os_error(libc::ESTALE));
            }
            crate::namespace::confined(
                &parent,
                relative.as_slice(),
                OFlags::PATH,
                Mode::empty(),
                ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_XDEV,
            )
            .map(File::from)
            .map_err(std::io::Error::from)
        };
        read_verified(
            &root,
            expected,
            worker,
            open,
            |data| consume(&mut state, data),
            |_| {},
            || {},
        )?;
        Ok(state)
    })
    .await
}

fn read_verified(
    uri: &Uri,
    expected: Option<LocalIdentity>,
    cx: &OpContext,
    open: impl Fn() -> std::io::Result<File>,
    mut consume: impl FnMut(&[u8]) -> Result<(), VfsError>,
    mut after_block: impl FnMut(usize),
    after_read: impl FnOnce(),
) -> Result<(), VfsError> {
    cx.check()?;
    if !uri.is_local() {
        return Err(VfsError::InvalidInput("local file required".into()));
    }
    let error = |e| VfsError::from_io(e, uri);
    let changed = || VfsError::SourceChanged { uri: uri.clone() };
    let pin = open().map_err(error)?;
    let observe = |f: &File| {
        cx.check()?;
        let stat =
            sys::stat_at(f.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh).map_err(error)?;
        if stat.kind != EntryKind::File
            || !stat
                .local_identity
                .is_some_and(|id| expected.is_none_or(|e| e.matches_observation(id)))
        {
            return Err(changed());
        }
        Ok((
            stat.size.ok_or_else(changed)?,
            stat.ctime.ok_or_else(changed)?,
            stat.mtime,
            stat.local_identity,
        ))
    };
    let before = observe(&pin)?;
    cx.check()?;
    let mut file = crate::namespace::reopen_pin(&pin, false).map_err(error)?;
    let mut buf = vec![0; 128 * 1024];
    let mut left = before.0;
    while left > 0 {
        cx.check()?;
        let n = usize::try_from(left).unwrap_or(usize::MAX).min(buf.len());
        let count = file.read(buf.get_mut(..n).ok_or_else(changed)?).map_err(error)?;
        if count == 0 {
            return Err(changed());
        }
        consume(buf.get(..count).ok_or_else(changed)?)?;
        left -= count as u64;
        after_block(count);
    }
    cx.check()?;
    if file.read(&mut [0u8; 1]).map_err(error)? != 0 {
        return Err(changed());
    }
    after_read();
    cx.check()?;
    let live = open().map_err(error)?;
    if observe(&file)? != before || observe(&live)? != before {
        return Err(changed());
    }
    cx.check()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::ffi::OsStrExt};
    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[tokio::test]
    async fn manifest_is_confined_and_checks_identity() -> TestResult {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("root");
        fs::create_dir_all(root.join("sub"))?;
        fs::write(root.join("sub/input"), b"abc")?;
        fs::write(temp.path().join("outside"), b"abc")?;
        std::os::unix::fs::symlink("../outside", root.join("link"))?;
        std::os::unix::fs::symlink("..", root.join("escape"))?;
        let uri = Uri::from_absolute_bytes(root.as_os_str().as_bytes())?;
        let id = EntryPath::new(uri.local_bytes())?
            .observe(Follow::NoFollow, StatSync::Refresh)?
            .local_identity
            .ok_or("directory")?;
        let cx = OpContext::new(hics_fm_core::DirGeneration(1));
        let hash = |path: &str, expected| {
            checksum_sha256_at(uri.clone(), id, path.as_bytes().to_vec(), expected, cx.child())
        };
        assert_eq!(
            hash("sub/input", None).await?,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            "SHA-256 of abc"
        );
        for name in [
            "../outside",
            "link",
            "escape/outside",
            "/outside",
            "sub/../link",
            "sub",
            "sub//input",
            "missing",
        ] {
            assert!(hash(name, None).await.is_err(), "refuse {name}");
        }
        assert!(hash("sub/input", Some(id)).await.is_err(), "wrong file identity");
        fs::rename(&root, temp.path().join("old"))?;
        fs::create_dir_all(root.join("sub"))?;
        fs::write(root.join("sub/input"), b"abc")?;
        assert!(hash("sub/input", None).await.is_err(), "replaced parent");
        Ok(())
    }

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
