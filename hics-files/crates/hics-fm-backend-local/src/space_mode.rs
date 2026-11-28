//! Measuring the target filesystem before a copy, so the mode can be chosen
//! (docs/spec/07-file-operations.md §7.1, REQ-OPS-944/953).
//!
//! The decision itself lives in `hics_fm_core::copy_space`, which needs no filesystem and is
//! tested against plain numbers. This module only supplies those numbers.
use hics_fm_core::{ModeDecision, choose_mode, needed_bytes};
use hics_fm_vfs::{OpContext, VfsBackend as _};

/// Decide how a copy of `size` bytes into `target` may run.
///
/// A failed measurement yields a decision rather than an error: "the free space is unknown"
/// is a real answer, and it pushes the operation to the marked direct path instead of letting
/// it claim safety it cannot demonstrate (REQ-OPS-953).
pub(crate) async fn decide_for(
    target: &hics_fm_core::Uri,
    size: u64,
    context: &OpContext,
) -> ModeDecision {
    let backend = crate::LocalBackend;
    // The space is measured for the directory the file lands in: that is the filesystem the
    // copy actually writes to.
    let directory = parent_uri(target);
    let space = backend.filesystem_space(&directory, context.child()).await.ok();
    let (available, total) = match space {
        Some(space) => (Some(space.available_bytes), space.total_bytes),
        None => (None, 0),
    };
    let needed = needed_bytes(u128::from(size), space.map_or(0, |s| s.allocation_unit));
    choose_mode(needed, available, total)
}

/// The directory a file URI lives in.
fn parent_uri(uri: &hics_fm_core::Uri) -> hics_fm_core::Uri {
    let bytes = uri.local_bytes();
    let end = bytes.iter().rposition(|byte| *byte == b'/').filter(|index| *index > 0).unwrap_or(0);
    hics_fm_core::Uri::from_absolute_bytes(&bytes[..end.max(1)]).unwrap_or_else(|_| uri.clone())
}
