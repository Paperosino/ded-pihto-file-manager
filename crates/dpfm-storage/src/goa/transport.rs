//! GOA shares one lazy GLib event loop. Keep it running after cancellation
//! so GIO can deliver late completion callbacks and free their resources.
use gio::glib::{MainContext, MainLoop, Variant};
use std::{future::Future, sync::LazyLock, time::Duration};
use tokio::sync::{Semaphore, oneshot};
use tokio_util::sync::CancellationToken;

static SLOTS: Semaphore = Semaphore::const_new(4);
static CONTEXT: LazyLock<Option<MainContext>> = LazyLock::new(|| {
    let context = MainContext::new();
    let worker = context.clone();
    std::thread::Builder::new()
        .name("goa-bus".into())
        .spawn(move || {
            let _owned = worker.with_thread_default(|| MainLoop::new(Some(&worker), false).run());
        })
        .ok()?;
    Some(context)
});

/// A single deadline includes queue admission, session bus authentication,
/// method reply and local account matching. No DBus call runs in Tokio's
/// blocking pool. Dropping the receiver (including caller abort) wakes the
/// GLib task, which drops the GioFuture, cancelling its GCancellable.
pub(super) async fn call<F, T>(
    token: &CancellationToken,
    limit: Duration,
    request: impl FnOnce() -> F + Send + 'static,
    decode: impl FnOnce(Variant) -> Option<T> + Send + 'static,
) -> Option<T>
where
    F: Future<Output = Option<Variant>> + 'static,
    T: Send + 'static,
{
    let work = async move {
        let permit = SLOTS.acquire().await.ok()?;
        let (mut tx, rx) = oneshot::channel();
        // Always enqueue, even before the loop has acquired the context.
        // Construct the !Send GIO future on its owning thread only.
        let _queued = CONTEXT.as_ref()?.spawn(async move {
            let _task = gio::glib::spawn_future_local(async move {
                tokio::select! {
                    biased;
                    () = tx.closed() => {},
                    reply = request() => {
                        let _sent = tx.send((reply, permit));
                    }
                }
            });
        });
        let (reply, slot) = rx.await.ok()?;
        let value = reply?;
        // Mapping a URI to a GVfs path must not stall unrelated GIO calls.
        tokio::task::spawn_blocking(move || {
            let _slot = slot;
            decode(value)
        })
        .await
        .ok()
        .flatten()
    };
    tokio::select! {
        biased;
        () = token.cancelled() => None,
        () = tokio::time::sleep(limit) => None,
        result = work => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gio::{DBusConnection, DBusConnectionFlags};
    use tokio::{io::AsyncReadExt, net::UnixListener, time::timeout};

    type Test = Result<(), Box<dyn std::error::Error>>;

    #[derive(Debug, Clone, Copy)]
    enum Stop {
        Deadline,
        Cancel,
        Abort,
    }

    async fn stall(stop: Stop) -> Test {
        let root = tempfile::tempdir()?;
        let path = root.path().join("bus");
        let listener = UnixListener::bind(&path)?;
        let address = format!("unix:path={}", path.display());
        let token = CancellationToken::new();
        let caller = token.clone();
        let limit = match stop {
            Stop::Deadline => Duration::from_secs(1),
            Stop::Cancel | Stop::Abort => Duration::from_secs(30),
        };
        let started = tokio::time::Instant::now();
        let request = tokio::spawn(async move {
            call(
                &caller,
                limit,
                move || async move {
                    // Use a private address instead of changing the process-wide
                    // session bus used by the rest of the test suite.
                    let flags = DBusConnectionFlags::AUTHENTICATION_CLIENT
                        | DBusConnectionFlags::MESSAGE_BUS_CONNECTION;
                    DBusConnection::for_address_future(&address, flags, None).await.ok()?;
                    Some(Variant::from(1u32))
                },
                Some,
            )
            .await
        });
        let (mut peer, _) = listener.accept().await?;
        let mut auth = [0; 5];
        peer.read_exact(&mut auth).await?;
        assert_eq!(&auth, b"\0AUTH", "{stop:?}: missing client authentication");
        // No auth reply. Require actual client disconnect as well as a bounded return.
        if matches!(stop, Stop::Abort) {
            request.abort();
            assert!(request.await.is_err_and(|e| e.is_cancelled()), "GOA client was not aborted");
        } else {
            if matches!(stop, Stop::Cancel) {
                token.cancel();
            }
            assert!(request.await?.is_none(), "{stop:?}: stalled GOA bus accepted");
            if matches!(stop, Stop::Deadline) {
                assert!(started.elapsed() >= limit, "GOA returned before the bus deadline");
            }
        }
        let mut tail = Vec::new();
        peer.take(4096).read_to_end(&mut tail).await?;
        assert!(tail.len() < 4096, "{stop:?}: expected EOF after cancelled authentication");
        Ok(())
    }

    #[tokio::test]
    async fn stalled_bus_authentication_releases_socket_and_slots() -> Test {
        for stop in [Stop::Deadline, Stop::Cancel, Stop::Abort] {
            timeout(Duration::from_secs(4), stall(stop)).await??;
        }
        let _slots = timeout(Duration::from_secs(4), SLOTS.acquire_many(4)).await??;
        Ok(())
    }
}
