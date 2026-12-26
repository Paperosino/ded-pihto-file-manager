use super::*;

pub(super) struct TransferGate {
    pub(super) data: Arc<tokio::sync::Notify>,
    pub(super) finalizing: Arc<tokio::sync::Notify>,
}
impl VfsBackend for TransferGate {
    fn list(
        &self,
        uri: &Uri,
        options: hics_fm_vfs::ListOptions,
        context: OpContext,
    ) -> Result<hics_fm_vfs::DirStream, VfsError> {
        LocalBackend.list(uri, options, context)
    }
    fn stat(
        &self,
        uri: &Uri,
        follow: Follow,
        sync: StatSync,
        context: OpContext,
    ) -> Pin<
        Box<
            dyn std::future::Future<Output = Result<hics_fm_vfs::StatxLike, VfsError>>
                + Send
                + Sync,
        >,
    > {
        LocalBackend.stat(uri, follow, sync, context)
    }
    fn copy_file(
        &self,
        from: &Uri,
        to: &Uri,
        options: CopyFileOptions,
        context: OpContext,
    ) -> Pin<
        Box<
            dyn std::future::Future<Output = Result<hics_fm_vfs::CopyReceipt, VfsError>>
                + Send
                + Sync,
        >,
    > {
        let from = from.clone();
        let to = to.clone();
        let data = self.data.clone();
        let finalizing = self.finalizing.clone();
        Box::pin(async move {
            let progress = context
                .copy_progress
                .as_ref()
                .ok_or_else(|| VfsError::InvalidInput("missing copy observer".into()))?;
            progress.begin(5);
            progress.advance_to(2);
            progress_tick().await;
            tokio::select! { _ = data.notified() => {}, _ = context.cancellation.cancelled() => return Err(VfsError::Cancelled) }
            progress.finalizing();
            progress_tick().await;
            tokio::select! { _ = finalizing.notified() => {}, _ = context.cancellation.cancelled() => return Err(VfsError::Cancelled) }
            LocalBackend.copy_file(&from, &to, options, context).await
        })
    }
}
