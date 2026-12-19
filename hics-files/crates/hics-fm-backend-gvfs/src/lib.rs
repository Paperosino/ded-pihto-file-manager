//! Read existing GVfs mounts over a private session-bus connection per operation.
//! No GIO linkage or OAuth credentials. Never accept a caller-supplied D-Bus destination.
//! REQ-API-013 exception: public async functions and methods return one-shot
//! `Send`-not-`Sync` futures. Each future is awaited once by its single owner;
//! the exception covers the returned future type and any named request alias.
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
    Connection,
    message::{Flags, Type},
    zvariant::{OwnedObjectPath, OwnedValue},
};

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
    (Vec<u8>, HashMap<String, OwnedValue>),
    Vec<u8>,
);
const CALLBACK: &str = "/org/hics/Files/Enumerator";
const CHEAP: &str = "standard::name,standard::type,id::filesystem,standard::size,time::modified,access::can-read,access::can-write,id::file";
const FULL: &str = "standard::name,standard::type,id::filesystem,standard::size,unix::mode,unix::uid,unix::gid,unix::nlink,unix::inode,unix::blocks,time::*,access::can-read,access::can-write,access::can-delete,id::file,etag::value";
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

async fn bounded<T>(
    cx: &OpContext,
    op: impl Future<Output = Result<T, VfsError>>,
) -> Result<T, VfsError> {
    cx.check()?;
    let max = Duration::from_secs(30);
    let timeout = cx
        .deadline
        .map_or(max, |d| d.saturating_duration_since(std::time::Instant::now()).min(max));
    tokio::select! {
        biased;
        _=cx.cancellation.cancelled()=>Err(VfsError::Cancelled),
        result=tokio::time::timeout(timeout,op)=>result.map_err(|_|VfsError::Timeout)?,
    }
}

/// Selected metadata policy for a read-only enumeration.
#[derive(Clone, Copy)]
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
}
impl Mount {
    /// A live mount identifier, not a persistent bookmark.
    pub fn key(&self) -> String {
        format!("{}{}", self.owner, self.object)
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

/// List only mounts registered on the current user bus. Do not initiate a mount.
pub async fn mounts(cx: &OpContext) -> Result<Vec<Mount>, VfsError> {
    bounded(cx, async {
        let bus = Connection::session().await.map_err(unavailable)?;
        read_mounts(&bus).await.map(|(_, mounts)| mounts)
    })
    .await
}
const SERVICE: &str = "org.gtk.vfs.Daemon";
const TRACKER: &str = "/org/gtk/vfs/mounttracker";
const INTERFACE: &str = "org.gtk.vfs.MountTracker";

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
        mounts.push(Mount {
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

/// A read-only client; volume IDs persist for the lifetime of this session.
#[derive(Default)]
pub struct Client {
    volumes: Volumes,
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
                    if !h.primary().flags().contains(Flags::NoReplyExpected) {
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
                deliver(std::mem::take(&mut batch))?;
            }
        }
        if !batch.is_empty() {
            deliver(batch)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::DirGeneration;
    use zbus::zvariant::Value;
    fn rows() -> Result<Vec<Attributes>, zbus::zvariant::Error> {
        (0..451)
            .map(|n| {
                let bytes = format!("file-{n}\0").into_bytes();
                Ok(vec![("standard::name".into(), 0, OwnedValue::try_from(Value::from(bytes))?)])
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
    fn path_is_a_terminated_byte_string() -> Result<(), VfsError> {
        assert_eq!(wire(b"/raw-\xff")?, b"/raw-\xff\0");
        assert!(wire(b"/bad\0name").is_err(), "GVfs accepted an embedded NUL in the name");
        assert!(wire(b"/one/../two").is_err(), "GVfs accepted parent traversal in /one/../two");
        Ok(())
    }
}
