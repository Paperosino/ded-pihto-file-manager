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
