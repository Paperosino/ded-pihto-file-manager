//! Listen without activating UDisks. Kernel readiness remains authoritative.
use hics_fm_storage::automount::Arrival;
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock},
    time::Duration,
};
use tokio::sync::{mpsc, watch};
use zbus::{Connection, MatchRule, MessageStream, export::futures_core::Stream, message::Type};
use zbus::{OwnedObjectPath, OwnedVariant};
static POLICY: LazyLock<watch::Sender<Option<FailureNotice>>> =
    LazyLock::new(|| watch::channel(None).0);
type FailureNotice = Arc<dyn Fn() + Send + Sync>;
type Request = (Arrival, FailureNotice);

struct CancelMount(hics_fm_storage::Cancellable);
impl Drop for CancelMount {
    fn drop(&mut self) {
        hics_fm_storage::cancel(&self.0);
    }
}

pub(super) fn configure(enabled: bool, failure: impl Fn() + Send + Sync + 'static) {
    drop(POLICY.send_replace(enabled.then(|| Arc::new(failure) as FailureNotice)));
}

/// Accept only additions. A manual unmount changes properties; never undo it.
fn arrival(message: &zbus::Message) -> Option<Arrival> {
    let header = message.header();
    if header.member()?.as_str() != "InterfacesAdded"
        || header.interface()?.as_str() != "org.freedesktop.DBus.ObjectManager"
        || header.path()?.as_str() != "/org/freedesktop/UDisks2"
    {
        return None;
    }
    type Interfaces = HashMap<String, HashMap<String, OwnedVariant>>;
    let (path, interfaces) = message.body().deserialize::<(OwnedObjectPath, Interfaces)>().ok()?;
    interfaces.get("org.freedesktop.UDisks2.Filesystem")?;
    let block = interfaces.get("org.freedesktop.UDisks2.Block");
    Some(Arrival {
        sender: header.sender()?.to_string(),
        path: path.to_string(),
        device: block.and_then(|m| m.get("DeviceNumber")).and_then(|v| u64::try_from(v).ok()),
        uuid: block
            .and_then(|m| m.get("IdUUID"))
            .and_then(|v| <&str>::try_from(v).ok())
            .map(str::to_owned),
    })
}

// One worker for the whole application. Never hold up namespace invalidation
// on a slow USB device or let queued requests cross a revocation boundary.
async fn serve(mut requests: mpsc::Receiver<Request>) {
    let mut policy = POLICY.subscribe();
    while let Some((event, notice)) = requests.recv().await {
        if !policy.borrow_and_update().as_ref().is_some_and(|p| Arc::ptr_eq(p, &notice)) {
            continue;
        }
        let cancel = CancelMount(hics_fm_storage::Cancellable::new());
        let work = cancel.0.clone();
        let task =
            tokio::task::spawn_blocking(move || hics_fm_storage::automount::mount(&event, &work));
        tokio::select! {
            biased;
            _ = policy.changed() => continue,
            result = tokio::time::timeout(Duration::from_secs(35), task) => {
                if !matches!(result, Ok(Ok(Ok(())))) {
                    tracing::warn!(target: "hics_files", component="mount_signals", "removable drive automatic mount failed");
                    notice();
                }
            }
        }
    }
}

async fn listen(bus: &Connection) -> zbus::Result<MessageStream> {
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.UDisks2")
        .path_namespace("/org/freedesktop/UDisks2")
        .build()?;
    MessageStream::for_match_rule(rule, bus, std::num::NonZeroUsize::new(64)).await
}
async fn receive(stream: &mut MessageStream) -> Option<zbus::Message> {
    while let Some(result) =
        std::future::poll_fn(|cx| std::pin::Pin::new(&mut *stream).poll_next(cx)).await
    {
        let Ok(message) = result else { break };
        let header = message.header();
        if matches!(
            header.member().map(|name| name.as_str()),
            Some("InterfacesAdded" | "InterfacesRemoved" | "PropertiesChanged")
        ) {
            hics_fm_vfs::mounts::invalidate();
            return Some(message);
        }
    }
    None
}
/// Keep the kernel subscription alive independently of UDisks and its bus.
pub async fn monitor_mounts() {
    tokio::join!(
        monitor_bus(),
        supervise_namespace(
            || hics_fm_backend_local::monitor_namespace(None),
            hics_fm_vfs::mounts::invalidate,
        )
    );
}

// Run the listener inline so cancelling the desktop task also closes its fd.
// Joining an already failed listener directly with the bus would defer cache
// invalidation until a (possibly never occurring) D-Bus disconnect.
async fn supervise_namespace<F>(mut listen: impl FnMut() -> F, mut invalidate: impl FnMut())
where
    F: std::future::Future<Output = std::io::Result<()>>,
{
    const INITIAL: Duration = Duration::from_secs(1);
    const MAX: Duration = Duration::from_secs(30);
    let mut delay = INITIAL;
    loop {
        let start = tokio::time::Instant::now();
        match listen().await {
            Ok(()) => return,
            Err(error) => {
                invalidate();
                if start.elapsed() >= MAX {
                    delay = INITIAL;
                }
                tracing::warn!(target: "hics_files", component="mount_signals",
                    kind=?error.kind(), retry_seconds=delay.as_secs(), "mount listener failed");
                tokio::time::sleep(delay).await;
                // Entries may have been published while no kernel fd was live.
                invalidate();
                delay = (delay * 2).min(MAX);
            },
        }
    }
}

async fn monitor_bus() {
    let Ok(bus) = Connection::system().await else { return };
    let Ok(mut stream) = listen(&bus).await else { return };
    // Close the gap between the initial Places snapshot and signal registration.
    hics_fm_vfs::mounts::invalidate();
    let (requests, queue) = mpsc::channel(32);
    let watch = async move {
        while let Some(message) = receive(&mut stream).await {
            let handler = POLICY.borrow().clone();
            if let Some(notice) = handler
                && let Some(event) = arrival(&message)
                && let Err(error) = requests.try_send((event, notice))
            {
                let (_, failed) = error.into_inner();
                failed();
            }
            let _snapshot = hics_fm_vfs::mounts::MountPlan::load().await;
        }
    };
    tokio::join!(watch, serve(queue));
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test(start_paused = true)]
    async fn kernel_retries_while_bus_is_pending() {
        use std::{
            cell::Cell,
            future::{pending, ready},
        };
        let attempts = Cell::new(0);
        let invalidations = Cell::new(0);
        let listener = supervise_namespace(
            || {
                attempts.set(attempts.get() + 1);
                ready(if attempts.get() == 3 {
                    Ok(())
                } else {
                    Err(std::io::Error::other("snapshot unavailable"))
                })
            },
            || invalidations.set(invalidations.get() + 1),
        );
        let mut service = std::pin::pin!(async {
            tokio::join!(pending::<()>(), listener);
        });
        for (elapsed, expected, resets) in [(50, 1, 1), (500, 1, 1), (700, 2, 3), (2200, 3, 4)] {
            let tick = tokio::time::timeout(Duration::from_millis(elapsed), &mut service).await;
            assert!(tick.is_err(), "bus was still connected");
            assert_eq!(attempts.get(), expected, "wrong retry schedule after {elapsed}ms");
            assert_eq!(invalidations.get(), resets, "stale cache across retry {expected}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn repeated_kernel_failures_cap_backoff() {
        let start = tokio::time::Instant::now();
        let mut attempts = 0;
        supervise_namespace(
            || {
                attempts += 1;
                std::future::ready(if attempts == 8 {
                    Ok(())
                } else {
                    Err(std::io::Error::other("monitor unavailable"))
                })
            },
            || {},
        )
        .await;
        // Seven retries: 1, 2, 4, 8, 16, 30 and 30 seconds, plus virtual timer rounding.
        assert_eq!(start.elapsed().as_secs(), 91, "unexpected retry budget");
    }

    #[tokio::test(start_paused = true)]
    async fn bus_event() -> Result<(), Box<dyn std::error::Error>> {
        use std::{
            io::{BufRead, BufReader},
            process::{Child, Command, Stdio},
        };
        struct Bus(Child);
        impl Drop for Bus {
            fn drop(&mut self) {
                if let Err(e) = self.0.kill() {
                    eprintln!("private bus stop: {e}");
                }
                if let Err(e) = self.0.wait() {
                    eprintln!("private bus wait: {e}");
                }
            }
        }
        let mut bus = Bus(Command::new("dbus-daemon")
            .args(["--nofork", "--session", "--print-address=1"])
            .stdout(Stdio::piped())
            .spawn()?);
        let mut address = String::new();
        BufReader::new(bus.0.stdout.take().ok_or("bus pipe")?).read_line(&mut address)?;
        if !address.starts_with("unix:") {
            return Err("unexpected private bus".into());
        }
        let service = zbus::connection::Builder::address(address.trim()).build().await?;
        service.request_name("org.freedesktop.UDisks2").await?;
        let client = zbus::connection::Builder::address(address.trim()).build().await?;
        let mut stream = listen(&client).await?;
        for name in ["InterfacesAdded", "PropertiesChanged", "InterfacesRemoved"] {
            service
                .emit_signal(
                    None::<&str>,
                    "/org/freedesktop/UDisks2/block_devices/test",
                    "org.freedesktop.DBus.ObjectManager",
                    name,
                    &(),
                )
                .await?;
            assert!(
                hics_fm_test_fs::disk_guard!(
                    std::time::Duration::from_secs(2),
                    receive(&mut stream)
                )
                .await?
                .is_some(),
                "missing signal {name}"
            );
        }
        let path = OwnedObjectPath::try_from("/org/freedesktop/UDisks2/block_devices/test")?;
        let interfaces = HashMap::from([
            ("org.freedesktop.UDisks2.Filesystem", HashMap::new()),
            (
                "org.freedesktop.UDisks2.Block",
                HashMap::from([("DeviceNumber", OwnedVariant::from(42u64))]),
            ),
        ]);
        for name in ["InterfacesAdded", "PropertiesChanged"] {
            service
                .emit_signal(
                    None::<&str>,
                    "/org/freedesktop/UDisks2",
                    "org.freedesktop.DBus.ObjectManager",
                    name,
                    &(&path, &interfaces),
                )
                .await?;
            let message = hics_fm_test_fs::disk_guard!(
                std::time::Duration::from_secs(2),
                receive(&mut stream)
            )
            .await?
            .ok_or("lost arrival")?;
            if name == "InterfacesAdded" {
                let event = arrival(&message).ok_or("unrecognized new removable volume")?;
                assert_eq!(event.path, path.as_str(), "wrong block path");
                assert_eq!(event.device, Some(42), "lost device identity");
                assert_eq!(Some(event.sender.as_str()), service.unique_name().map(|n| n.as_str()));
            } else {
                assert!(arrival(&message).is_none(), "must not remount on property changes");
            }
        }
        Ok(())
    }
}
