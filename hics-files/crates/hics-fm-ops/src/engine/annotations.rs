//! Use the already locked application journal for a pinned, synchronous metadata edit.
use super::{OpContext, OperationEngine, OperationError, Ordering, Uri};
use crate::{MetadataRefusal, metadata_edit::Intent};
use std::fs::Metadata;
mod worker;
type Outcome = Result<(), Option<MetadataRefusal>>;
type Handler = fn(&[u8], &mut dyn FnMut(&Metadata) -> bool) -> Outcome;

impl OperationEngine {
    /// # Errors: returns an error when the operation fails.
    /// Run one local annotation worker. It must request admission exactly once,
    /// after validating its pinned file and before publication. A worker error
    /// without a known refusal leaves the intent unresolved and pauses admission.
    pub async fn edit_metadata<F>(
        &self,
        uri: Uri,
        context: OpContext,
        worker: F,
    ) -> Result<Result<(), MetadataRefusal>, OperationError>
    where
        F: FnOnce(&mut dyn FnMut(&Metadata) -> bool) -> Result<(), Option<MetadataRefusal>>
            + Send
            + 'static,
    {
        self.annotation(uri, context, move |_, admit| {
            Ok(worker(&mut |meta| Intent::observe(meta).is_ok_and(&mut *admit)))
        })
        .await
    }

    /// Dispatch an application-owned annotation callback in an isolated child.
    /// This must run at startup before installing the GUI or runtime.
    #[must_use]
    pub fn metadata_process(handler: Handler) -> Option<std::process::ExitCode> {
        worker::process(handler)
    }

    /// Run an edit on an untrusted mount with a private request and one-shot grant.
    /// # Errors
    /// Before the grant a failed exchange cannot have edited the file. After the
    /// grant only a verified receipt can settle the intent; transport loss pauses writes.
    pub async fn edit_mounted_metadata(
        &self,
        uri: Uri,
        mut context: OpContext,
        expected: (u32, u32, u64),
        request: Vec<u8>,
    ) -> Result<Result<(), MetadataRefusal>, OperationError> {
        let limit = std::time::Instant::now() + std::time::Duration::from_secs(10);
        context.deadline = Some(context.deadline.map_or(limit, |at| at.min(limit)));
        self.annotation(uri, context, move |cx, admit| {
            worker::exchange(cx, expected, request, admit)
        })
        .await
    }

    async fn annotation<F>(
        &self,
        uri: Uri,
        context: OpContext,
        worker: F,
    ) -> Result<Result<(), MetadataRefusal>, OperationError>
    where
        F: FnOnce(
                &OpContext,
                &mut dyn FnMut(crate::ObjectIdentity) -> bool,
            ) -> Result<Outcome, OperationError>
            + Send
            + 'static,
    {
        self.admitted(context, move |engine, context| async move {
            let state = engine.clone();
            engine
                .journal(move |journal| {
                    state.ready()?;
                    context.check()?;
                    if journal.tail_offset().is_some() || journal.unresolved().next().is_some() {
                        return Err(OperationError::RecoveryRequired);
                    }
                    let mut pending = None;
                    let result = worker(&context, &mut |meta| {
                        if pending.is_some() {
                            return false;
                        }
                        pending =
                            Some(context.check().map_err(OperationError::from).and_then(|()| {
                                Intent::begin_observed(journal, &uri, meta).map_err(Into::into)
                            }));
                        matches!(pending, Some(Ok(_)))
                    });
                    let Some(intent) = pending else {
                        return match result? {
                            Err(Some(reason)) => Ok(Err(reason)),
                            _ => Err(OperationError::Worker("missing metadata admission".into())),
                        };
                    };
                    let intent = intent?;
                    let op = intent.op;
                    let settled = match result.unwrap_or(Err(None)) {
                        Ok(()) => intent.commit(journal).map(|()| Ok(())),
                        Err(Some(reason)) => intent.refuse(journal, reason).map(|()| Err(reason)),
                        Err(None) => {
                            state.0.paused.store(true, Ordering::Release);
                            return Err(OperationError::Uncertain {
                                op,
                                detail: "metadata verification failed".into(),
                            });
                        },
                    };
                    settled.map_err(|error| {
                        state.0.paused.store(true, Ordering::Release);
                        OperationError::Uncertain { op, detail: error.to_string() }
                    })
                })
                .await
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_backend_local::LocalBackend;
    use hics_fm_core::DirGeneration;
    use std::{os::unix::ffi::OsStrExt, sync::Arc};

    #[tokio::test]
    async fn uncertain_annotation_pauses_new_edits_but_known_refusal_does_not()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("file");
        std::fs::write(&path, b"private")?;
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        let meta = path.metadata()?;
        let first = meta.clone();
        let log = root.path().join("state/operations");
        let engine =
            OperationEngine::open(log.clone(), Arc::new(LocalBackend), crate::Limits::default())
                .await?;
        let ctx = || OpContext::new(DirGeneration(1));
        let refusal = engine
            .edit_metadata(uri.clone(), ctx(), move |begin| {
                assert!(begin(&first), "admit known refusal");
                Err(Some(MetadataRefusal::Conflict))
            })
            .await?;
        assert!(matches!(refusal, Err(MetadataRefusal::Conflict)), "lost refusal");
        let unknown = engine
            .edit_metadata(uri.clone(), ctx(), move |begin| {
                assert!(begin(&meta), "previous refusal did not settle");
                Err(None)
            })
            .await;
        assert!(
            matches!(unknown, Err(OperationError::Uncertain { .. })),
            "uncertain edit reported success"
        );
        let blocked = engine.edit_metadata(uri, ctx(), |_| Ok(())).await;
        assert!(matches!(blocked, Err(OperationError::RecoveryRequired)), "allowed a second write");
        let journal = std::fs::read_to_string(log)?;
        assert_eq!(journal.lines().count(), 3);
        assert!(journal.contains("metadata.conflict"), "missing abort");
        Ok(())
    }
}
