//! Positional reads pin the original file, including across path replacement.
use crate::blocking;
use hics_fm_core::Uri;
use hics_fm_vfs::{FileHandle, OpContext, ReadRequest, ReadSource, VfsError};
use std::{fs::File, os::unix::fs::FileExt, sync::Arc};

struct LocalFile(Arc<File>, Uri);

#[must_use = "handle the opened resource or propagate the failure"]
pub(super) fn open(uri: Uri, cx: OpContext) -> hics_fm_vfs::OpenRequest {
    blocking::run(cx, move || {
        let file = crate::namespace::entry(
            uri.local_bytes(),
            libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY,
        )
        .map_err(|e| VfsError::from_io(e, &uri))?;
        if !file.metadata().map_err(|e| VfsError::from_io(e, &uri))?.is_file() {
            return Err(VfsError::Unsupported { op: "open_read", scheme: "file" });
        }
        Ok(FileHandle::new(LocalFile(Arc::new(file), uri)))
    })
}

impl ReadSource for LocalFile {
    fn read_at(&self, offset: u64, length: usize, cx: OpContext) -> ReadRequest {
        let file = self.0.clone();
        let uri = self.1.clone();
        blocking::run(cx, move || {
            let mut data = vec![0; length];
            let n = file.read_at(&mut data, offset).map_err(|e| VfsError::from_io(e, &uri))?;
            data.truncate(n);
            Ok(data)
        })
    }
}
