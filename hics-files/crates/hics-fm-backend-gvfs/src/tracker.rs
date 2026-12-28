//! A session watches only the mount registry, never replays object operations.
use super::*;

fn delay(retry: usize) -> Duration {
    Duration::from_secs([1, 2, 4, 8, 16].get(retry).copied().unwrap_or(30))
}

/// Publish a fresh snapshot on connection and registry change. On daemon loss
/// invalidate the snapshot immediately, then retry with capped exponential delay.
/// The caller controls lifetime via the operation context.
pub async fn monitor(
    cx: &OpContext,
    mut deliver: impl FnMut(Result<Vec<Mount>, VfsError>),
) -> Result<(), VfsError> {
    let mut retries = 0usize;
    loop {
        cx.check()?;
        let result = tokio::select! {
            biased;
            _=cx.cancellation.cancelled()=>return Err(VfsError::Cancelled),
            _=async {match cx.deadline {
                Some(at)=>tokio::time::sleep_until(at.into()).await,
                None=>std::future::pending().await,
            }}=>return Err(VfsError::Timeout),
            result=session(cx,&mut retries,&mut deliver)=>result,
        };
        match result {
            Err(VfsError::BackendUnavailable { .. }) | Err(VfsError::Timeout) => cx.check()?,
            other => return other,
        }
        if retries == 0 {
            deliver(Err(unavailable(())));
        }
        let wake = tokio::time::Instant::now() + delay(retries);
        retries = retries.saturating_add(1);
        let at = cx.deadline.map_or(wake, |d| wake.min(d.into()));
        tokio::select! {
            _=cx.cancellation.cancelled()=>return Err(VfsError::Cancelled),
            _=tokio::time::sleep_until(at)=>{},
        }
    }
}

async fn session(
    cx: &OpContext,
    retries: &mut usize,
    deliver: &mut impl FnMut(Result<Vec<Mount>, VfsError>),
) -> Result<(), VfsError> {
    // One budget for registration, including proxy construction. Subscribe
    // before taking the snapshot so that activation cannot lose a signal.
    // Once registered, idle time between notifications is not a timeout.
    let (bus, mut owners, mut signals, (owner, rows)) = bounded(cx, async {
        let bus = Connection::session().await.map_err(unavailable)?;
        let proxy =
            zbus::Proxy::new(&bus, SERVICE, TRACKER, INTERFACE).await.map_err(unavailable)?;
        let owners = proxy.receive_owner_changed().await.map_err(unavailable)?;
        let signals = proxy.receive_all_signals().await.map_err(unavailable)?;
        let snapshot = read_mounts(&bus).await?;
        Ok((bus, owners, signals, snapshot))
    })
    .await?;
    *retries = 0;
    deliver(Ok(rows));
    loop {
        cx.check()?;
        tokio::select! {
            biased;
            next=owners.next()=>{
                if next.flatten().is_none_or(|name| name.as_str()!=owner) {return Err(unavailable(()))}
            }
            signal=signals.next()=>{
                let Some(signal)=signal else{return Err(unavailable(()))};
                if !matches!(signal.header().member().map(|m|m.as_str()),Some("Mounted"|"Unmounted")){continue}
                let (current,rows)=bounded(cx,read_mounts(&bus)).await?;
                if current!=owner{return Err(unavailable(()))}
                deliver(Ok(rows));
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn stalled_registration_obeys_deadline_and_cancellation() {
        let mut cx = OpContext::new(hics_fm_core::DirGeneration(1));
        cx.deadline = Some(std::time::Instant::now() + Duration::from_millis(20));
        let stalled = std::future::pending::<Result<(), VfsError>>;
        let result = tokio::time::timeout(Duration::from_secs(2), bounded(&cx, stalled())).await;
        assert!(matches!(result, Ok(Err(VfsError::Timeout))), "deadline ignored: {result:?}");

        cx.deadline = None;
        let cancel = cx.cancellation.clone();
        let work = bounded(&cx, async move {
            cancel.cancel();
            stalled().await
        });
        let result = tokio::time::timeout(Duration::from_secs(2), work).await;
        assert!(matches!(result, Ok(Err(VfsError::Cancelled))), "cancel ignored: {result:?}");
    }

    #[test]
    fn reconnect_backoff_is_capped() {
        assert_eq!(
            (0..8).map(|n| delay(n).as_secs()).collect::<Vec<_>>(),
            [1, 2, 4, 8, 16, 30, 30, 30]
        );
    }
}
