//! Worker-only storage adapters. Persist validated connection metadata only on explicit save.
mod admission;
pub mod automount;
mod connection;
mod gio_worker;
pub mod metrics;
pub mod progress;
pub mod protocol;
pub use admission::Admission;
pub mod goa;
pub mod mount_prompt;
mod mtp;
pub mod native;
pub mod places;
mod profile;
pub use profile::StoragePaths;
mod removal;
mod routes;
mod shares;
pub use gio::Cancellable;
use gio::{
    glib::{self, Variant, variant::ObjectPath},
    prelude::*,
};
use serde_json::{Value, json};
pub use shares::isolated::mounted_probe_process;
pub use shares::{MountedKind, listing_kind};
use std::{collections::BTreeMap, os::unix::ffi::OsStrExt, path::Path};
mod error;
pub use error::StorageError;
const SERVICE: &str = "org.freedesktop.UDisks2";
const ROOT: &str = "/org/freedesktop/UDisks2";
const DRIVE: &str = "org.freedesktop.UDisks2.Drive";
const BLOCK: &str = "org.freedesktop.UDisks2.Block";
const FS: &str = "org.freedesktop.UDisks2.Filesystem";
type Result<T> = std::result::Result<T, StorageError>;
type Props = BTreeMap<String, Variant>;
type Objects = BTreeMap<ObjectPath, BTreeMap<String, Props>>;
fn local(path: &Path) -> Result<String> {
    if !path.is_absolute() || path.components().any(|part| part == std::path::Component::ParentDir)
    {
        return Err(crate::StorageError::Invalid);
    }
    hics_fm_core::Uri::from_absolute_bytes(path.as_os_str().as_bytes())
        .map(|u| u.to_string())
        .map_err(|_| crate::StorageError::Invalid)
}
// Reject encoded/non-ASCII authorities before GLib or URL can apply IDNA.
// Preserve the original spelling of path bytes, including percent escapes.
fn canonical_server(text: &str) -> Result<String> {
    let (scheme, rest) = text.split_once("://").ok_or(StorageError::Invalid)?;
    let authority = rest.split('/').next().ok_or(StorageError::Invalid)?;
    if !authority.is_ascii() || authority.contains('%') {
        return Err(StorageError::Invalid);
    }
    Ok(format!(
        "{}://{}{}",
        scheme.to_ascii_lowercase(),
        authority.to_ascii_lowercase(),
        rest.strip_prefix(authority).ok_or(StorageError::Invalid)?
    ))
}
/// Pure admission check before asking for credentials. The backend still
/// validates again at use time, independently of any UI checks.
pub fn valid_server_address(text: &str) -> bool {
    address(text).is_ok()
}
fn address(text: &str) -> Result<glib::Uri> {
    if text.len() > 4096 || text.chars().any(|c| c.is_control() || c.is_whitespace() || c == '\\') {
        return Err(crate::StorageError::Invalid);
    }
    let canonical = canonical_server(text)?;
    let (scheme, rest) = canonical.split_once("://").ok_or(crate::StorageError::Invalid)?;
    let authority = rest.split('/').next().unwrap_or(rest);
    let parse_text = if matches!(scheme, "mtp" | "gphoto2" | "afc" | "obex")
        && authority.starts_with('[')
    {
        let Some(inner) = authority.strip_prefix('[').and_then(|v| v.strip_suffix(']')) else {
            return Err(crate::StorageError::Invalid);
        };
        if inner.is_empty()
            || !inner
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | ',' | '-' | '_'))
        {
            return Err(crate::StorageError::Invalid);
        }
        format!("{scheme}://device{}", rest.strip_prefix(authority).ok_or(StorageError::Invalid)?)
    } else {
        canonical
    };
    let uri = glib::Uri::parse(&parse_text, glib::UriFlags::NONE)
        .map_err(|_| crate::StorageError::Invalid)?;
    if !matches!(
        uri.scheme().as_str(),
        "sftp"
            | "smb"
            | "davs"
            | "dav"
            | "ftp"
            | "ftps"
            | "s3"
            | "nfs"
            | "mtp"
            | "gphoto2"
            | "afc"
            | "obex"
            | "google-drive"
            | "onedrive"
            | "owncloud"
            | "nextcloud"
    ) || uri.host().is_none_or(|s| s.is_empty())
        || uri.userinfo().is_some()
        || uri.query().is_some()
        || uri.fragment().is_some()
        || uri.port() == 0
        || uri.path().chars().any(char::is_control)
    {
        return Err(crate::StorageError::Invalid);
    }
    // Validate before either URI parser can collapse literal or encoded dot segments.
    let (_, raw) = text.split_once("://").ok_or(crate::StorageError::Invalid)?;
    for segment in raw.split('/').skip(1).filter(|v| !v.is_empty()) {
        let name = percent_encoding::percent_decode_str(segment)
            .decode_utf8()
            .map_err(|_| crate::StorageError::Invalid)?;
        if !native::component(uri.scheme().as_str(), &name) {
            return Err(crate::StorageError::Invalid);
        }
    }
    Ok(uri)
}
fn network_error(error: &glib::Error) -> crate::StorageError {
    use gio::IOErrorEnum as Io;
    let code = match error.kind::<Io>() {
        Some(Io::PermissionDenied) => crate::StorageError::SignIn,
        Some(Io::HostNotFound | Io::HostUnreachable | Io::NetworkUnreachable) => {
            crate::StorageError::Offline
        },
        Some(Io::ConnectionRefused) => crate::StorageError::Refused,
        Some(Io::TimedOut) => crate::StorageError::Timeout,
        Some(Io::NotFound | Io::NotDirectory) => crate::StorageError::MissingFolder,
        Some(Io::NotSupported) => crate::StorageError::Unsupported,
        Some(Io::Cancelled) => crate::StorageError::Cancelled,
        _ => crate::StorageError::Connection,
    };
    use gio::glib::error::ErrorDomain;
    match error.kind::<Io>().and_then(|e| u32::try_from(e.code()).ok()) {
        Some(reason) => protocol::status("GIO", reason, code),
        None => code,
    }
}
/// Recognize the mount component, never provider names in a user's subdirectory.
/// DAV(S) may be a GOA cloud account, so avoid enumerating those folders too.
pub fn cloud_mount(path: &[u8]) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let base = glib::user_runtime_dir();
    if !base.is_absolute() {
        return false;
    }
    let root = base.join("gvfs");
    cloud_under(std::path::Path::new(std::ffi::OsStr::from_bytes(path)), &root)
}

fn cloud_under(path: &std::path::Path, root: &std::path::Path) -> bool {
    let Some(name) = path
        .strip_prefix(root)
        .ok()
        .and_then(|p| p.iter().next())
        .and_then(std::ffi::OsStr::to_str)
    else {
        return false;
    };
    matches!(
        name.split_once(':'),
        Some(("google-drive" | "onedrive" | "owncloud" | "nextcloud" | "dav" | "davs", _))
    )
}

fn cloud(text: &str) -> Result<Option<String>> {
    let Some((scheme, rest)) = text.split_once("://") else {
        return Ok(None);
    };
    let scheme = scheme.to_ascii_lowercase();
    if !matches!(scheme.as_str(), "google-drive" | "onedrive" | "owncloud" | "nextcloud") {
        return Ok(None);
    }
    let host = rest.split('/').next().unwrap_or_default();
    if host.is_empty()
        || host.contains([':', '%'])
        || text.len() > 4096
        || rest.contains(['?', '#', '\\'])
        || text.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(crate::StorageError::Invalid);
    }
    for part in rest.split('/').skip(1) {
        let name = percent_encoding::percent_decode_str(part)
            .decode_utf8()
            .map_err(|_| crate::StorageError::Invalid)?;
        if !name.is_empty() && !native::component(&scheme, &name) {
            return Err(crate::StorageError::Invalid);
        }
    }
    Ok(Some(scheme))
}
fn network(text: &str, cancel: &Cancellable) -> Result<Value> {
    network_with(text, cancel, mount_gvfs)
}
fn network_with(
    text: &str,
    cancel: &Cancellable,
    mount: impl FnOnce(&str, &str, &Cancellable) -> Result<Value>,
) -> Result<Value> {
    if let Some(scheme) = cloud(text)? {
        return mount(text, &scheme, cancel);
    }
    let uri = address(text)?;
    if uri.scheme() == "s3" {
        return Err(crate::StorageError::Unsupported);
    }
    let scheme = uri.scheme();
    let host = if matches!(scheme.as_str(), "sftp" | "ftp" | "ftps" | "smb" | "s3" | "davs") {
        native::endpoint(text)?.host_str().ok_or(crate::StorageError::Invalid)?.to_owned()
    } else {
        native::admission_host(text)?
    };
    let _reservation = admission::HostLease::reserve_host(&host)?;
    let result = mount(&canonical_server(text)?, scheme.as_str(), cancel);
    if scheme == "smb" {
        return smb_referral_result(result);
    }
    result
}

// GVfs resolves DFS itself. Do not guess a target or follow it with a
// second client. A failed referral can also mean an ordinary missing share.
fn smb_referral_result(result: Result<Value>) -> Result<Value> {
    match result {
        Err(
            crate::StorageError::Connection
            | crate::StorageError::MissingFolder
            | crate::StorageError::Offline
            | crate::StorageError::Refused,
        ) => Err(crate::StorageError::SmbReferral),
        other => other,
    }
}
fn mount_gvfs(text: &str, scheme: &str, cancel: &Cancellable) -> Result<Value> {
    mount_interactive(text, scheme, cancel, None)
}

fn mount_interactive(
    text: &str,
    scheme: &str,
    cancel: &Cancellable,
    prompt: Option<tokio::sync::mpsc::Sender<mount_prompt::Challenge>>,
) -> Result<Value> {
    let _connection = connection::ConnectionId::start(scheme);
    if cancel.is_cancelled() {
        return Err(crate::StorageError::Cancelled);
    }
    gio_worker::run(text, scheme, cancel, prompt)
}

// Only the supervised worker may enter the GLib main loop or issue query_info.
fn mount_in_worker(
    text: &str,
    scheme: &str,
    cancel: &Cancellable,
    prompt: Option<std::os::unix::net::UnixStream>,
) -> Result<Value> {
    let context = glib::MainContext::new();
    context
        .with_thread_default(|| {
            if !gio::Vfs::default()
                .supported_uri_schemes()
                .iter()
                .any(|item| item.as_str() == scheme)
            {
                return Err(crate::StorageError::Unsupported);
            }
            let file = gio::File::for_uri(text);
            let loop_ = glib::MainLoop::new(Some(&context), false);
            let outcome = std::rc::Rc::new(std::cell::Cell::new(None));
            let success = outcome.clone();
            let done = loop_.clone();
            let operation = prompt.map(|socket| {
                mount_prompt::operation(
                    move |challenge| gio_worker::ask(&socket, challenge).is_ok(),
                    cancel.clone(),
                )
            });
            file.mount_enclosing_volume(
                gio::MountMountFlags::NONE,
                operation.as_ref(),
                Some(cancel),
                move |result| {
                    success.set(Some(match result {
                        Ok(()) => Ok(()),
                        Err(e) if e.matches(gio::IOErrorEnum::AlreadyMounted) => Ok(()),
                        Err(e) => Err(network_error(&e)),
                    }));
                    done.quit();
                },
            );
            loop_.run();
            if cancel.is_cancelled() {
                return Err(crate::StorageError::Cancelled);
            }
            outcome.get().ok_or(crate::StorageError::Connection)??;
            let path = file.path().ok_or(crate::StorageError::NoBridge)?;
            let info = file
                .query_info("standard::type", gio::FileQueryInfoFlags::NONE, Some(cancel))
                .map_err(|e| network_error(&e))?;
            if info.file_type() != gio::FileType::Directory {
                return Err(crate::StorageError::MissingFolder);
            }
            Ok(json!({"open":local(&path)?}))
        })
        .map_err(|_| crate::StorageError::Connection)?
}
fn block_object(path: &str) -> bool {
    path.strip_prefix("/org/freedesktop/UDisks2/block_devices/").is_some_and(|name| {
        !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    })
}

fn map_error(error: glib::Error) -> crate::StorageError {
    match gio::DBusError::remote_error(&error).as_deref() {
        Some("org.freedesktop.DBus.Error.AccessDenied") => crate::StorageError::Denied,
        Some("org.freedesktop.UDisks2.Error.DeviceBusy") => crate::StorageError::Busy,
        Some(name) if name.starts_with("org.freedesktop.UDisks2.Error.NotAuthorized") => {
            crate::StorageError::Denied
        },
        Some("org.freedesktop.DBus.Error.ServiceUnknown") => crate::StorageError::Unavailable,
        _ if error.matches(gio::IOErrorEnum::Cancelled) => crate::StorageError::Cancelled,
        _ => crate::StorageError::Device,
    }
}
fn devices(bus: &gio::DBusConnection, cancel: &Cancellable) -> Result<Vec<Value>> {
    volume_rows(&managed_objects(bus, SERVICE, cancel)?)
}
fn managed_objects(
    bus: &gio::DBusConnection,
    owner: &str,
    cancel: &Cancellable,
) -> Result<Objects> {
    let reply = bus
        .call_sync(
            Some(owner),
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
    let (objects,) = reply.get::<(Objects,)>().ok_or(crate::StorageError::Device)?;
    Ok(objects)
}

fn device_type(fs: &str) -> bool {
    !hics_fm_vfs::mounts::pseudo(fs.as_bytes())
        && !matches!(
            fs,
            "nfs"
                | "nfs4"
                | "cifs"
                | "smb3"
                | "smbfs"
                | "9p"
                | "davfs"
                | "davfs2"
                | "sshfs"
                | "ceph"
                | "afs"
                | "sys"
                | "dev"
        )
        && !fs.starts_with("fuse.")
        && !fs.starts_with("cgroup")
}
fn same_device(current: &Value, request: &Value) -> bool {
    ["id", "device", "uuid", "drive", "uri", "volumeId", "label"]
        .iter()
        .all(|field| current.get(*field) == request.get(*field))
}
/// Mounted user volumes without opening mountpoints or querying capacity.
///
/// # Errors
/// Returns the discovery error if UDisks is unavailable or malformed.
pub fn mounted_places(cancel: &Cancellable) -> Result<String> {
    let bus = gio::bus_get_sync(gio::BusType::System, Some(cancel))
        .map_err(|_| StorageError::Unavailable)?;
    let objects = managed_objects(&bus, SERVICE, cancel)?;
    let rows = collect_volumes(&objects, false)?;
    serde_json::to_string(&rows).map_err(|_| StorageError::Device)
}

fn volume_rows(objects: &Objects) -> Result<Vec<Value>> {
    collect_volumes(objects, true)
}

fn collect_volumes(objects: &Objects, details: bool) -> Result<Vec<Value>> {
    let mut rows = Vec::new();
    let mut ejectable = std::collections::BTreeSet::new();
    for (path, interfaces) in objects {
        if interfaces
            .get(DRIVE)
            .and_then(|drive| drive.get("Ejectable"))
            .and_then(Variant::get::<bool>)
            == Some(true)
        {
            ejectable.insert(path.as_str());
        }
    }
    // All partitions matter here, including those hidden from the picker.
    for interfaces in objects.values() {
        let Some(block) = interfaces.get(BLOCK) else { continue };
        let Some(drive) = block.get("Drive").and_then(Variant::str) else { continue };
        if block.get("HintSystem").and_then(Variant::get::<bool>) != Some(false)
            || interfaces.get(FS).is_some_and(|props| {
                props
                    .get("MountPoints")
                    .and_then(Variant::get::<Vec<Vec<u8>>>)
                    .is_none_or(|paths| !paths.is_empty())
            })
        {
            ejectable.remove(drive);
        }
    }
    for (id, interfaces) in objects {
        if !block_object(id.as_str()) {
            continue;
        }
        let Some(block) = interfaces.get(BLOCK) else { continue };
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
        if block.get("IdType").and_then(Variant::str).is_some_and(|t| !device_type(t)) {
            continue;
        }
        let volume_id = |uuid: &str| {
            (!uuid.is_empty()).then(|| hics_fm_vfs::mounts::uuid_id(uuid.as_bytes()).0)
        };
        let uuid = block.get("IdUUID").and_then(Variant::str).unwrap_or_default();
        let mounts = filesystem
            .get("MountPoints")
            .and_then(Variant::get::<Vec<Vec<u8>>>)
            .ok_or(crate::StorageError::Device)?;
        let path = mounts
            .first()
            .map(|b| Path::new(std::ffi::OsStr::from_bytes(b.strip_suffix(&[0]).unwrap_or(b))));
        let node = String::from_utf8_lossy(node.strip_suffix(&[0]).unwrap_or(&node));
        if !details {
            let Some(root) = path.filter(|p| p.is_absolute() && *p != Path::new("/")) else {
                continue;
            };
            let uri = local(root)?;
            rows.push(json!({"id":id.as_str(),"label":label.unwrap_or(&node),
                "uri":uri,"path":root.to_str().unwrap_or(&uri)}));
            continue;
        }
        let uri = path.map(local).transpose()?.unwrap_or_default();
        let drive = block.get("Drive").and_then(Variant::str).filter(|d| ejectable.contains(*d));
        let physical = block
            .get("Drive")
            .and_then(Variant::str)
            .and_then(|path| objects.iter().find(|(k, _)| k.as_str() == path))
            .and_then(|(_, v)| v.get(DRIVE));
        let removable = physical.and_then(|d| d.get("Removable")).and_then(Variant::get::<bool>);
        let total = block.get("Size").and_then(Variant::get::<u64>).filter(|n| *n > 0);
        let mounted = path.and_then(|p| {
            use rustix::fs::{Mode, OFlags, fstat, fstatvfs, open};
            let fd = open(
                p,
                OFlags::PATH | OFlags::CLOEXEC | OFlags::DIRECTORY | OFlags::NOFOLLOW,
                Mode::empty(),
            )
            .ok()?;
            if fstat(&fd).ok()?.st_dev != device {
                return None;
            }
            let space = fstatvfs(&fd).ok()?;
            let capacity = space.f_blocks.checked_mul(space.f_frsize)?;
            let available = space.f_bavail.checked_mul(space.f_frsize)?;
            let readonly = space.f_flag.contains(rustix::fs::StatVfsMountFlags::RDONLY);
            (available <= capacity && capacity > 0).then_some((capacity, available, readonly))
        });
        let total = mounted.map(|v| v.0).or(total);
        let free = mounted.map(|v| v.1);
        let readonly = mounted.is_some_and(|v| v.2)
            || block.get("ReadOnly").and_then(Variant::get::<bool>).unwrap_or(false);
        rows.push(json!({"removable":removable,"totalBytes":total.map(|n|n.to_string()),"freeBytes":free.map(|n|n.to_string()),"readOnly":readonly,"drive":drive,"id":id.as_str(),"device":device.to_string(),"uuid":uuid,"volumeId":volume_id(uuid),"label":label.unwrap_or(&node),"uri":uri}));
    }
    if details {
        removal::attach(objects, &mut rows);
    }
    Ok(rows)
}
// Only disclose numeric PIDs for accessible processes, never command lines or paths.
// The snapshot is advisory. An empty list cannot establish that a volume is idle.
fn holders(uri: &str, cancel: &Cancellable) -> Vec<u32> {
    use std::{
        ffi::OsStr,
        fs,
        time::{Duration, Instant},
    };
    let mut pids = Vec::new();
    let Ok(location) = hics_fm_core::Uri::parse(uri) else { return pids };
    let root = Path::new(OsStr::from_bytes(location.local_bytes()));
    if root == Path::new("/") {
        return pids;
    }
    let Ok(processes) = fs::read_dir("/proc") else { return pids };
    let deadline = Instant::now() + Duration::from_millis(350);
    let expired = || cancel.is_cancelled() || Instant::now() >= deadline;
    for proc in processes.flatten() {
        if expired() || pids.len() >= 8 {
            break;
        }
        let Ok(pid) = proc.file_name().to_string_lossy().parse::<u32>() else { continue };
        let inside = |p| fs::read_link(p).is_ok_and(|path| path.starts_with(root));
        if inside(proc.path().join("cwd"))
            || fs::read_dir(proc.path().join("fd")).is_ok_and(|mut files| {
                files.by_ref().flatten().take_while(|_| !expired()).any(|fd| inside(fd.path()))
            })
        {
            pids.push(pid);
        }
    }
    pids.sort_unstable();
    pids
}
fn with_shares(mut rows: Vec<Value>, cancel: &Cancellable) -> Value {
    if let Ok(shares) = shares::list(cancel) {
        rows.extend(shares);
    }
    rows.extend(mtp::devices());
    json!({"rows":rows,"places":places::action("places","").ok().and_then(|v|v.get("places").cloned()).unwrap_or_else(||json!([]))})
}
fn confirmed_path(before: &Value, path: &Path, rows: &[Value]) -> Result<Value> {
    let uri = local(path).map_err(|_| crate::StorageError::Unconfirmed)?;
    let matches = rows.iter().any(|current| {
        ["id", "device", "uuid"].iter().all(|key| current.get(*key) == before.get(*key))
            && current.get("uri").and_then(Value::as_str) == Some(uri.as_str())
    });
    if matches { Ok(json!({"open":uri})) } else { Err(crate::StorageError::Unconfirmed) }
}
/// # Errors: returns an error when the operation fails.
/// Bound the caller's wait including admission. A blocked kernel call retains its
/// slot until it actually exits. Cancellation never unmounts the user's volume.
pub async fn request(
    action: &str,
    input: &str,
    cancel: Cancellable,
    slots: &'static tokio::sync::Semaphore,
) -> Result<Value> {
    request_interactive(action, input, cancel, slots, None).await
}

/// # Errors: returns an error when the operation fails.
/// Optional interactive channel for a user-initiated GVfs mount. GOA accounts
/// keep their own authorization and are never forwarded to the password fields.
pub async fn request_interactive(
    action: &str,
    input: &str,
    cancel: Cancellable,
    slots: &'static tokio::sync::Semaphore,
    prompt: Option<tokio::sync::mpsc::Sender<mount_prompt::Challenge>>,
) -> Result<Value> {
    if cancel.is_cancelled() {
        return Err(StorageError::Cancelled);
    }
    let (action, input) = (action.to_owned(), input.to_owned());
    let row = if action == "open" { serde_json::from_str::<Value>(&input).ok() } else { None };
    let admission = if action == "connect"
        || row.as_ref().is_some_and(|v| v.get("network").and_then(Value::as_bool) == Some(true))
    {
        Some(Admission::acquire(
            row.as_ref().and_then(|v| v.get("uri").and_then(Value::as_str)).unwrap_or(&input),
        )?)
    } else {
        None
    };
    let mtp = row.as_ref().is_some_and(|v| v.get("mtp").and_then(Value::as_bool) == Some(true));
    let fuse =
        mtp || row.as_ref().is_some_and(|v| v.get("fuse").and_then(Value::as_bool) == Some(true));
    let deadline = std::time::Duration::from_secs(if fuse { 4 } else { 30 });
    let work = cancel.clone();
    let task = async move {
        let foreground = if let Some(uri) = row
            .as_ref()
            .filter(|v| v.get("network").and_then(Value::as_bool) == Some(true))
            .and_then(|v| v.get("uri").and_then(Value::as_str))
            .and_then(|s| hics_fm_core::Uri::parse(s).ok())
        {
            hics_fm_vfs::mounts::listing_mount(&uri)
                .await
                .map(|(_, id)| hics_fm_vfs::mounts::Foreground::start(id))
        } else {
            None
        };
        let smb = action == "list" && routes::smb_available().await;
        let permit = slots.acquire().await.map_err(|_| crate::StorageError::Unavailable)?;
        tokio::task::spawn_blocking(protocol::worker(move || {
            let _permit = permit;
            let _admission = admission;
            let _foreground = foreground;
            if work.is_cancelled() {
                return Err(StorageError::Cancelled);
            }
            let mut value = if action == "connect"
                && prompt.is_some()
                && !input.starts_with("nfs://")
                && cloud(&input)?.is_none()
            {
                network_with(&input, &work, |text, scheme, cancel| {
                    mount_interactive(text, scheme, cancel, prompt)
                })?
            } else {
                execute(&action, &input, &work)?
            };
            if action == "list" {
                value
                    .as_object_mut()
                    .ok_or(crate::StorageError::Invalid)?
                    .insert("routes".into(), routes::load(smb));
            }
            Ok(value)
        }))
        .await
        .map_err(|_| crate::StorageError::Unavailable)?
    };
    let expired = if mtp { StorageError::MtpUnavailable } else { StorageError::Timeout };
    bounded_request(&cancel, deadline, expired, task).await
}

async fn bounded_request(
    cancel: &Cancellable,
    deadline: std::time::Duration,
    expired: StorageError,
    task: impl Future<Output = Result<Value>>,
) -> Result<Value> {
    // Dropping a JoinHandle detaches spawn_blocking. Signal GIO even when
    // the caller drops this future before our own deadline fires.
    struct Pending<'a>(Option<&'a Cancellable>);
    impl Drop for Pending<'_> {
        fn drop(&mut self) {
            if let Some(token) = self.0 {
                token.cancel();
            }
        }
    }
    let mut pending = Pending(Some(cancel));
    tokio::select! {
        // A completed mount wins a simultaneous late cancellation.
        biased;
        result = tokio::time::timeout(deadline, task) => {
            let value = result.map_err(|_| expired)?;
            pending.0 = None;
            value
        },
        _ = cancel.future() => Err(StorageError::Cancelled),
    }
}

/// # Errors: returns an error when the operation fails.
/// Run off the UI thread. Revalidate the device record immediately before any request.
pub fn execute(action: &str, input: &str, cancel: &Cancellable) -> Result<Value> {
    if matches!(action, "places" | "savePlace" | "removePlace" | "snapshot") {
        return places::action(action, input);
    }
    if action == "connect" && input.starts_with("nfs://") {
        return shares::nfs::resolve(input, cancel);
    }
    if action == "connect" {
        return network(input, cancel);
    }
    if !matches!(action, "list" | "mount" | "unmount" | "eject" | "safeEject" | "open") {
        return Err(crate::StorageError::Invalid);
    }
    let bus = || {
        gio::bus_get_sync(gio::BusType::System, Some(cancel))
            .map_err(|_| crate::StorageError::Unavailable)
    };
    if action == "list" {
        return match bus().and_then(|b| devices(&b, cancel)) {
            Ok(rows) => Ok(with_shares(rows, cancel)),
            Err(code) => {
                let mut response = with_shares(Vec::new(), cancel);
                response.as_object_mut().ok_or(code)?.insert("failure".into(), json!(code.code()));
                Ok(response)
            },
        };
    }
    let requested: Value = serde_json::from_str(input).map_err(|_| crate::StorageError::Invalid)?;
    if requested.get("mtp").and_then(Value::as_bool) == Some(true) {
        return if action == "open" {
            mtp::open(&requested, cancel)
        } else {
            Err(crate::StorageError::Invalid)
        };
    }
    if requested.get("network").and_then(Value::as_bool) == Some(true) {
        return if action == "open" {
            shares::open(&requested, cancel)
        } else {
            Err(crate::StorageError::Invalid)
        };
    }
    let bus = bus()?;
    let rows = devices(&bus, cancel)?;
    let row =
        rows.iter().find(|r| same_device(r, &requested)).ok_or(crate::StorageError::Changed)?;
    if action == "open" {
        let uri = row
            .get("uri")
            .and_then(Value::as_str)
            .filter(|uri| !uri.is_empty())
            .ok_or(crate::StorageError::Changed)?;
        return Ok(json!({"open":uri}));
    }
    if action == "safeEject" {
        return removal::execute(&bus, row, &requested, cancel);
    }
    if action == "eject" {
        let drive = row.get("drive").and_then(Value::as_str).ok_or(crate::StorageError::Changed)?;
        bus.call_sync(
            Some(SERVICE),
            drive,
            DRIVE,
            "Eject",
            Some(&(Props::new(),).to_variant()),
            None,
            gio::DBusCallFlags::ALLOW_INTERACTIVE_AUTHORIZATION,
            25000,
            Some(cancel),
        )
        .map_err(map_error)?;
        return Ok(with_shares(
            devices(&bus, cancel).map_err(|_| crate::StorageError::Unconfirmed)?,
            cancel,
        ));
    }
    let mount = action == "mount";
    if mount != row.get("uri").and_then(Value::as_str).is_some_and(str::is_empty) {
        return Err(crate::StorageError::Changed);
    }
    let reply = bus
        .call_sync(
            Some(SERVICE),
            row.get("id").and_then(Value::as_str).ok_or(crate::StorageError::Invalid)?,
            FS,
            if mount { "Mount" } else { "Unmount" },
            Some(&(Props::new(),).to_variant()),
            None,
            gio::DBusCallFlags::ALLOW_INTERACTIVE_AUTHORIZATION,
            25000,
            Some(cancel),
        )
        .map_err(map_error);
    let reply = match reply {
        Err(crate::StorageError::Busy) if !mount => {
            let pids = holders(
                row.get("uri").and_then(Value::as_str).ok_or(crate::StorageError::Changed)?,
                cancel,
            );
            return Ok(json!({"failure":"busy","holders":pids}));
        },
        result => result?,
    };

    if mount {
        let (path,) = reply.get::<(String,)>().ok_or(crate::StorageError::Unconfirmed)?;
        confirmed_path(
            row,
            Path::new(&path),
            &devices(&bus, cancel).map_err(|_| crate::StorageError::Unconfirmed)?,
        )
    } else {
        let after = devices(&bus, cancel).map_err(|_| crate::StorageError::Unconfirmed)?;
        if after.iter().any(|v| {
            v.get("id") == row.get("id") && v.get("uri").and_then(Value::as_str) != Some("")
        }) {
            return Err(crate::StorageError::Unconfirmed);
        }
        Ok(with_shares(after, cancel))
    }
}

/// Signal cancellation to a blocking D-Bus call or GLib async operation.
pub fn cancel(token: &Cancellable) {
    token.cancel();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn stalled_request_signals_gio_on_timeout_and_drop() {
        use std::{future::pending, time::Duration};

        let token = Cancellable::new();
        let result =
            bounded_request(&token, Duration::ZERO, StorageError::Timeout, pending()).await;
        assert!(
            matches!(result, Err(StorageError::Timeout)),
            "a stalled storage request must report a timeout"
        );
        assert!(token.is_cancelled(), "a storage timeout must cancel the GIO operation");

        let token = Cancellable::new();
        {
            let mut request = Box::pin(bounded_request(
                &token,
                Duration::from_secs(30),
                StorageError::Timeout,
                pending(),
            ));
            assert!(
                futures::poll!(&mut request).is_pending(),
                "the stalled request must remain pending before its deadline"
            );
            assert!(
                !token.is_cancelled(),
                "polling a pending request must leave its GIO token active"
            );
        }
        assert!(token.is_cancelled(), "dropping a pending request must cancel its GIO operation");
    }

    #[tokio::test]
    async fn finished_gio_request_wins_late_cancellation() -> Result<()> {
        let token = Cancellable::new();
        let actual = bounded_request(
            &token,
            std::time::Duration::from_secs(30),
            StorageError::Timeout,
            async {
                token.cancel();
                Ok(Value::Bool(true))
            },
        )
        .await?;
        assert_eq!(actual, Value::Bool(true));
        Ok(())
    }

    #[tokio::test]
    async fn completed_request_keeps_gio_token_live() -> Result<()> {
        let token = Cancellable::new();
        bounded_request(&token, std::time::Duration::from_secs(30), StorageError::Timeout, async {
            Ok(Value::Null)
        })
        .await?;
        assert!(!token.is_cancelled(), "successful completion must leave the GIO token active");
        Ok(())
    }

    #[test]
    fn show_items_dispatches_parent_to_gvfs_mount_boundary() -> Result<()> {
        let cancel = Cancellable::new();
        for (scheme, authority) in [
            ("dav", "dav.invalid"),
            ("mtp", "[usb:001,002]"),
            ("gphoto2", "[usb:003,004]"),
            ("afc", "device.invalid"),
            ("obex", "device.invalid"),
            ("nfs", "nfs.invalid"),
            ("google-drive", "account@example.invalid"),
            ("onedrive", "account@example.invalid"),
            ("owncloud", "account@example.invalid"),
            ("nextcloud", "account@example.invalid"),
        ] {
            let uri = format!("{scheme}://{authority}/dir%20one/");
            let result =
                network_with(&uri, &cancel, |target, backend, _| Ok(json!([target, backend])))?;
            assert_eq!(result, json!([uri, scheme]), "wrong parent or backend for {scheme}");
        }
        Ok(())
    }

    #[test]
    fn remote_admission_host_accepts_bracketed_device_uris() {
        for (uri, host) in [
            ("mtp://[usb:001,002]/", "usb:001,002"),
            ("gphoto2://[usb:003,004]/", "usb:003,004"),
            ("dav://example.invalid/docs", "example.invalid"),
            ("afc://device.invalid/", "device.invalid"),
        ] {
            assert_eq!(
                native::admission_host(uri).ok().as_deref(),
                Some(host),
                "admission host for {uri}"
            );
            assert!(address(uri).is_ok(), "storage address must accept {uri}");
        }
        for invalid in [
            "mtp://[usb:001,002]?x",
            "mtp://[usb:001,002]#x",
            "mtp://[usb:001,002]@evil/",
            "mtp://[unclosed/",
            "mtp://[usb:001,002]:1/",
            "MTP://[unclosed/",
        ] {
            assert!(address(invalid).is_err(), "malformed bracket address accepted: {invalid}");
            assert!(
                admission::Admission::acquire(invalid).is_err(),
                "malformed bracket admission accepted: {invalid}"
            );
        }
        assert_eq!(
            cloud("GOOGLE-DRIVE://viewer@example.invalid/").ok().flatten().as_deref(),
            Some("google-drive"),
            "cloud scheme must be case-insensitive"
        );
    }
    #[test]
    fn cloud_mount_components() {
        use std::path::Path;
        let root = Path::new("/run/user/42/gvfs");
        for provider in ["google-drive", "onedrive", "owncloud", "nextcloud", "dav", "davs"] {
            assert!(
                cloud_under(&root.join(format!("{provider}:host=example/folder")), root),
                "provider mount missed: {provider}"
            );
        }
        for other in ["smb-share:server=x/onedrive:id=x", "google-drive-backup:x", "local"] {
            assert!(
                !cloud_under(&root.join(other), root),
                "unrelated mount treated as cloud: {other:?}"
            );
        }
        assert!(
            !cloud_under(Path::new("/home/onedrive:id=x"), root),
            "cloud-looking name outside GVfs root classified as cloud"
        );
    }
    #[test]
    fn dfs_keeps_namespace_and_distinguishes_provider_failures() {
        use gio::IOErrorEnum as Io;
        let input = "smb://domain.invalid/public/Branch%20A/Reports";
        let cancel = Cancellable::new();
        let result = network_with(input, &cancel, |original, scheme, _| {
            assert_eq!(original, input);
            assert_eq!(scheme, "smb");
            Ok(json!({"open":"file:///fixture/gvfs/resolved/Reports"}))
        });
        assert_eq!(result, Ok(json!({"open":"file:///fixture/gvfs/resolved/Reports"})));
        for (failure, code) in [
            (Io::NotFound, "smbReferral"),
            (Io::HostUnreachable, "smbReferral"),
            (Io::PermissionDenied, "signIn"),
            (Io::Cancelled, "cancelled"),
            (Io::NotSupported, "unsupported"),
        ] {
            let result = network_with(input, &cancel, |_, _, _| {
                Err(network_error(&glib::Error::new(failure, "provider")))
            });
            assert_eq!(result.map_err(crate::StorageError::code), Err(code));
        }
        assert_eq!(
            network_with("smb://user@domain.invalid/share", &cancel, |_, _, _| Ok(Value::Null)),
            Err(crate::StorageError::Invalid)
        );
    }
    #[test]
    fn cloud_routes_only_to_gvfs() {
        let cancel = Cancellable::new();
        cancel.cancel();
        for scheme in ["google-drive", "onedrive", "owncloud", "nextcloud"] {
            let url = format!("{scheme}://account@example.invalid/docs");
            assert_eq!(cloud(&url).ok().flatten().as_deref(), Some(scheme));
            assert!(address(&url).is_err(), "invalid connection address accepted");
            assert_eq!(network(&url, &cancel), Err(crate::StorageError::Cancelled));
            for invalid in ["a:b@host", "a?token=x", "a#fragment", "host/%2e%2e", "host/%0a"] {
                assert_eq!(
                    cloud(&format!("{scheme}://{invalid}")),
                    Err(crate::StorageError::Invalid)
                );
            }
        }
    }
    #[test]
    fn never_navigate_after_device_replacement() {
        let before = json!({"id":"node","device":"42","uuid":"old","uri":""});
        let mut mounted = before.clone();
        mounted["uri"] = json!("file:///media/test");
        let path = Path::new("/media/test");
        assert!(
            confirmed_path(&before, path, std::slice::from_ref(&mounted)).is_ok(),
            "confirmed mount failed to resolve {path:?}"
        );
        for key in ["id", "device", "uuid", "uri"] {
            let mut changed = mounted.clone();
            changed[key] = json!("replacement");
            assert_eq!(
                confirmed_path(&before, path, &[changed]),
                Err(crate::StorageError::Unconfirmed)
            );
        }
        assert_eq!(confirmed_path(&before, path, &[]), Err(crate::StorageError::Unconfirmed));
        assert_eq!(
            execute("unmount", r#"{"network":true}"#, &Cancellable::new()),
            Err(crate::StorageError::Invalid)
        );
    }
    #[test]
    fn mount_only_targets_a_single_block_object() {
        let valid = "/org/freedesktop/UDisks2/block_devices/dm_2d0";
        assert!(block_object(valid), "rejected valid UDisks2 block device {valid}");
        for path in [
            "/org/freedesktop/UDisks2/drives/test",
            "/org/freedesktop/UDisks2/block_devices/",
            "/org/freedesktop/UDisks2/block_devices/test/child",
            "/org/freedesktop/UDisks2/block_devices/../test",
        ] {
            assert!(!block_object(path), "unexpected mount target {path}");
        }
    }
    #[test]
    fn device_filter_and_volatile_fields() {
        for kind in [
            "proc",
            "sys",
            "sysfs",
            "dev",
            "devtmpfs",
            "devpts",
            "cgroup2",
            "securityfs",
            "debugfs",
            "tracefs",
            "nfs4",
            "smb3",
            "cifs",
            "fuse.sshfs",
            "9p",
        ] {
            assert!(!device_type(kind), "unexpected device {kind}");
        }
        let a = json!({"id":"mock","device":"42","uuid":"abc","uri":"file:///media/test","freeBytes":"10"});
        let mut b = a.clone();
        b["freeBytes"] = json!("9");
        assert!(same_device(&a, &b), "free space is not identity");
        b["uuid"] = json!("def");
        assert!(!same_device(&a, &b), "replaced volume accepted");
    }
    #[test]
    fn sidebar_discovery_uses_metadata_even_for_unreachable_mounts()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let mut objects = Objects::new();
        for (i, root) in ["/media/A 1", "/media/B", "/", ""].into_iter().enumerate() {
            let block = Props::from([
                ("DeviceNumber".into(), 42u64.to_variant()),
                ("Device".into(), b"/dev/mock\0".to_vec().to_variant()),
                ("IdLabel".into(), "Twin".to_variant()),
                ("HintIgnore".into(), false.to_variant()),
                ("HintSystem".into(), false.to_variant()),
            ]);
            let points = if root.is_empty() { vec![] } else { vec![root.as_bytes().to_vec()] };
            objects.insert(
                ObjectPath::try_from(format!("/org/freedesktop/UDisks2/block_devices/test{i}"))?,
                BTreeMap::from([
                    (BLOCK.into(), block),
                    (FS.into(), Props::from([("MountPoints".into(), points.to_variant())])),
                ]),
            );
        }
        let rows = collect_volumes(&objects, false)?;
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["label"], rows[1]["label"]);
        assert_ne!(rows[0]["id"], rows[1]["id"]);
        assert_eq!(rows[0]["uri"], "file:///media/A%201");
        assert_eq!(rows[0]["path"], "/media/A 1");
        assert_eq!(rows[1]["uri"], "file:///media/B");
        assert_eq!(rows[0].get("freeBytes"), None);
        Ok(())
    }

    #[test]
    fn mounted_hidden_sibling_blocks_drive_ejection()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let drive = ObjectPath::try_from("/drives/test")?;
        let mut objects = Objects::new();
        objects.insert(
            drive.clone(),
            BTreeMap::from([(
                DRIVE.into(),
                Props::from([("Ejectable".into(), true.to_variant())]),
            )]),
        );
        for hidden in [false, true] {
            let block = Props::from([
                ("DeviceNumber".into(), 42u64.to_variant()),
                ("Device".into(), b"/dev/mock\0".to_vec().to_variant()),
                ("Drive".into(), drive.to_variant()),
                ("HintIgnore".into(), hidden.to_variant()),
                ("HintSystem".into(), false.to_variant()),
            ]);
            let paths = if hidden { vec![b"/media/other\0".to_vec()] } else { vec![] };
            let fs = Props::from([("MountPoints".into(), paths.to_variant())]);
            objects.insert(
                ObjectPath::try_from(if hidden {
                    "/org/freedesktop/UDisks2/block_devices/hidden"
                } else {
                    "/org/freedesktop/UDisks2/block_devices/visible"
                })?,
                BTreeMap::from([(BLOCK.into(), block), (FS.into(), fs)]),
            );
            let rows = volume_rows(&objects)?;
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0]["drive"].is_null(), hidden);
        }
        Ok(())
    }
    #[test]
    fn classify_provider_errors_without_leaking_details() {
        use gio::IOErrorEnum as Io;
        for (kind, code) in [
            (Io::HostNotFound, "offline"),
            (Io::HostUnreachable, "offline"),
            (Io::NetworkUnreachable, "offline"),
            (Io::ConnectionRefused, "refused"),
            (Io::TimedOut, "timeout"),
            (Io::PermissionDenied, "signIn"),
            (Io::NotFound, "missingFolder"),
            (Io::NotDirectory, "missingFolder"),
            (Io::NotSupported, "unsupported"),
            (Io::Cancelled, "cancelled"),
            (Io::Failed, "connection"),
        ] {
            assert_eq!(network_error(&glib::Error::new(kind, "private endpoint")).code(), code);
        }
        let cancel = Cancellable::new();
        cancel.cancel();
        assert_eq!(
            network("sftp://example.invalid/", &cancel),
            Err(crate::StorageError::Cancelled)
        );
    }
    #[test]
    fn host_case_without_idna() -> Result<()> {
        for scheme in ["sftp", "ftp", "ftps", "smb", "davs", "s3"] {
            let input = format!("{scheme}://ExAmPle.INVALID:2121/MiX%20Case");
            assert_eq!(address(&input)?.host().as_deref(), Some("example.invalid"));
            let parsed = native::endpoint(&input)?;
            assert_eq!(parsed.host_str(), Some("example.invalid"));
            assert_eq!(parsed.path(), "/MiX%20Case/");
            assert_eq!(parsed.port(), Some(2121));
            for host in ["bücher.invalid", "b%C3%BCcher.invalid"] {
                assert!(
                    native::endpoint(&format!("{scheme}://{host}/")).is_err(),
                    "unexpected IDNA"
                );
            }
        }
        assert_eq!(canonical_server("SFTP://[ABCD::1]/X")?, "sftp://[abcd::1]/X");
        Ok(())
    }
    #[test]
    fn accepts_only_supported_addresses_without_credentials() {
        for text in [
            "sftp://example.invalid:2222/docs",
            "ftp://example.invalid:2121/docs",
            "ftps://example.invalid:990/docs",
            "ftps://example.invalid/docs",
            "smb://example.invalid/share",
            "davs://example.invalid/folder%20name",
        ] {
            assert!(address(text).is_ok(), "valid storage address rejected");
        }
        for text in [
            "file:///home",
            "sftp:///no-host",
            "ftp://user:pw@example.invalid/",
            "ftp://host/%0d%0a",
            "ftps://host/%0d%0a",
            "ftps://user@example.invalid/",
            "sftp://user:pw@example.invalid/",
            "smb://guest:fixture-secret-check@example.invalid/share",
            "smb://guest%3Apass@example.invalid/share",
            "smb://host/?key=1",
            "davs://host/#x",
            "sftp://host/%0a",
        ] {
            assert!(address(text).is_err(), "unsupported storage address accepted");
        }
    }

    use super::admission::HostLease;
    #[test]
    fn host_budget_survives_worker_and_ignores_port_path_and_scheme() -> Result<()> {
        let reserve = |s: &str| HostLease::reserve(&super::native::endpoint(s)?);
        let first = reserve("sftp://TEAM.invalid.:222/a")?;
        let worker = first.clone();
        let _second = reserve("ftp://team.invalid/b")?;
        drop(first);
        assert_eq!(
            reserve("davs://team.invalid/").err().map(crate::StorageError::code),
            Some("backendUnavailable")
        );
        let _other = reserve("davs://other.invalid/")?;
        drop(worker);
        let _again = reserve("sftp://team.invalid/")?;
        Ok(())
    }

    #[cfg(feature = "native-sftp")]
    #[test]
    fn stalled_ssh_keeps_its_host_and_socket_reservations() -> Result<()> {
        let reserve = |s: &str| HostLease::reserve(&super::native::endpoint(s)?);
        let first = reserve("sftp://recovery.invalid/a")?;
        let second = reserve("sftp://RECOVERY.invalid.:2200/b")?;
        let stalled = first.ssh()?;
        let retry = first.ssh()?;
        assert_eq!(second.ssh().err().map(crate::StorageError::code), Some("backendUnavailable"));
        drop(first);
        drop(retry);
        let active = second.ssh()?;
        assert_eq!(
            reserve("ftp://recovery.invalid/c").err().map(crate::StorageError::code),
            Some("backendUnavailable")
        );
        assert_eq!(second.ssh().err().map(crate::StorageError::code), Some("backendUnavailable"));
        drop(stalled);
        let _again = reserve("sftp://recovery.invalid/c")?.ssh()?;
        drop(active);
        Ok(())
    }

    #[tokio::test]
    async fn mixed_transports_share_four_slots() -> Result<()> {
        let reserve = |s: &str| HostLease::reserve(&super::native::endpoint(s)?);
        let dav = reserve("davs://shared.invalid/")?;
        let _a = dav.range().await?;
        let _b = dav.range().await?;
        let c = dav.range().await?;
        let d = dav.range().await?;
        assert_eq!(
            reserve("ftp://SHARED.invalid.:2121/").err().map(crate::StorageError::code),
            Some("backendUnavailable")
        );
        let mut fifth = Box::pin(dav.range());
        assert!(
            futures::poll!(&mut fifth).is_pending(),
            "shared host already has four active requests, fifth DAV range was ready"
        );
        drop(fifth);
        drop((c, d));
        let ftp = reserve("ftp://SHARED.invalid.:2121/")?;
        let mut third = Box::pin(dav.range());
        assert!(
            futures::poll!(&mut third).is_pending(),
            "shared host limit failed after FTP admission, third DAV range was ready"
        );
        drop(ftp);
        let _released = third.await?;
        Ok(())
    }

    #[test]
    fn remote_storage_addresses_accept_supported_schemes_and_reject_malformed() {
        for text in [
            "mtp://device/DCIM/Camera",
            "dav://example.invalid/docs",
            "google-drive://example.invalid/My%20Drive",
        ] {
            assert!(address(text).is_ok(), "valid remote storage address rejected: {text}");
        }
        for text in [
            "mtp:///DCIM",
            "mtp://user@device/DCIM",
            "mtp://device/%2e%2e",
            "mtp://device/%0a",
            "mtp://device:0/DCIM",
            "dav:///docs",
            "dav://user@example.invalid/docs",
            "dav://example.invalid/docs?key=1",
            "dav://example.invalid/docs#x",
            "dav://example.invalid/%2f",
            "google-drive:///docs",
            "google-drive://user@example.invalid/docs",
            "google-drive://example.invalid/docs?token=x",
            "google-drive://example.invalid/docs#fragment",
            "google-drive://example.invalid/%2e%2e",
            "google-drive://example.invalid/a\\b",
        ] {
            assert!(address(text).is_err(), "malformed remote storage address accepted: {text}");
        }
    }
}
