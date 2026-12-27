//! Keep caller-specific admission errors alongside filesystem errors.
use super::Result;
use rustix::fs::RenameFlags;
use std::fs::File;

pub(super) fn publish(
    parent: &File,
    leaf: &str,
    data: &[u8],
    admit: impl FnOnce() -> Result<RenameFlags>,
) -> Result<()> {
    hics_fm_vfs::publication::publish(parent, leaf, data, admit)
}
