//! Descriptor-based filesystem space, admitted on the shared blocking pool.
use hics_fm_core::Uri;
use hics_fm_vfs::{FilesystemSpace, OpContext, VfsError};
#[cfg(test)]
use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
use std::{future::Future, os::fd::AsRawFd, pin::Pin};

pub(crate) fn query(
    uri: Uri,
    context: OpContext,
) -> Pin<Box<dyn Future<Output = Result<FilesystemSpace, VfsError>> + Send + Sync>> {
    let shared =
        context.batch_directory.as_ref().filter(|(dir, _)| dir == &uri).map(|(_, fd)| fd.clone());
    crate::blocking::run(context, move || {
        // Remove trailing separators so O_NOFOLLOW also protects "link/".
        let path = uri.local_bytes();
        let end = path.iter().rposition(|byte| *byte != b'/').map_or(1, |index| index + 1);
        let directory = if let Some(fd) = shared {
            fd
        } else {
            std::sync::Arc::new(
                crate::namespace::entry(
                    path.get(..end)
                        .ok_or_else(|| VfsError::InvalidInput("invalid directory path".into()))?,
                    libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW,
                )
                .map_err(|error| VfsError::from_io(error, &uri))?,
            )
        };
        let mut space = measured(&directory, &uri)?;
        space.max_name_bytes =
            crate::sys::name_limit(directory.as_raw_fd()).or(space.max_name_bytes);
        Ok(space)
    })
}

/// Synchronous only inside a bounded worker. Always measure fresh capacity.
/// Copy admission needs no fpathconf(_PC_NAME_MAX), which can issue another
/// statfs per file. Public queries still prefer that directory-specific limit.
pub(crate) fn measured(directory: &std::fs::File, uri: &Uri) -> Result<FilesystemSpace, VfsError> {
    // The unsafe call lives in `sys` (REQ-ENG-006).
    let native = crate::sys::statvfs_at(directory.as_raw_fd())
        .map_err(|error| VfsError::from_io(error, uri))?;
    if native.f_frsize == 0 {
        return Err(VfsError::InvalidInput("filesystem returned zero allocation unit".into()));
    }
    if native.f_bavail > native.f_blocks {
        return Err(VfsError::InvalidInput(
            "filesystem returned inconsistent space counters".into(),
        ));
    }
    Ok(FilesystemSpace {
        available_bytes: u128::from(native.f_bavail) * u128::from(native.f_frsize),
        total_bytes: u128::from(native.f_blocks) * u128::from(native.f_frsize),
        allocation_unit: native.f_frsize,
        read_only: native.f_flag & libc::ST_RDONLY != 0,
        max_name_bytes: (native.f_namemax > 0).then_some(native.f_namemax),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::DirGeneration;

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
