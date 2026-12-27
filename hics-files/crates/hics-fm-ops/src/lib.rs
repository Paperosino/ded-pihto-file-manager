//! Filesystem operation engine foundation: durable append-only event journal.
//!
//! Record sparse preservation separately from permission preservation.
//!
//! ```
//! use hics_fm_ops::CopyPolicy;
//! use hics_fm_vfs::CopyFileOptions;
//! let mut options = CopyFileOptions::private_data();
//! options.preserve_sparse = true;
//! let policy = CopyPolicy::from(options);
//! assert!(policy.preserve_sparse);
//! assert!(!policy.preserve_mode);
//! ```
//! Blocking APIs in this crate must run outside the UI/render thread.
mod batch_entry;
mod journal;
mod journal_clock;
mod journal_copy_batch;
mod journal_retirement;
pub use journal::{
    Event, EventKind, Journal, JournalError, Limits, MutationKind, ObjectIdentity, OpId,
    RetirementIntent, State,
};

mod metadata_edit;
pub use metadata_edit::{MetadataBatch, MetadataEdit, MetadataRefusal};

mod engine;
pub use engine::{
    BatchProgress, BatchRenameEntry, BatchRenameReceipt, Mutation, OperationEngine, OperationError,
    Receipt, RetainedSourceAnchor, RetainedSourcePage, RetainedSourceRestore,
    RetainedSourceRestoreRequest, RetainedSourceReview, RetirementExecutionError, RetirementReview,
    StageError, StorageAttempt, StorageOutcome, TrashSelection, UndoKind, UndoState,
    inspect_retained_source_file,
};

mod recovery;
pub use recovery::{
    CopyWarningEntry, HistoryRow, JournalHistory, RecoveryEntry, RecoveryReport,
    acknowledge_reviewed, inspect_history, inspect_recovery_file, recovery_entries,
    warning_entries,
};

mod copy_policy;
pub use copy_policy::{CopyPolicy, MetadataWarnings};

mod tree_plan;
pub use tree_plan::{PlannedEntry, TreeLimits, TreePlan, TreeStep, plan_tree, plan_tree_ref};

mod create_file_policy;
pub use create_file_policy::CreateFilePolicy;
mod mkdir_policy;
pub use mkdir_policy::MkdirPolicy;

mod hardlink_policy;
pub use hardlink_policy::HardlinkPolicy;

mod directory_metadata_policy;
pub use directory_metadata_policy::DirectoryMetadataPolicy;

mod symlink_policy;
pub use symlink_policy::SymlinkCopyPolicy;

mod tree_execute;
pub use tree_execute::TreeCopyError;

mod retirement_coverage;
pub use retirement_coverage::{RetirementCoverage, retirement_coverage};

// Public wire rows allow recovery consumers to display every exact group name.
pub use batch_entry::{BatchIdentity, PersistedEntry};
pub use journal::CopyBatchEntry;

// The caller may have gone away after publication. Only the worker owns
// finalization. A missing receiver never authorizes replay or rollback.
fn deliver_terminal<T, E>(
    sender: tokio::sync::oneshot::Sender<Result<T, E>>,
    result: Result<T, E>,
) {
    if let Err(undelivered) = sender.send(result) {
        if undelivered.is_err() {
            tracing::warn!(target: "hics_files", component="ops", "Operation failed after receiver closed");
        } else {
            tracing::debug!(target: "hics_files", component="ops", "Operation completed after receiver closed");
        }
    }
}
