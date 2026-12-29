//! Read existing GVfs mounts over a private session-bus connection per operation.
//! No GIO linkage or OAuth credentials. Never accept a caller-supplied D-Bus destination.
#![forbid(unsafe_code)]
mod info;
mod tracker;
use futures_util::StreamExt;
use hics_fm_vfs::{OpContext, VfsError};
pub use info::Info;
use info::{Attributes, Volumes};
use std::{collections::HashMap, future::Future, time::Duration};
pub use tracker::monitor;
use zbus::{
    Connection, OwnedObjectPath, OwnedVariant,
    message::{Flags, Type},
};
const CALLBACK: &str = "/org/hics/Files/Enumerator";
const CHEAP: &str = "standard::name,standard::type,id::filesystem,standard::size,time::modified,access::can-read,access::can-write,id::file";
const FULL: &str = "standard::name,standard::type,id::filesystem,standard::size,unix::mode,unix::uid,unix::gid,unix::nlink,unix::inode,unix::blocks,time::*,access::can-read,access::can-write,access::can-delete,id::file,etag::value";
const SERVICE: &str = "org.gtk.vfs.Daemon";
const TRACKER: &str = "/org/gtk/vfs/mounttracker";
const INTERFACE: &str = "org.gtk.vfs.MountTracker";

type Record = (
    String,
    OwnedObjectPath,
    String,
    String,
    String,
    String,
    String,
    String,
    bool,
    Vec<u8>,
    (Vec<u8>, HashMap<String, OwnedVariant>),
    Vec<u8>,
);

/// Selected metadata policy for a read-only enumeration.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum StatPolicy {
    /// Standard listing columns, access hints and provider IDs.
    CheapOnly,
    /// Request available detail attributes within the enumeration itself.
    Full,
}

/// A destination issued by MountTracker, pinned to the daemon's unique bus name.
pub struct Mount {
    owner: String,
    object: OwnedObjectPath,
    kind: String,
    label: String,
    visible: bool,
    fuse: Option<Vec<u8>>,
    origin: Option<String>,
}

/// A read-only client; volume IDs persist for the lifetime of this session.
#[derive(Default)]
pub struct Client {
    volumes: Volumes,
}
impl Mount {
    /// A live mount identifier, not a persistent bookmark.
    pub fn key(&self) -> String {
        format!("{}{}", self.owner, self.object)
    }
    /// Public server authority only. Never include a login, secret, display label or mount key.
    pub fn picker_origin(&self) -> Option<&str> {
        self.origin.as_deref()
    }

    /// Local bridge path reported by the daemon, if the mount is visible.
    pub fn fuse_path(&self) -> Option<&[u8]> {
        self.fuse.as_deref()
    }
    /// A plain-text user-facing label from the provider.
    pub fn label(&self) -> &str {
        &self.label
    }
    /// Hidden internal mounts must not be offered in a drive picker.
    pub fn visible(&self) -> bool {
        self.visible
    }
    /// Protocol type without credentials, host or mount parameters.
    pub fn kind(&self) -> &str {
        &self.kind
    }
}

// A remote access::can-write bit describes the account. This direct D-Bus
// client only implements QueryInfo and Enumerate, even on a writable share.
impl hics_fm_vfs::capability::Provider for Client {
    fn capabilities(&self) -> &'static [hics_fm_vfs::Capability] {
        use hics_fm_vfs::Capability as C;
        &[C::Stat, C::List]
    }
}

impl Client {
    /// Explicit full observation. Do not follow a final symlink.
    pub async fn stat(
        &mut self,
        mount: &Mount,
        path: &[u8],
        cx: &OpContext,
    ) -> Result<Info, VfsError> {
        bounded(cx, async {
            let path = wire(path)?;
            let bus = Connection::session().await.map_err(unavailable)?;
            let reply = bus
                .call_method(
                    Some(mount.owner.as_str()),
                    mount.object.as_str(),
                    Some("org.gtk.vfs.Mount"),
                    "QueryInfo",
                    &(path, FULL, 1u32, ""),
                )
                .await
                .map_err(call_error)?;
            self.volumes.decode(reply.body().deserialize().map_err(|_| invalid())?)
        })
        .await
    }

    /// Consume ordered batches. GVfs pushes GotInfo and Done on this connection.
    /// No per-entry QueryInfo. Dropping the future also drops the callback endpoint.
    pub async fn list(
        &mut self,
        mount: &Mount,
        path: &[u8],
        policy: StatPolicy,
        cx: &OpContext,
        mut deliver: impl FnMut(Vec<Info>) -> Result<(), VfsError>,
    ) -> Result<(), VfsError> {
        // A stream of immediately ready messages may never yield to the timer.
        let mut request_cx = cx.clone();
        request_cx.deadline = Some(request_deadline(cx));
        let cx = &request_cx;
        bounded(cx, async {
            let path = wire(path)?;
            let attrs = match policy {
                StatPolicy::CheapOnly => CHEAP,
                StatPolicy::Full => FULL,
            };
            let bus = Connection::session().await.map_err(unavailable)?;
            let mut stream = zbus::MessageStream::from(&bus);
            let request = (path, CALLBACK, attrs, 1u32, "");
            let start = async {
                bus.call_method(
                    Some(mount.owner.as_str()),
                    mount.object.as_str(),
                    Some("org.gtk.vfs.Mount"),
                    "Enumerate",
                    &request,
                )
                .await
                .map_err(call_error)?;
                Ok::<_, VfsError>(())
            };
            let consume = async {
                while let Some(message) = stream.next().await {
                    cx.check()?;
                    let msg = message.map_err(unavailable)?;
                    let h = msg.header();
                    if msg.message_type() != Type::MethodCall
                        || h.sender().map(|s| s.as_str()) != Some(&mount.owner)
                        || h.path().map(|p| p.as_str()) != Some(CALLBACK)
                        || h.interface().map(|i| i.as_str()) != Some("org.gtk.vfs.Enumerator")
                    {
                        continue;
                    }
                    let done = match h.member().map(|s| s.as_str()) {
                        Some("GotInfo") => {
                            let rows: Vec<Attributes> =
                                msg.body().deserialize().map_err(|_| invalid())?;
                            self.deliver_rows(rows, cx, &mut deliver)?;
                            false
                        },
                        Some("Done") => true,
                        _ => return Err(invalid()),
                    };
                    if !h.primary().flags().contains(Flags::NO_REPLY_EXPECTED) {
                        bus.reply(&h, &()).await.map_err(unavailable)?;
                    }
                    if done {
                        return Ok(());
                    }
                }
                Err(unavailable(()))
            };
            tokio::try_join!(start, consume)?;
            Ok(())
        })
        .await
    }

    fn deliver_rows(
        &mut self,
        rows: Vec<Attributes>,
        cx: &OpContext,
        deliver: &mut impl FnMut(Vec<Info>) -> Result<(), VfsError>,
    ) -> Result<(), VfsError> {
        let mut batch = Vec::new();
        for attrs in rows {
            cx.check()?;
            let info = self.volumes.decode(attrs)?;
            if info.name.is_none() {
                return Err(invalid());
            }
            batch.push(info);
            if batch.len() == 200 {
                cx.check()?;
                deliver(std::mem::take(&mut batch))?;
            }
        }
        if !batch.is_empty() {
            cx.check()?;
            deliver(batch)?;
        }
        cx.check()
    }
}
fn invalid() -> VfsError {
    VfsError::InvalidInput("invalid GVfs response or path".into())
}
fn unavailable<E>(_: E) -> VfsError {
    VfsError::BackendUnavailable { scheme: "gvfs".into(), reason: "service_disconnected" }
}
fn call_error(error: zbus::Error) -> VfsError {
    match error {
        zbus::Error::MethodError(name, _, _)
            if !matches!(
                name.as_str(),
                "org.freedesktop.DBus.Error.ServiceUnknown"
                    | "org.freedesktop.DBus.Error.NameHasNoOwner"
                    | "org.freedesktop.DBus.Error.NoReply"
                    | "org.freedesktop.DBus.Error.Disconnected"
            ) =>
        {
            VfsError::Worker("GVfs request refused".into())
        },
        _ => unavailable(()),
    }
}

fn request_deadline(cx: &OpContext) -> std::time::Instant {
    let limit = std::time::Instant::now() + Duration::from_secs(30);
    cx.deadline.map_or(limit, |at| at.min(limit))
}

async fn bounded<T>(
    cx: &OpContext,
    op: impl Future<Output = Result<T, VfsError>>,
) -> Result<T, VfsError> {
    cx.check()?;
    let deadline = request_deadline(cx);
    let result = tokio::select! {
        biased;
        _ = cx.cancellation.cancelled() => return Err(VfsError::Cancelled),
        _ = tokio::time::sleep_until(deadline.into()) => return Err(VfsError::Timeout),
        result = op => result,
    };
    // Synchronous decoding or a callback can finish in the same poll as cancellation.
    cx.check()?;
    if std::time::Instant::now() >= deadline {
        return Err(VfsError::Timeout);
    }
    result
}

/// List only mounts registered on the current user bus. Do not initiate a mount.
pub async fn mounts(cx: &OpContext) -> Result<Vec<Mount>, VfsError> {
    bounded(cx, async {
        let bus = Connection::session().await.map_err(unavailable)?;
        read_mounts(&bus).await.map(|(_, mounts)| mounts)
    })
    .await
}

fn spec_text(value: OwnedVariant) -> Option<String> {
    let mut bytes = Vec::<u8>::try_from(value).ok()?;
    if bytes.pop()? != 0 {
        return None;
    }
    String::from_utf8(bytes).ok()
}

fn server_origin(kind: &[u8], host: &str, port: Option<&str>) -> Option<String> {
    let scheme = match kind {
        b"sftp" => "sftp",
        b"ftp" => "ftp",
        b"ftps" | b"ftpis" => "ftps",
        _ => return None,
    };
    let name = if let Ok(ip) = host.parse::<std::net::Ipv6Addr>() {
        format!("[{ip}]")
    } else {
        if host.len() > 253
            || host.split('.').any(|label| {
                label.is_empty()
                    || label.len() > 63
                    || label.starts_with('-')
                    || label.ends_with('-')
                    || !label.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
            })
        {
            return None;
        }
        host.to_ascii_lowercase()
    };
    // The native consumer selects implicit TLS only on port 990.
    match port {
        None if kind == b"ftpis" => Some(format!("{scheme}://{name}:990")),
        None => Some(format!("{scheme}://{name}")),
        Some(raw) => {
            let number = raw.parse::<std::num::NonZeroU16>().ok()?;
            if (kind == b"ftpis" && number.get() != 990) || (kind == b"ftps" && number.get() == 990)
            {
                return None;
            }
            Some(format!("{scheme}://{name}:{number}"))
        },
    }
}

async fn read_mounts(bus: &Connection) -> Result<(String, Vec<Mount>), VfsError> {
    let reply = bus
        .call_method(Some(SERVICE), TRACKER, Some(INTERFACE), "ListMounts", &())
        .await
        .map_err(call_error)?;
    let owner_id = reply.header().sender().ok_or_else(invalid)?.to_string();
    let records: Vec<Record> = reply.body().deserialize().map_err(|_| invalid())?;
    let mut mounts = Vec::new();
    for (owner, object, label, _, _, _, _, _, visible, mut fuse, (_, mut attrs), _) in records {
        let Some(value) = attrs.remove("type") else { continue };
        let mut bytes = Vec::<u8>::try_from(value).map_err(|_| invalid())?;
        if bytes.pop() != Some(0)
            || bytes.is_empty()
            || !bytes.iter().all(|b| b.is_ascii_alphanumeric() || b"-_+".contains(b))
            || !owner.starts_with(':')
        {
            continue;
        }
        let fuse =
            (visible && fuse.pop() == Some(0) && fuse.starts_with(b"/") && !fuse.contains(&0))
                .then_some(fuse);
        let origin = {
            attrs.remove("host").and_then(spec_text).and_then(|host| {
                let port = match attrs.remove("port") {
                    Some(raw) => Some(spec_text(raw)?),
                    None => None,
                };
                server_origin(&bytes, &host, port.as_deref())
            })
        };
        mounts.push(Mount {
            origin,
            label: label.chars().filter(|c| !c.is_control()).take(256).collect(),
            visible,
            fuse,
            owner,
            object,
            kind: String::from_utf8(bytes).map_err(|_| invalid())?,
        });
    }
    Ok((owner_id, mounts))
}

fn wire(path: &[u8]) -> Result<Vec<u8>, VfsError> {
    if !path.starts_with(b"/")
        || path.contains(&0)
        || path.split(|b| *b == b'/').any(|p| p == b"..")
    {
        return Err(invalid());
    }
    let mut bytes = path.to_vec();
    bytes.push(0);
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::DirGeneration;
    use zbus::Variant;
    #[test]
    fn picker_origin_rejects_credentials_and_invalid_authorities() {
        assert_eq!(
            server_origin(b"sftp", "::1", Some("2022")).as_deref(),
            Some("sftp://[::1]:2022")
        );
        assert_eq!(
            server_origin(b"sftp", "Files.EXAMPLE", None).as_deref(),
            Some("sftp://files.example")
        );
        assert_eq!(
            server_origin(b"ftp", "127.0.0.1", Some("2121")).as_deref(),
            Some("ftp://127.0.0.1:2121")
        );
        assert_eq!(server_origin(b"ftps", "::1", None).as_deref(), Some("ftps://[::1]"));
        assert_eq!(server_origin(b"ftpis", "host", None).as_deref(), Some("ftps://host:990"));
        assert!(
            server_origin(b"ftpis", "host", Some("21")).is_none(),
            "implicit TLS would become explicit"
        );
        assert!(
            server_origin(b"ftps", "host", Some("990")).is_none(),
            "explicit TLS would become implicit"
        );
        for kind in [b"smb-share".as_slice(), b"ftp://evil", b"FTP"] {
            assert!(
                server_origin(kind, "files.example", None).is_none(),
                "unexpected scheme accepted: {kind:?}"
            );
        }
        for host in ["", "user@files.example", "a/b", "a:99", "a#frag", "a..b", "a%00", "a\nb"] {
            assert!(server_origin(b"sftp", host, None).is_none(), "invalid host accepted");
        }
        for port in ["0", "65536", "bad", "22/path"] {
            assert!(
                server_origin(b"sftp", "files.example", Some(port)).is_none(),
                "invalid port accepted"
            );
        }
    }

    fn rows() -> Result<Vec<Attributes>, zbus::Error> {
        (0..451)
            .map(|n| {
                let bytes = format!("file-{n}\0").into_bytes();
                Ok(vec![(
                    "standard::name".into(),
                    0,
                    OwnedVariant::try_from(Variant::from(bytes))?,
                )])
            })
            .collect()
    }
    #[test]
    fn oversized_callback_is_split_and_cancellation_stops_delivery()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut client = Client::default();
        let cx = OpContext::new(DirGeneration(1));
        let mut sizes = Vec::new();
        client.deliver_rows(rows()?, &cx, &mut |entries| {
            sizes.push(entries.len());
            Ok(())
        })?;
        assert_eq!(sizes, [200, 200, 51]);
        sizes.clear();
        let result = client.deliver_rows(rows()?, &cx, &mut |entries| {
            sizes.push(entries.len());
            cx.cancellation.cancel();
            Ok(())
        });
        assert!(
            matches!(result, Err(VfsError::Cancelled)),
            "expected Cancelled after callback, got {result:?} with deliveries {sizes:?}"
        );
        assert_eq!(sizes, [200]);
        Ok(())
    }
    #[test]
    fn cancellation_in_last_delivery_stops_reply() -> Result<(), Box<dyn std::error::Error>> {
        for count in [1, 200] {
            let mut entries = rows()?;
            entries.truncate(count);
            let cx = OpContext::new(DirGeneration(1));
            let result = Client::default().deliver_rows(entries, &cx, &mut |_| {
                cx.cancellation.cancel();
                Ok(())
            });
            assert!(
                matches!(result, Err(VfsError::Cancelled)),
                "expected Cancelled after final delivery of {count} rows, got {result:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn request_budget_caps_long_deadlines_and_preserves_short_ones() {
        let mut cx = OpContext::new(DirGeneration(1));
        let now = std::time::Instant::now();
        let short = now + Duration::from_secs(2);
        cx.deadline = Some(short);
        assert_eq!(request_deadline(&cx), short);
        for deadline in [None, Some(now + Duration::from_secs(60))] {
            cx.deadline = deadline;
            let limit = request_deadline(&cx);
            assert!(
                limit >= now + Duration::from_secs(30),
                "request budget shorter than 30s for {deadline:?}, start {now:?}, limit {limit:?}"
            );
            assert!(
                limit <= std::time::Instant::now() + Duration::from_secs(30),
                "request budget exceeds 30s for {deadline:?}, start {now:?}, limit {limit:?}"
            );
        }
    }

    #[tokio::test]
    async fn cancellation_during_ready_poll_discards_result() {
        let cx = OpContext::new(DirGeneration(1));
        let result = bounded(&cx, async {
            cx.cancellation.cancel();
            Ok(())
        })
        .await;
        assert!(
            matches!(result, Err(VfsError::Cancelled)),
            "expected cancellation during the ready poll to discard the result, got {result:?}"
        );
    }

    #[test]
    fn path_is_a_terminated_byte_string() -> Result<(), VfsError> {
        assert_eq!(wire(b"/raw-\xff")?, b"/raw-\xff\0");
        assert!(wire(b"/bad\0name").is_err(), "GVfs accepted an embedded NUL in the name");
        assert!(wire(b"/one/../two").is_err(), "GVfs accepted parent traversal in /one/../two");
        Ok(())
    }
}
