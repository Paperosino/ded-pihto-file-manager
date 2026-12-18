//! One durable Undo record for a completed local copy batch.
use super::*;
use crate::journal::CopyBatchEntry;
use std::collections::BTreeSet;

fn invalid(message: &str) -> OperationError {
    VfsError::InvalidInput(message.into()).into()
}

impl OperationEngine {
    /// Persist the single copy-batch Undo record after a successful batch.
    pub async fn remember_copy_batch(
        &self,
        entries: Vec<CopyBatchEntry>,
        context: OpContext,
    ) -> Result<OpId, OperationError> {
        context.check()?;
        if entries.is_empty() || entries.len() > 10_000 {
            return Err(invalid("copy batch requires 1..10000 entries"));
        }
        let mut targets = BTreeSet::new();
        for entry in &entries {
            Uri::parse(&entry.target).map_err(|e| invalid(&e.to_string()))?;
            if !targets.insert(entry.target.clone()) {
                return Err(invalid("duplicate copy batch target"));
            }
        }
        let op = OpId::new()?;
        self.journal(move |journal| {
            journal.append(Event::new(op, EventKind::CopyBatch { entries })?)?;
            Ok(op)
        })
        .await
    }

    /// Latest completed copy group that is still the last journal record.
    pub async fn latest_copy_batch(
        &self,
    ) -> Result<Option<(OpId, Vec<CopyBatchEntry>)>, OperationError> {
        self.journal(|journal| Ok(journal.last_copy_batch()?)).await
    }

    /// Delete the exact targets of one completed copy group, checking each identity.
    pub async fn undo_copy_batch(
        &self,
        op: OpId,
        context: OpContext,
    ) -> Result<Vec<Receipt>, OperationError> {
        context.check()?;
        let entries = self
            .journal(move |journal| {
                let (found, entries) = journal
                    .last_copy_batch()?
                    .ok_or_else(|| invalid("copy batch undo unavailable"))?;
                if found != op {
                    return Err(invalid("copy batch undo is not the latest record"));
                }
                Ok(entries)
            })
            .await?;
        let mut receipts = Vec::with_capacity(entries.len());
        for entry in entries {
            let target = Uri::parse(&entry.target).map_err(|e| invalid(&e.to_string()))?;
            let receipt = self
                .execute(
                    Mutation::DeletePermanent { source: target, expected: entry.identity.local() },
                    context.child(),
                )
                .await?;
            receipts.push(receipt);
        }
        Ok(receipts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_backend_local::LocalBackend;
    use hics_fm_core::{DirGeneration, Uri};
    use hics_fm_vfs::{Follow, StatSync, VfsBackend};
    use std::{fs, sync::Arc};

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn context() -> OpContext {
        OpContext::new(DirGeneration(1))
    }

    fn uri(path: &std::path::Path) -> Result<Uri, hics_fm_core::UriError> {
        use std::os::unix::ffi::OsStrExt;
        Uri::from_absolute_bytes(path.as_os_str().as_bytes())
    }

    #[tokio::test]
    async fn copy_batch_undo_deletes_only_observed_targets() -> TestResult {
        let root = tempfile::tempdir()?;
        let created = root.path().join("created");
        let source = root.path().join("source");
        fs::write(&created, b"copy batch undo target")?;
        fs::write(&source, b"original source")?;
        let backend = Arc::new(LocalBackend);
        let target_uri = uri(&created)?;
        let identity = backend
            .stat(&target_uri, Follow::NoFollow, StatSync::Refresh, context())
            .await?
            .local_identity
            .ok_or("copy batch target identity unavailable")?;
        let engine = OperationEngine::open(
            root.path().join("state/journal.jsonl"),
            backend,
            Limits::default(),
        )
        .await?;
        let op = engine
            .remember_copy_batch(
                vec![CopyBatchEntry { target: target_uri.to_string(), identity: identity.into() }],
                context(),
            )
            .await?;
        assert!(
            engine.latest_copy_batch().await?.is_some(),
            "a completed copy batch must expose one undo record"
        );
        let receipts = engine.undo_copy_batch(op, context()).await?;
        assert_eq!(receipts.len(), 1, "one target must be removed per recorded entry");
        hics_fm_test_fs::assert_absent!(&created, "copy batch undo must delete the created target");
        assert!(source.exists(), "copy batch undo must not remove the original source");
        assert!(
            engine.latest_copy_batch().await?.is_none(),
            "copy batch undo must not be offered twice"
        );
        Ok(())
    }
}
