//! Execute planned copies and merges with durable receipts.
use super::{CopyFileOptions, OpContext, OperationEngine, Receipt, Uri};

impl OperationEngine {
    /// # Errors: returns an error when the operation fails.
    /// Execute a prepared tree sequentially with per-step durable receipts.
    /// A failure retains successful steps; no automatic cleanup, overwrite or resume.
    pub async fn copy_tree(
        &self,
        plan: &crate::TreePlan,
        target: Uri,
        expected_parent: hics_fm_vfs::LocalIdentity,
        policy: CopyFileOptions,
        context: OpContext,
    ) -> Result<Vec<Receipt>, crate::TreeCopyError> {
        crate::tree_execute::execute(
            self,
            self.0.backend.as_ref(),
            plan,
            target,
            crate::tree_execute::Destination { expected_parent, merge_root: None },
            policy,
            context,
        )
        .await
    }

    /// Merge into an observed directory, preserving existing objects and their metadata.
    /// Only newly published entries yield receipts. A nested name collision skips its
    /// subtree and lets independent siblings finish.
    /// # Errors
    /// Returns partial receipts on failure. After traversal, skipped conflicts and
    /// no-op merges report AlreadyExists instead of claiming a new publication.
    pub async fn merge_tree(
        &self,
        plan: &crate::TreePlan,
        target: Uri,
        expected_parent: hics_fm_vfs::LocalIdentity,
        expected_target: hics_fm_vfs::LocalIdentity,
        policy: CopyFileOptions,
        context: OpContext,
    ) -> Result<Vec<Receipt>, crate::TreeCopyError> {
        crate::tree_execute::execute(
            self,
            self.0.backend.as_ref(),
            plan,
            target,
            crate::tree_execute::Destination { expected_parent, merge_root: Some(expected_target) },
            policy,
            context,
        )
        .await
    }
}
