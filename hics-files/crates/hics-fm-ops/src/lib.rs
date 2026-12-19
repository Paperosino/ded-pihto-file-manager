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
//! REQ-API-013 exception: public async functions and methods return one-shot
//! `Send`-not-`Sync` futures. Each future is awaited once by its single owner;
//! the exception covers the returned future type and any named request alias.
mod journal;
mod journal_copy_batch;
mod journal_retirement;
pub use journal::{
    Event, EventKind, Journal, JournalError, Limits, MutationKind, ObjectIdentity, OpId,
    RetirementIntent, State,
};

mod metadata_edit;
pub use metadata_edit::{MetadataEdit, MetadataRefusal};

mod engine;
pub use engine::{
    BatchProgress, BatchRenameEntry, BatchRenameReceipt, Mutation, OperationEngine, OperationError,
    Receipt, RetainedSourceAnchor, RetainedSourcePage, RetainedSourceRestore,
    RetainedSourceRestoreRequest, RetainedSourceReview, RetirementExecutionError, RetirementReview,
    StorageAttempt, StorageOutcome, inspect_retained_source_file,
};

mod recovery;
pub use recovery::{
    CopyWarningEntry, RecoveryEntry, RecoveryReport, acknowledge_reviewed, inspect_recovery_file,
    recovery_entries, warning_entries,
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
pub use engine::batch::{BatchIdentity, PersistedEntry};
pub use journal::CopyBatchEntry;
