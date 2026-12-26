//! Advisory copy admission. Publication still pins and verifies each source.
use hics_fm_core::Uri;
use hics_fm_vfs::{CopyFileOptions, OpContext};
use rustix::fs::{Access, AtFlags, Mode, OFlags, accessat};
use std::fs::File;

fn readable<'a>(mut sources: impl Iterator<Item = &'a Uri>) -> bool {
    let Some(first) = sources.next() else { return false };
    let Ok(root) = crate::namespace::open(b"/", first) else { return false };
    let mut previous = None;
    for source in std::iter::once(first).chain(sources) {
        let Ok((parent, name)) = crate::namespace::split(source) else { return false };
        if !source.is_local() {
            return false;
        }
        // Reuse a pinned parent for adjacent siblings. Never use an absolute
        // accessat path, which would ignore the supplied directory descriptor.
        if previous.as_ref().is_none_or(|(path, _)| *path != parent) {
            let Some(relative) = parent.strip_prefix(b"/") else { return false };
            let relative = if relative.is_empty() { b".".as_slice() } else { relative };
            let Ok(fd) = crate::namespace::beneath(
                &root,
                relative,
                OFlags::PATH | OFlags::DIRECTORY,
                Mode::empty(),
            ) else {
                return false;
            };
            previous = Some((parent, File::from(fd)));
        }
        let Some((_, dir)) = &previous else { return false };
        let Ok(fd) = crate::namespace::beneath(
            dir,
            name.as_c_str(),
            OFlags::PATH | OFlags::NOFOLLOW,
            Mode::empty(),
        ) else {
            return false;
        };
        if !File::from(fd).metadata().is_ok_and(|meta| meta.is_file())
            || accessat(
                dir,
                name.as_c_str(),
                Access::READ_OK,
                AtFlags::EACCESS | AtFlags::SYMLINK_NOFOLLOW,
            )
            .is_err()
        {
            return false;
        }
    }
    true
}

/// Check a list of independent regular files without opening file contents.
pub async fn batch_readable(sources: Vec<Uri>, context: OpContext) -> bool {
    crate::blocking::run(context, move || Ok(readable(sources.iter()))).await.unwrap_or(false)
}

type Request = (Uri, Uri, CopyFileOptions, u64);

/// Return the original request allocation after worker admission. A decline
/// leaves the caller's captured selection intact for conflict handling.
pub async fn readable_copy_window(
    requests: Vec<Request>,
    context: OpContext,
) -> Option<Vec<Request>> {
    if !(2..=64).contains(&requests.len()) {
        return None;
    }
    crate::blocking::run(context, move || {
        Ok(readable(requests.iter().map(|request| &request.0)).then_some(requests))
    })
    .await
    .ok()
    .flatten()
}
