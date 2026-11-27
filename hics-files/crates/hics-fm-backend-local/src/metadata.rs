use hics_fm_core::Uri;
use hics_fm_vfs::{Follow, OpContext, StatSync, StatxLike, VfsError};
use std::{
    ffi::OsStr,
    fs::OpenOptions,
    future::Future,
    os::{
        fd::AsRawFd,
        unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    },
    pin::Pin,
};

pub(crate) fn stat(
    uri: Uri,
    follow: Follow,
    sync: StatSync,
    context: OpContext,
) -> Pin<Box<dyn Future<Output = Result<StatxLike, VfsError>> + Send>> {
    crate::blocking::run(context, move || stat_blocking(&uri, follow, sync))
}

fn stat_blocking(uri: &Uri, follow: Follow, sync: StatSync) -> Result<StatxLike, VfsError> {
    let path = uri.local_bytes();
    let split = path
        .iter()
        .rposition(|byte| *byte == b'/')
        .ok_or_else(|| VfsError::InvalidInput("stat requires an absolute path".into()))?;
    let name = &path[split + 1..];
    let (parent, name) = if name.is_empty() {
        (path, b".".as_slice())
    } else {
        (if split == 0 { b"/".as_slice() } else { &path[..split] }, name)
    };
    // O_PATH needs search permission, not read permission on the parent directory.
    let directory = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC)
        .open(OsStr::from_bytes(parent))
        .map_err(|error| VfsError::from_io(error, uri))?;
    super::sys::stat_at(directory.as_raw_fd(), name, follow, sync)
        .map_err(|error| VfsError::from_io(error, uri))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocking::SLOTS as STAT_SLOTS;
    use hics_fm_core::DirGeneration;

    #[tokio::test]
    async fn admission_wait_is_cancellable_without_starting_a_worker()
    -> Result<(), Box<dyn std::error::Error>> {
        let held = STAT_SLOTS.clone().acquire_many_owned(8).await?;
        let uri = Uri::from_absolute_bytes(b"/")?;
        let context = OpContext::new(DirGeneration(1));
        let mut pending = stat(uri.clone(), Follow::NoFollow, StatSync::Cached, context.clone());
        std::future::poll_fn(|cx| {
            assert!(pending.as_mut().poll(cx).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
        context.cancellation.cancel();
        assert!(matches!(pending.await, Err(VfsError::Cancelled)));
        let independent = OpContext::new(DirGeneration(2));
        let mut dropped = stat(uri, Follow::NoFollow, StatSync::Cached, independent.clone());
        std::future::poll_fn(|cx| {
            assert!(dropped.as_mut().poll(cx).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
        drop(dropped);
        assert!(!independent.cancellation.is_cancelled());
        drop(held);
        // Other tests legitimately acquire this shared pool after `held` is released.
        // Reacquiring its full capacity proves our cancelled/dropped requests leaked no permit.
        let recovered = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            STAT_SLOTS.clone().acquire_many_owned(8),
        )
        .await??;
        drop(recovered);
        Ok(())
    }
}
