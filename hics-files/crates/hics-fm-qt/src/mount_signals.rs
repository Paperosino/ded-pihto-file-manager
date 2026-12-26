//! Listen without activating UDisks. Kernel readiness remains authoritative.
use zbus::{Connection, MatchRule, MessageStream, export::futures_core::Stream, message::Type};
async fn listen(bus: &Connection) -> zbus::Result<MessageStream> {
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.UDisks2")?
        .path_namespace("/org/freedesktop/UDisks2")?
        .build();
    MessageStream::for_match_rule(rule, bus, Some(64)).await
}
async fn receive(stream: &mut MessageStream) -> bool {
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
            return true;
        }
    }
    false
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
    while receive(&mut stream).await {
        let _snapshot = hics_fm_vfs::mounts::MountPlan::load().await;
    }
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
                .await?,
                "missing signal {name}"
            );
        }
        Ok(())
    }
}
