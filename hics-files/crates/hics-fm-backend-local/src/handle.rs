//! Positional reads pin the original file, including across path replacement.
use crate::blocking;
use hics_fm_core::Uri;
use hics_fm_vfs::{FileHandle, OpContext, ReadRequest, ReadSource, VfsError};
use std::{fs::File, os::unix::fs::FileExt, sync::Arc};

const OPEN_FLAGS: i32 = libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY;

struct LocalFile(Arc<File>, Uri, bool);

impl ReadSource for LocalFile {
    fn read_at(&self, offset: u64, length: usize, cx: OpContext) -> ReadRequest {
        let file = self.0.clone();
        let uri = self.1.clone();
        if self.2 {
            return crate::mounted_read::read(file, uri, offset, length, bounded(cx));
        }
        blocking::run(bounded(cx), move || {
            let mut data = vec![0; length];
            let n = file.read_at(&mut data, offset).map_err(|e| VfsError::from_io(e, &uri))?;
            data.truncate(n);
            Ok(data)
        })
    }
}

// A file URI may refer to a stalled NFS/FUSE mount. Include queue time
// in the per-open and per-read budget without extending caller deadlines.
pub(super) fn bounded(mut cx: OpContext) -> OpContext {
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(10);
    cx.deadline = Some(cx.deadline.map_or(limit, |at| at.min(limit)));
    cx
}

#[must_use = "handle the opened resource or propagate the failure"]
pub(super) fn open(uri: Uri, cx: OpContext) -> hics_fm_vfs::OpenRequest {
    let cx = bounded(cx);
    hics_fm_vfs::boxed_request(async move {
        let target = uri.clone();
        let opened = blocking::run_read(cx.child(), move |worker| {
            if crate::mounted_read::isolate(std::slice::from_ref(&target)) {
                return Ok(None);
            }
            worker.check()?;
            let Some(file) = crate::namespace::local_entry(target.local_bytes(), OPEN_FLAGS)
                .map_err(|e| open_error(e, &target))?
            else {
                return Ok(None);
            };
            let file = checked_file(file).map_err(|e| open_error(e, &target))?;
            worker.check()?;
            let remote = crate::mounted_read::remote(&file);
            Ok(Some((file, remote)))
        })
        .await?;
        let (file, remote) = match opened {
            Some(pair) => pair,
            None => (crate::mounted_read::open_remote(&uri, &cx).await?, true),
        };
        cx.check()?;
        Ok(FileHandle::new(LocalFile(Arc::new(file), uri, remote)))
    })
}

pub(super) fn open_file(path: &[u8]) -> std::io::Result<File> {
    checked_file(crate::namespace::entry(path, OPEN_FLAGS)?)
}

fn checked_file(file: File) -> std::io::Result<File> {
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        let errno = if metadata.is_dir() { libc::EISDIR } else { libc::EOPNOTSUPP };
        return Err(std::io::Error::from_raw_os_error(errno));
    }
    Ok(file)
}

pub(super) fn open_error(error: std::io::Error, uri: &Uri) -> VfsError {
    if matches!(error.raw_os_error(), Some(libc::EISDIR | libc::EOPNOTSUPP)) {
        VfsError::Unsupported { op: "open_read", scheme: "file" }
    } else {
        VfsError::from_io(error, uri)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[tokio::test]
    async fn stalled_read_times_out_before_worker_returns() -> Result<(), Box<dyn std::error::Error>>
    {
        let parent = OpContext::new(hics_fm_core::DirGeneration(1));
        let (started, entered) = tokio::sync::oneshot::channel();
        let (release, wait) = std::sync::mpsc::channel();
        let mut job = blocking::run(bounded(parent.child()), move || {
            started.send(()).map_err(|()| VfsError::Worker("missing observer".into()))?;
            wait.recv().map_err(|e| VfsError::Worker(e.to_string()))
        });
        tokio::select! {
            _ = &mut job => return Err("worker completed before release".into()),
            signal = entered => signal?,
        }
        tokio::time::pause();
        tokio::time::advance(Duration::from_secs(11)).await;
        let result = tokio::select! {
            biased;
            result = job => result,
            () = std::future::ready(()) => return Err("missing timeout".into()),
        };
        release.send(())?;
        assert!(
            matches!(result, Err(VfsError::Timeout)),
            "a stalled read must time out before the worker returns"
        );
        parent.check()?;
        Ok(())
    }

    #[tokio::test]
    async fn earlier_deadline_and_cancellation_survive_read_limit() {
        let mut parent = OpContext::new(hics_fm_core::DirGeneration(1));
        parent.deadline = Some(Instant::now());
        let child = bounded(parent.child());
        assert_eq!(child.deadline, parent.deadline);
        assert!(
            matches!(blocking::run(child, || Ok(())).await, Err(VfsError::Timeout)),
            "the read limit must preserve the earlier parent deadline"
        );
        parent.cancellation.cancel();
        assert!(
            matches!(blocking::run(bounded(parent), || Ok(())).await, Err(VfsError::Cancelled)),
            "the bounded read must inherit parent cancellation"
        );
    }
}
