//! Moving a directory tree to another filesystem (REQ-OPS move, REQ-ENG-008).
//!
//! A rename cannot cross a filesystem boundary, so this path copies the tree into its new
//! home and removes the source. It lives apart from the folder model because it is an
//! operation with its own failure modes — a partially copied tree, a destination that runs
//! out of space, a cancellation in the middle — and because the model source had grown past
//! the size the engineering guidelines call a review defect.
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{OpContext, VfsBackend as _};

/// The local path a `file://` URI names, or nothing for a non-local URI.
fn local_path_of(uri: &Uri) -> Option<std::path::PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let bytes = uri.local_bytes();
    if bytes.is_empty() {
        return None;
    }
    Some(std::path::PathBuf::from(std::ffi::OsString::from_vec(bytes.to_vec())))
}

/// Move a directory tree to another filesystem by copying it wholesale, then removing the
/// source (REQ-OPS-041).
///
/// The tree executor in `hics-fm-ops` already enumerates the source, copies every entry
/// with durable receipts, preserves directory metadata post-order and stops on a changed
/// source. Reusing it means a directory move inherits the copy path's safety instead of
/// growing a second, weaker traversal.
///
/// The source is removed **only** after the executor reports every step kept. A failed or
/// cancelled tree copy leaves the destination partial and the source complete, which is
/// reported as an explicit failure, never as "nothing happened".
pub(crate) async fn move_directory_across_filesystems(
    source: &Uri,
    target: &Uri,
    generation: DirGeneration,
) -> Result<(), String> {
    use hics_fm_vfs::{Follow, StatSync};
    let backend = hics_fm_backend_local::LocalBackend;
    let context = OpContext::new(generation);
    let observed = backend
        .stat(source, Follow::NoFollow, StatSync::Refresh, context.child())
        .await
        .map_err(|error| error.to_string())?;
    let identity =
        observed.local_identity.ok_or_else(|| "no identity for the source".to_owned())?;
    let plan = hics_fm_ops::plan_tree_ref(
        &backend,
        source.clone(),
        identity,
        hics_fm_ops::TreeLimits::default(),
        context.child(),
    )
    .await
    .map_err(|error| error.to_string())?;

    // The destination's parent directory, derived from its bytes (no `Uri::parent`).
    let target_bytes = target.local_bytes();
    let split = target_bytes
        .iter()
        .rposition(|byte| *byte == b'/')
        .filter(|at| *at > 0)
        .ok_or_else(|| "the destination names no parent".to_owned())?;
    let target_parent =
        Uri::from_absolute_bytes(&target_bytes[..split]).map_err(|error| error.to_string())?;
    let parent_identity = backend
        .stat(&target_parent, Follow::NoFollow, StatSync::Refresh, context.child())
        .await
        .map_err(|error| error.to_string())?
        .local_identity
        .ok_or_else(|| "no identity for the destination parent".to_owned())?;

    // REQ-OPS-027: check free space *before* copying anything, so a move that cannot fit
    // fails with numbers instead of dying halfway through. An unknown space reading is an
    // error the caller reports, never a silent "assume it fits".
    let space = backend
        .filesystem_space(&target_parent, context.child())
        .await
        .map_err(|error| format!("cannot read free space at the destination: {error}"))?;
    if space.read_only {
        return Err("the destination filesystem is read-only".to_owned());
    }
    let required = required_bytes(&plan, space.allocation_unit)
        .ok_or_else(|| "cannot estimate the size of the source tree".to_owned())?;
    if required > space.available_bytes {
        return Err(format!(
            "not enough space at the destination: {required} bytes needed, {} available",
            space.available_bytes
        ));
    }

    let engine = crate::operations::engine().await.map_err(|error| error.to_string())?;
    let receipts = engine
        .copy_tree(
            &plan,
            target.clone(),
            parent_identity,
            hics_fm_vfs::CopyFileOptions::private_data(),
            context.child(),
        )
        .await
        .map_err(|error| error.to_string())?;
    // Every planned step must have a kept receipt; anything less is a partial copy and the
    // source stays untouched.
    if receipts.len() != plan.steps.len() {
        return Err("the directory copy did not complete; the source was left in place".to_owned());
    }
    // Only now is the source removed, and it must go bottom-up: the executor copied the
    // tree but deleted nothing. `remove_dir_all` walks the tree itself and refuses to
    // follow a symlink, so a link inside the source is unlinked rather than followed.
    let source_path =
        local_path_of(source).ok_or_else(|| "the source is not a local path".to_owned())?;
    // Re-check the source is still the directory that was planned: a swap after the copy
    // must not delete whatever replaced it.
    let still_directory = std::fs::symlink_metadata(&source_path)
        .is_ok_and(|meta| meta.is_dir() && !meta.file_type().is_symlink());
    if !still_directory {
        return Err("the source changed during the copy; it was left in place".to_owned());
    }
    std::fs::remove_dir_all(&source_path)
        .map_err(|error| format!("the copy completed but the source could not be removed: {error}"))
}

/// Bytes the planned tree will occupy at the destination, rounded up to whole allocation
/// units (REQ-OPS-027).
///
/// Directories and symlinks take a unit each in the worst case; a regular file takes its
/// size rounded to the unit. `None` means the estimate is unknown — a file whose size the
/// planner could not read — and the caller must refuse rather than guess.
fn required_bytes(plan: &hics_fm_ops::TreePlan, allocation_unit: u64) -> Option<u128> {
    let units =
        plan.entries.iter().map(|node| (node.entry.kind, node.entry.size)).collect::<Vec<_>>();
    required_units(&units, allocation_unit)
}

/// The estimator's arithmetic, separated so it can be tested without building a plan.
///
/// `entries` pairs each planned item's kind with its logical size.
fn required_units(
    entries: &[(hics_fm_vfs::EntryKind, Option<u64>)],
    allocation_unit: u64,
) -> Option<u128> {
    if allocation_unit == 0 {
        return None;
    }
    let unit = u128::from(allocation_unit);
    entries.iter().try_fold(0_u128, |sum, (kind, size)| {
        let bytes = match kind {
            hics_fm_vfs::EntryKind::File => {
                let size = u128::from((*size)?);
                size.div_ceil(unit) * unit
            },
            // A directory or a symlink needs at least one unit for its own entry.
            _ => unit,
        };
        sum.checked_add(bytes)
    })
}

#[cfg(test)]
mod space_tests {
    use super::*;

    #[test]
    fn the_estimate_rounds_each_file_up_to_a_whole_allocation_unit() {
        use hics_fm_vfs::EntryKind::{Directory, File, Symlink};
        // 4096-byte units: 1 byte -> one unit, 4097 bytes -> two units, and a directory
        // and a symlink take one unit each for their own entry: 1+2+1+1 = 5 units.
        let entries = [(File, Some(1)), (File, Some(4097)), (Directory, None), (Symlink, None)];
        assert_eq!(required_units(&entries, 4096), Some(5 * 4096));
    }

    #[test]
    fn an_unknown_file_size_refuses_to_guess() {
        use hics_fm_vfs::EntryKind::File;
        // A file whose size could not be read must not be counted as zero: the caller
        // refuses the move instead of starting one that may not fit (REQ-OPS-027).
        assert_eq!(required_units(&[(File, None)], 4096), None);
    }

    #[test]
    fn a_zero_allocation_unit_makes_the_estimate_unknown() {
        use hics_fm_vfs::EntryKind::Directory;
        assert_eq!(required_units(&[(Directory, None)], 0), None);
    }

    #[test]
    fn an_empty_plan_needs_nothing() {
        assert_eq!(required_units(&[], 4096), Some(0));
    }
}
