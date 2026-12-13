//! Worker-only storage adapters. Never persist or log the supplied network address.
pub use gio::Cancellable;
use gio::{
    glib::{self, Variant, variant::ObjectPath},
    prelude::*,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, os::unix::ffi::OsStrExt, path::Path};
type Result<T> = std::result::Result<T, &'static str>;
const SERVICE: &str = "org.freedesktop.UDisks2";
const ROOT: &str = "/org/freedesktop/UDisks2";
const FS: &str = "org.freedesktop.UDisks2.Filesystem";
type Props = BTreeMap<String, Variant>;
type Objects = BTreeMap<ObjectPath, BTreeMap<String, Props>>;
fn local(path: &Path) -> Result<String> {
    if !path.is_absolute() || path.components().any(|part| part == std::path::Component::ParentDir)
    {
        return Err("invalid");
    }
    hics_fm_core::Uri::from_absolute_bytes(path.as_os_str().as_bytes())
        .map(|u| u.to_string())
        .map_err(|_| "invalid")
}
fn address(text: &str) -> Result<glib::Uri> {
    if text.len() > 4096 || text.chars().any(|c| c.is_control() || c.is_whitespace() || c == '\\') {
        return Err("invalid");
    }
    let uri = glib::Uri::parse(text, glib::UriFlags::NONE).map_err(|_| "invalid")?;
    if !matches!(uri.scheme().as_str(), "sftp" | "smb" | "davs")
        || uri.host().is_none_or(|s| s.is_empty())
        || uri.userinfo().is_some()
        || uri.query().is_some()
        || uri.fragment().is_some()
        || uri.port() == 0
        || uri.path().chars().any(char::is_control)
    {
        return Err("invalid");
    }
    Ok(uri)
}
fn network(text: &str, cancel: &Cancellable) -> Result<Value> {
    let uri = address(text)?;
    let context = glib::MainContext::new();
    context
        .with_thread_default(|| {
            if !gio::Vfs::default().supported_uri_schemes().contains(&uri.scheme()) {
                return Err("unsupported");
            }
            let file = gio::File::for_uri(text);
            let loop_ = glib::MainLoop::new(Some(&context), false);
            let outcome = std::rc::Rc::new(std::cell::Cell::new(false));
            let success = outcome.clone();
            let done = loop_.clone();
            file.mount_enclosing_volume(
                gio::MountMountFlags::NONE,
                None::<&gio::MountOperation>,
                Some(cancel),
                move |result| {
                    success.set(
                        result.is_ok()
                            || result.is_err_and(|e| e.matches(gio::IOErrorEnum::AlreadyMounted)),
                    );
                    done.quit();
                },
            );
            loop_.run();
            if cancel.is_cancelled() {
                return Err("cancelled");
            }
            if !outcome.get() {
                return Err("connection");
            }
            let path = file.path().ok_or("noBridge")?;
            if !file
                .query_file_type(gio::FileQueryInfoFlags::NONE, Some(cancel))
                .eq(&gio::FileType::Directory)
            {
                return Err("connection");
            }
            Ok(json!({"open":local(&path)?}))
        })
        .map_err(|_| "connection")?
}
fn map_error(error: glib::Error) -> &'static str {
    match gio::DBusError::remote_error(&error).as_deref() {
        Some("org.freedesktop.UDisks2.Error.DeviceBusy") => "busy",
        Some(name) if name.starts_with("org.freedesktop.UDisks2.Error.NotAuthorized") => "denied",
        Some("org.freedesktop.DBus.Error.ServiceUnknown") => "unavailable",
        _ if error.matches(gio::IOErrorEnum::Cancelled) => "cancelled",
        _ => "device",
    }
}
fn devices(bus: &gio::DBusConnection, cancel: &Cancellable) -> Result<Vec<Value>> {
    let reply = bus
        .call_sync(
            Some(SERVICE),
            ROOT,
            "org.freedesktop.DBus.ObjectManager",
            "GetManagedObjects",
            None,
            None,
            gio::DBusCallFlags::NONE,
            5000,
            Some(cancel),
        )
        .map_err(map_error)?;
    let (objects,) = reply.get::<(Objects,)>().ok_or("device")?;
    let mut rows = Vec::new();
    for (id, interfaces) in objects {
        let Some(block) = interfaces.get("org.freedesktop.UDisks2.Block") else { continue };
        let Some(filesystem) = interfaces.get(FS) else { continue };
        if ["HintIgnore", "HintSystem"]
            .iter()
            .any(|key| block.get(*key).and_then(Variant::get::<bool>).unwrap_or(true))
        {
            continue;
        }
        let Some(device) = block.get("DeviceNumber").and_then(Variant::get::<u64>) else {
            continue;
        };
        let Some(node) = block.get("Device").and_then(Variant::get::<Vec<u8>>) else { continue };
        let label = block.get("IdLabel").and_then(Variant::str).filter(|s| !s.is_empty());
        let uuid = block.get("IdUUID").and_then(Variant::str).unwrap_or_default();
        let mounts =
            filesystem.get("MountPoints").and_then(Variant::get::<Vec<Vec<u8>>>).ok_or("device")?;
        let path = mounts
            .first()
            .map(|b| Path::new(std::ffi::OsStr::from_bytes(b.strip_suffix(&[0]).unwrap_or(b))));
        let uri = path.map(local).transpose()?.unwrap_or_default();
        let node = String::from_utf8_lossy(node.strip_suffix(&[0]).unwrap_or(&node));
        rows.push(json!({"id":id.as_str(),"device":device.to_string(),"uuid":uuid,"label":label.unwrap_or(&node),"uri":uri}));
    }
    Ok(rows)
}
/// Run off the UI thread. Revalidate the device record immediately before any request.
pub fn execute(action: &str, input: &str, cancel: &Cancellable) -> Result<Value> {
    if action == "connect" {
        return network(input, cancel);
    }
    if !matches!(action, "list" | "mount" | "unmount") {
        return Err("invalid");
    }
    let bus = gio::bus_get_sync(gio::BusType::System, Some(cancel)).map_err(|_| "unavailable")?;
    let rows = devices(&bus, cancel)?;
    if action == "list" {
        return Ok(json!({"rows":rows}));
    }
    let requested: Value = serde_json::from_str(input).map_err(|_| "invalid")?;
    let row = rows.iter().find(|r| **r == requested).ok_or("changed")?;
    let mount = action == "mount";
    if mount != row["uri"].as_str().is_some_and(str::is_empty) {
        return Err("changed");
    }
    let reply = bus
        .call_sync(
            Some(SERVICE),
            row["id"].as_str().ok_or("invalid")?,
            FS,
            if mount { "Mount" } else { "Unmount" },
            Some(&(Props::new(),).to_variant()),
            None,
            gio::DBusCallFlags::ALLOW_INTERACTIVE_AUTHORIZATION,
            25000,
            Some(cancel),
        )
        .map_err(map_error)?;
    if mount {
        let (path,) = reply.get::<(String,)>().ok_or("device")?;
        Ok(json!({"open":local(Path::new(&path))?}))
    } else {
        Ok(json!({"rows":devices(&bus,cancel)?}))
    }
}

/// Signal cancellation to a blocking D-Bus call or GLib async operation.
pub fn cancel(token: &Cancellable) {
    token.cancel();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_only_supported_addresses_without_credentials() {
        for text in [
            "sftp://example.invalid:2222/docs",
            "smb://example.invalid/share",
            "davs://example.invalid/folder%20name",
        ] {
            assert!(address(text).is_ok());
        }
        for text in [
            "file:///home",
            "sftp:///no-host",
            "sftp://user:pw@example.invalid/",
            "smb://host/?key=1",
            "davs://host/#x",
            "sftp://host/%0a",
        ] {
            assert!(address(text).is_err());
        }
    }
}
