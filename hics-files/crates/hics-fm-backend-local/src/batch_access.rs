//! batch access module for src.
use hics_fm_core::Uri;
use hics_fm_vfs::OpContext;
use rustix::fs::{Access, AtFlags, CWD, accessat};
use std::os::unix::ffi::OsStrExt;

/// Advisory admission only. Copy still pins and verifies each source.
pub async fn batch_readable(sources: Vec<Uri>, context: OpContext) -> bool {
    crate::blocking::run(context, move || {
        Ok(sources.iter().all(|source| {
            source.is_local()
                && accessat(
                    CWD,
                    std::ffi::OsStr::from_bytes(source.local_bytes()),
                    Access::READ_OK,
                    AtFlags::EACCESS | AtFlags::SYMLINK_NOFOLLOW,
                )
                .is_ok()
        }))
    })
    .await
    .unwrap_or(false)
}
