//! Listen without activating UDisks. Kernel readiness remains authoritative.
use hics_fm_storage::automount::Arrival;
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock},
    time::Duration,
};
use tokio::sync::{mpsc, watch};
use zbus::zvariant::{OwnedObjectPath, OwnedValue};
use zbus::{Connection, MatchRule, MessageStream, export::futures_core::Stream, message::Type};
type FailureNotice = Arc<dyn Fn() + Send + Sync>;
type Request = (Arrival, FailureNotice);
static POLICY: LazyLock<watch::Sender<Option<FailureNotice>>> =
    LazyLock::new(|| watch::channel(None).0);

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
    type Interfaces = HashMap<String, HashMap<String, OwnedValue>>;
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

struct CancelMount(hics_fm_storage::Cancellable);
impl Drop for CancelMount {
    fn drop(&mut self) {
        hics_fm_storage::cancel(&self.0);
    }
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
        .sender("org.freedesktop.UDisks2")?
        .path_namespace("/org/freedesktop/UDisks2")?
        .build();
    MessageStream::for_match_rule(rule, bus, Some(64)).await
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
/// Run as an owned desktop task until the bus disconnects or the window session exits.
pub async fn monitor_mounts() {
    let ((), kernel) = tokio::join!(monitor_bus(), hics_fm_backend_local::monitor_namespace(None));
    if kernel.is_err() {
        hics_fm_vfs::mounts::invalidate();
    }
}
async fn monitor_bus() {
    let Ok(bus) = Connection::system().await else { return };
    let Ok(mut stream) = listen(&bus).await else { return };
    let (requests, queue) = mpsc::channel(32);
    let watch = async move {
        while let Some(message) = receive(&mut stream).await {
            let handler = POLICY.borrow().clone();
            if let Some(notice) = handler {
                if let Some(event) = arrival(&message) {
                    if let Err(error) = requests.try_send((event, notice)) {
                        let (_, failed) = error.into_inner();
                        failed();
                    }
                }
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
        let service = zbus::connection::Builder::address(address.trim())?.build().await?;
        service.request_name("org.freedesktop.UDisks2").await?;
        let client = zbus::connection::Builder::address(address.trim())?.build().await?;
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
                HashMap::from([("DeviceNumber", OwnedValue::from(42u64))]),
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
