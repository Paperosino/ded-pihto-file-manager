//! Review for retirement.
use super::*;

impl RetirementReview {
    /// Own the admitted work until its actual result is journalled, even if the GUI
    /// awaiter is dropped. The guard retains engine permits, so drain also waits for it.
    async fn run_retirement_recorded<T, F, Fut>(
        self,
        context: OpContext,
        work: F,
    ) -> Result<T, RetirementExecutionError<T>>
    where
        T: Send + 'static,
        F: FnOnce(OpContext) -> Fut + Send + 'static,
        Fut: std::future::Future<
                Output = Result<
                    (T, Option<(Uri, LocalIdentity)>, Option<RetainedSourceAnchor>),
                    hics_fm_vfs::VfsError,
                >,
            > + Send
            + 'static,
    {
        let context = context.child();
        let cancellation = super::super::CancelOnDrop(context.clone());
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let jobs = Arc::clone(&self.engine.0.spawner);
        jobs.start(Box::pin(async move {
            let result = match work(context).await {
                Ok((outcome, actual, anchor)) => match self.retained_recorded(actual, anchor).await
                {
                    Ok(_) => Ok(outcome),
                    Err(error) => {
                        Err(RetirementExecutionError::Journal { outcome, error: Box::new(error) })
                    },
                },
                Err(error) => {
                    drop(self);
                    Err(RetirementExecutionError::Backend(error))
                },
            };
            crate::deliver_terminal(sender, result);
        }));
        let result = receiver.await.map_err(|error| RetirementExecutionError::WorkerFailure {
            op: "retirement",
            source: hics_fm_vfs::WorkerCause::new(error),
        });
        drop(cancellation);
        result?
    }
    /// # Errors: returns an error when the operation fails.
    /// Retain historical compatibility without fabricating missing anchors.
    pub async fn run_retirement<T, F, Fut>(
        self,
        context: OpContext,
        work: F,
    ) -> Result<T, RetirementExecutionError<T>>
    where
        T: Send + 'static,
        F: FnOnce(OpContext) -> Fut + Send + 'static,
        Fut: std::future::Future<
                Output = Result<(T, Option<(Uri, LocalIdentity)>), hics_fm_vfs::VfsError>,
            > + Send
            + 'static,
    {
        self.run_retirement_recorded(context, move |ctx| async move {
            work(ctx).await.map(|(outcome, actual)| (outcome, actual, None))
        })
        .await
    }
    /// # Errors: returns an error when the operation fails.
    /// Persist backend descriptor anchors alongside its actual observation.
    pub async fn run_retirement_anchored<T, F, Fut>(
        self,
        context: OpContext,
        work: F,
    ) -> Result<T, RetirementExecutionError<T>>
    where
        T: Send + 'static,
        F: FnOnce(OpContext) -> Fut + Send + 'static,
        Fut: std::future::Future<
                Output = Result<
                    (T, Option<(Uri, LocalIdentity)>, Option<RetainedSourceAnchor>),
                    hics_fm_vfs::VfsError,
                >,
            > + Send
            + 'static,
    {
        self.run_retirement_recorded(context, work).await
    }
    /// Existing RecoveryDialog identifies this marker by the persisted operation ID.
    #[must_use]
    pub fn op(&self) -> OpId {
        self.op
    }
    /// # Errors: returns an error when the operation fails.
    /// Persist the actual retained observation, leaving the marker review-required.
    /// Missing identity remains unknown, never fabricated from the earlier expectation.
    pub async fn retained(
        self,
        actual: Option<(Uri, LocalIdentity)>,
    ) -> Result<OpId, OperationError> {
        self.retained_recorded(actual, None).await
    }
    async fn retained_recorded(
        self,
        actual: Option<(Uri, LocalIdentity)>,
        anchor: Option<RetainedSourceAnchor>,
    ) -> Result<OpId, OperationError> {
        let op = self.op;
        let (created, observed) = actual.map_or((None, None), |(uri, identity)| {
            (Some(uri.to_string()), Some(ObjectIdentity::from(identity)))
        });
        self.engine
            .journal(move |journal| {
                let mut event = Event::new(
                    op,
                    EventKind::StepDone {
                        observed,
                        step: 0,
                        created,
                        tmp: None,
                        unsafe_direct: false,
                    },
                )?;
                if anchor.is_some() {
                    event.v = 2;
                    event.retained_anchor = anchor;
                }
                journal.append(event)?;
                journal.sync_for_recovery()?;
                Ok(())
            })
            .await?;
        Ok(op)
    }
}
