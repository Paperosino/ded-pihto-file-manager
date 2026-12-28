//! Descriptor-based filesystem space, admitted on the shared blocking pool.
use hics_fm_core::Uri;
use hics_fm_vfs::{FilesystemSpace, OpContext, VfsError};
#[cfg(test)]
use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
use std::{future::Future, os::fd::AsRawFd, pin::Pin};

pub(super) const WIRE_BYTES: usize = 5 * size_of::<u64>();

const DIRECTORY_FLAGS: i32 = libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW;

enum Measurement {
    Ready(FilesystemSpace),
    Named(Uri),
    Mounted(std::sync::Arc<std::fs::File>, Uri),
}

pub(crate) fn query(
    uri: Uri,
    context: OpContext,
) -> Pin<Box<dyn Future<Output = Result<FilesystemSpace, VfsError>> + Send + Sync>> {
    let shared =
        context.batch_directory.as_ref().filter(|(dir, _)| dir == &uri).map(|(_, fd)| fd.clone());
    let context = crate::handle::bounded(context);
    let lookup = crate::blocking::run_read(context.child(), move |worker| {
        let directory = if let Some(fd) = shared {
            fd
        } else {
            if crate::mounted_read::isolate(std::slice::from_ref(&uri)) {
                return Ok(Measurement::Named(uri));
            }
            worker.check()?;
            let Some(file) = directory_path(uri.local_bytes())
                .and_then(|path| crate::namespace::local_entry(path, DIRECTORY_FLAGS))
                .map_err(|error| VfsError::from_io(error, &uri))?
            else {
                return Ok(Measurement::Named(uri));
            };
            std::sync::Arc::new(file)
        };
        worker.check()?;
        if crate::mounted_read::remote(&directory) {
            return Ok(Measurement::Mounted(directory, uri));
        }
        worker.check()?;
        let values =
            sample(directory.as_raw_fd(), true).map_err(|error| VfsError::from_io(error, &uri))?;
        decode(values).map(Measurement::Ready)
    });
    hics_fm_vfs::boxed_request(async move {
        match lookup.await? {
            Measurement::Ready(value) => Ok(value),
            Measurement::Named(uri) => {
                let bytes = crate::mounted_read::space_path(&uri, &context).await?;
                from_wire(&bytes)
            },
            Measurement::Mounted(directory, uri) => {
                let bytes = crate::mounted_read::space(directory, uri, context).await?;
                from_wire(&bytes)
            },
        }
    })
}

fn directory_path(path: &[u8]) -> std::io::Result<&[u8]> {
    // Remove trailing separators so O_NOFOLLOW also protects "link/".
    let end = path.iter().rposition(|byte| *byte != b'/').map_or(1, |index| index + 1);
    path.get(..end).ok_or_else(|| std::io::ErrorKind::InvalidInput.into())
}

pub(super) fn open_directory(path: &[u8]) -> std::io::Result<std::fs::File> {
    crate::namespace::entry(directory_path(path)?, DIRECTORY_FLAGS)
}

fn from_wire(bytes: &[u8]) -> Result<FilesystemSpace, VfsError> {
    let bad = || VfsError::InvalidInput("invalid space response".into());
    if bytes.len() != WIRE_BYTES {
        return Err(bad());
    }
    let mut values = [0; 5];
    for (out, word) in values.iter_mut().zip(bytes.chunks_exact(8)) {
        *out = u64::from_le_bytes(word.try_into().map_err(|_| bad())?);
    }
    decode(values)
}

pub(super) fn sample(fd: std::os::fd::RawFd, names: bool) -> std::io::Result<[u64; 5]> {
    let native = crate::sys::statvfs_at(fd)?;
    let names = if names {
        crate::sys::name_limit(fd).unwrap_or(native.f_namemax)
    } else {
        native.f_namemax
    };
    Ok([native.f_frsize, native.f_bavail, native.f_blocks, native.f_flag, names])
}

/// Synchronous only inside a bounded worker. Always measure fresh capacity.
/// Copy admission needs no fpathconf(_PC_NAME_MAX), which can issue another
/// statfs per file. Public queries still prefer that directory-specific limit.
pub(crate) fn measured(directory: &std::fs::File, uri: &Uri) -> Result<FilesystemSpace, VfsError> {
    decode(sample(directory.as_raw_fd(), false).map_err(|error| VfsError::from_io(error, uri))?)
}

fn decode([unit, available, total, flags, names]: [u64; 5]) -> Result<FilesystemSpace, VfsError> {
    if unit == 0 {
        return Err(VfsError::InvalidInput("filesystem returned zero allocation unit".into()));
    }
    if available > total {
        return Err(VfsError::InvalidInput(
            "filesystem returned inconsistent space counters".into(),
        ));
    }
    Ok(FilesystemSpace {
        available_bytes: u128::from(available) * u128::from(unit),
        total_bytes: u128::from(total) * u128::from(unit),
        allocation_unit: unit,
        read_only: flags & libc::ST_RDONLY != 0,
        max_name_bytes: (names > 0).then_some(names),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::DirGeneration;

    #[test]
    fn space_response_requires_exact_shape_and_valid_counts() -> Result<(), hics_fm_vfs::VfsError> {
        let wire: Vec<_> =
            [4096_u64, 5, 7, libc::ST_RDONLY, 255].into_iter().flat_map(u64::to_le_bytes).collect();
        let reply = super::from_wire(&wire)?;
        assert_eq!(reply.available_bytes, 20_480);
        assert!(reply.read_only, "the decoded space response must preserve ST_RDONLY");
        assert_eq!(reply.max_name_bytes, Some(255));
        assert!(super::from_wire(&[0; 39]).is_err(), "a truncated space response must be rejected");
        assert!(
            super::from_wire(&[0; 41]).is_err(),
            "a space response with trailing bytes must be rejected"
        );
        assert!(
            super::decode([0, 5, 7, 0, 255]).is_err(),
            "the filesystem fragment size must be nonzero"
        );
        assert!(
            super::decode([4096, 8, 7, 0, 255]).is_err(),
            "available blocks must not exceed total blocks"
        );
        Ok(())
    }

    #[tokio::test]
    async fn directory_space_handles_raw_names_and_refuses_leaf_links_and_cancel()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join(OsStr::from_bytes(b"raw-\xff"));
        std::fs::create_dir(&path)?;
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        let result = query(uri.clone(), OpContext::new(DirGeneration(1))).await?;
        assert!(
            result.allocation_unit > 0,
            "allocation unit must be positive, got {}",
            result.allocation_unit
        );
        assert!(result.total_bytes > 0, "filesystem reported zero capacity for the test directory");
        assert!(
            result.available_bytes <= result.total_bytes,
            "available {} exceeds capacity {}",
            result.available_bytes,
            result.total_bytes
        );
        let link = temp.path().join("link");
        std::os::unix::fs::symlink(&path, &link)?;
        for path in [link.clone(), link.join("")] {
            let link_uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
            assert!(
                query(link_uri, OpContext::new(DirGeneration(2))).await.is_err(),
                "space query must refuse the symlink rather than following it"
            );
        }
        let file = temp.path().join("file");
        std::fs::write(&file, b"data")?;
        assert!(
            query(
                Uri::from_absolute_bytes(file.as_os_str().as_bytes())?,
                OpContext::new(DirGeneration(3))
            )
            .await
            .is_err(),
            "regular file {file:?} incorrectly accepted as a directory"
        );
        let context = OpContext::new(DirGeneration(4));
        context.cancellation.cancel();
        assert!(
            matches!(query(uri, context).await, Err(VfsError::Cancelled)),
            "pre-cancelled space query must return Cancelled"
        );
        assert_eq!(std::fs::read(temp.path().join("file"))?, b"data");
        assert_eq!(std::fs::read_link(link)?, path);
        Ok(())
    }
}
