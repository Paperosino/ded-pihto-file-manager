//! Send one bounded request to an already running HICS Files, without service activation.
use super::Usage;
use std::{error::Error, ffi::OsString, time::Duration};
pub(super) fn dispatch(select: bool, args: Vec<OsString>) -> Result<(), Box<dyn Error>> {
    if args.is_empty() || args.len() > if select { 50 } else { 5 } {
        return Err(Usage("expected 1–5 folders or 1–50 items").into());
    }
    let mut uris = Vec::new();
    for arg in args {
        if let Some(text) = arg.to_str() {
            if hics_fm_core::remote_navigation_address(text).is_some() {
                uris.push(text.to_owned());
                continue;
            }
            if text.starts_with("archive://") && text.len() <= 16384 {
                let uri =
                    hics_fm_core::Uri::parse(text).map_err(|_| Usage("invalid archive URI"))?;
                uris.push(uri.as_str().to_owned());
                continue;
            }
        }
        let uri = crate::extract::absolute(&arg)
            .map_err(|_| Usage("expected absolute path or supported navigation URI"))?;
        if !uri.is_local() || uri.as_str().len() > 16384 {
            return Err(Usage("unsupported or oversized URI").into());
        }
        uris.push(uri.as_str().to_owned());
    }
    let token = std::env::var("XDG_ACTIVATION_TOKEN").unwrap_or_default();
    let method = if select { "ShowItems" } else { "ShowFolders" };
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(3), async {
            let bus = zbus::Connection::session().await?;
            let proxy = zbus::fdo::DBusProxy::new(&bus).await?;
            let owner =
                proxy.get_name_owner(zbus::names::BusName::try_from("org.hics.Files")?).await?;
            bus.call_method(
                Some(owner.as_str()),
                "/org/hics/Files",
                Some("org.freedesktop.FileManager1"),
                method,
                &(uris, token),
            )
            .await?;
            Ok::<_, Box<dyn Error>>(())
        })
        .await?
    })
}

// The GUI is non-dumpable. Documents needs to inspect the caller's mount
// namespace, so perform just this read-only exchange outside the GUI.
pub(super) fn receive_transfer() -> Result<(), Box<dyn Error>> {
    use std::io::Read;
    let mut key = String::new();
    std::io::stdin().take(257).read_to_string(&mut key)?;
    if key.is_empty() || key.len() > 256 || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(Usage("invalid key").into());
    }
    let names = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async { tokio::time::timeout(Duration::from_secs(8), paths(&key)).await })??;
    if names.is_empty() || names.len() > 32 || names.iter().any(|name| name.len() > 4096) {
        return Err(Usage("invalid file list").into());
    }
    serde_json::to_writer(std::io::stdout().lock(), &names)?;
    Ok(())
}

async fn paths(key: &str) -> Result<Vec<String>, zbus::Error> {
    use std::collections::HashMap;
    let bus = zbus::Connection::session().await?;
    let options = HashMap::<&str, zbus::zvariant::Value<'_>>::new();
    let reply = bus
        .call_method(
            Some("org.freedesktop.portal.Documents"),
            "/org/freedesktop/portal/documents",
            Some("org.freedesktop.portal.FileTransfer"),
            "RetrieveFiles",
            &(key, options),
        )
        .await?;
    reply.body().deserialize()
}

/// Only forward inherited read/write regular descriptors. No pathname argument.
/// The desktop portal inspects the caller's namespace, unavailable for the
/// non-dumpable GUI. The parent owns admission, the journal and reconciliation.
pub(super) fn trash_fd() -> Result<u32, Box<dyn Error>> {
    use rustix::fs::{OFlags, fcntl_getfl};
    use std::os::fd::AsFd;
    let input = std::io::stdin();
    let file = std::fs::File::from(input.as_fd().try_clone_to_owned()?);
    if !file.metadata()?.is_file() || !fcntl_getfl(&file)?.contains(OFlags::RDWR) {
        return Err(Usage("expected a writable file descriptor").into());
    }
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
        let Ok(bus) = zbus::Connection::session().await else { return Ok(0) };
        let reply = bus
            .call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.Trash"),
                "TrashFile",
                &(zbus::zvariant::Fd::from(&file),),
            )
            .await?;
        Ok(reply.body().deserialize::<u32>()?)
    })
}
