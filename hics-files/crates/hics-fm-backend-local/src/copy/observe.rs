//! Keep the fresh named lookup on the mutation worker for grouped local copies.
use super::*;
use hics_fm_vfs::{ObservedCopy, ObservedCopyRequest, mounts::STAT_LIMIT};
use std::time::Instant;
use tokio::sync::oneshot;

type Published = (CopyReceipt, Instant);

pub(crate) fn request(
    from: &Uri,
    to: &Uri,
    options: CopyFileOptions,
    context: &OpContext,
) -> Option<ObservedCopyRequest> {
    let (parent, _) = crate::namespace::split_entry(to).ok()?;
    let (directory, _) = context.batch_directory.as_ref()?;
    if directory.local_bytes() != parent
        || context.portal_sources.is_some()
        || options.expected_source.is_none()
        || options.expected_target_parent.is_none()
        || options.strict_durability
        || !crate::mounted_read::registered()
        || tracing::enabled!(target: "hics_fm_vfs", tracing::Level::DEBUG)
    {
        return None;
    }
    let pair = [from.clone(), to.clone()];
    let [from, to] = pair.clone();
    let context = context.child();
    Some(hics_fm_vfs::boxed_request(async move {
        let (send, published) = oneshot::channel();
        let worker = crate::blocking::run_mutation(context.child(), move |cx| {
            let Some(receipt) = admission::local_copy(&pair, options, None, true, cx)? else {
                return Ok(None);
            };
            // Publication wins over cancellation. The lookup is a separate
            // operation on the current spelling, never a stat of the output fd.
            let deadline = Instant::now() + STAT_LIMIT;
            let mut read = OpContext::new(cx.generation);
            read.deadline = Some(deadline);
            let observation = if send.send((receipt, deadline)).is_ok() {
                let result = crate::metadata::local_stat(
                    &pair[1],
                    Follow::NoFollow,
                    StatSync::Refresh,
                    &read,
                );
                read.check().and(result).transpose()
            } else {
                None
            };
            Ok(Some(ObservedCopy { receipt, observation }))
        });
        if let Some(copy) = finish(worker, published).await? {
            return Ok(copy);
        }
        // Admission declined before mutation. The isolated handler retains
        // its normal publication and subsequent independent observation.
        let receipt = crate::mounted_read::transfer::copy(from, to, options, context).await?;
        Ok(ObservedCopy { receipt, observation: None })
    }))
}

async fn finish(
    worker: impl std::future::Future<Output = Result<Option<ObservedCopy>, VfsError>>,
    mut published: oneshot::Receiver<Published>,
) -> Result<Option<ObservedCopy>, VfsError> {
    tokio::pin!(worker);
    // No timeout while a mutation could still publish. Only the read can
    // be abandoned, and its semaphore permit stays with the blocked worker.
    let ((receipt, _), result) = tokio::select! {
        biased;
        result = &mut worker => {
            let Ok(signal) = published.try_recv() else { return result };
            (signal, result)
        },
        signal = &mut published => {
            let Ok(signal) = signal else { return worker.await };
            let result = tokio::time::timeout_at(signal.1.into(), worker)
                .await.unwrap_or(Err(VfsError::Timeout));
            (signal, result)
        },
    };
    let error = match result {
        Ok(Some(copy)) => return Ok(Some(copy)),
        Err(error) => error,
        Ok(None) => VfsError::InvalidInput("lost published copy observation".into()),
    };
    Ok(Some(ObservedCopy { receipt, observation: Some(Err(error)) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn publication() -> Published {
        (CopyReceipt::new(73, CopyMethod::Buffered, false), Instant::now() + STAT_LIMIT)
    }

    #[tokio::test(start_paused = true)]
    async fn only_post_publication_read_times_out() -> Result<(), VfsError> {
        let (send, receive) = oneshot::channel();
        let worker = async move {
            tokio::time::sleep(STAT_LIMIT * 2).await;
            assert!(send.send(publication()).is_ok(), "mutation timed out before publication");
            std::future::pending().await
        };
        let copy = finish(worker, receive).await?.ok_or(VfsError::Cancelled)?;
        assert_eq!(copy.receipt.logical_bytes, 73);
        assert!(matches!(copy.observation, Some(Err(VfsError::Timeout))), "read timeout lost");
        Ok(())
    }

    #[tokio::test]
    async fn same_poll_failure_keeps_receipt_only_after_publication() -> Result<(), VfsError> {
        for published in [true, false] {
            let (send, receive) = oneshot::channel();
            let worker = async move {
                if published {
                    assert!(send.send(publication()).is_ok(), "receiver gone before publication");
                }
                Err(VfsError::Cancelled)
            };
            let result = finish(worker, receive).await;
            if published {
                let copy = result?.ok_or(VfsError::Timeout)?;
                assert_eq!(copy.receipt.logical_bytes, 73);
                assert!(matches!(copy.observation, Some(Err(VfsError::Cancelled))), "lost failure");
            } else {
                assert!(matches!(result, Err(VfsError::Cancelled)), "unexpected receipt");
            }
        }
        Ok(())
    }
}
