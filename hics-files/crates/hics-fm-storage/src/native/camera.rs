//! One process owns the device. It returns no USB object handles or filesystem paths.
use super::*;
use std::process::Stdio;
use tokio::{
    io::AsyncWriteExt,
    process::{ChildStdin, ChildStdout, Command},
};
use tokio_util::sync::CancellationToken;

const GONE: crate::StorageError = crate::StorageError::BackendUnavailable;
const STALL: Duration = Duration::from_secs(4);
pub(super) struct Session {
    tx: ChildStdin,
    rx: ChildStdout,
    tree: Vec<Folder>,
    current: usize,
    device_move: bool,
    stop: CancellationToken,
    valid: bool,
    invalidated: CancellationToken,
}
struct Folder {
    parent: usize,
    label: String,
    children: Vec<Object>,
}
struct Object {
    day: u32,
    label: String,
    kind: Kind,
}
enum Kind {
    Directory(usize),
    File(u32, u64),
}
impl Drop for Session {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}
impl Browser {
    /// # Errors: returns an error when the operation fails.
    /// Resolve a picked camera object in this live folder. A row is usable only
    /// until the next navigation or device event. Never persist it in history.
    pub fn camera_picker_index(&self, uri: &str) -> Result<i32> {
        let Transport::Camera(session) = &self.transport else {
            return Err(crate::StorageError::Unsupported);
        };
        let base = self.stack.last().ok_or(GONE)?;
        let generation = self.metric_id();
        let kind = uri
            .strip_prefix(base.as_str())
            .and_then(|tail| tail.strip_prefix(&generation))
            .and_then(|tail| tail.strip_prefix('/'))
            .ok_or(crate::StorageError::Changed)?;
        let folder = kind
            .strip_prefix("folder/")
            .and_then(|s| s.strip_suffix('/'))
            .and_then(|s| s.parse::<usize>().ok());
        let file = kind.strip_prefix("file/").and_then(|s| s.parse::<u32>().ok());
        let row = session
            .tree
            .get(session.current)
            .ok_or(GONE)?
            .children
            .iter()
            .position(|object| match object.kind {
                Kind::Directory(slot) => folder == Some(slot),
                Kind::File(slot, _) => file == Some(slot),
            })
            .ok_or(crate::StorageError::Changed)?;
        if session.picker_uri(base, &generation, Some(row)).as_deref() != Some(uri) {
            return Err(crate::StorageError::Changed);
        }
        i32::try_from(row).map_err(|_| crate::StorageError::Limit)
    }

    /// Notification for this camera generation only. Closing the session
    /// releases the observer without marking a subsequent session stale.
    pub fn camera_expiry(
        &self,
    ) -> Option<impl Future<Output = bool> + Send + Sync + 'static + use<>> {
        let Transport::Camera(session) = &self.transport else { return None };
        let changed = session.invalidated.clone();
        let stop = session.stop.clone();
        Some(async move {
            tokio::select! {_=changed.cancelled()=>true,_=stop.cancelled()=>false}
        })
    }
    /// # Errors: returns an error when the operation fails.
    /// Import JPEG objects serially. Already published files survive an error.
    pub async fn import_jpegs(
        &mut self,
        folder: &str,
        mut progress: impl FnMut(usize, usize) + Send,
    ) -> Result<usize> {
        if !matches!(self.transport, Transport::Camera(_)) {
            return Err(crate::StorageError::Unsupported);
        }
        let mut names = std::collections::HashSet::new();
        let mut photos = Vec::new();
        for (index, item) in self.entries.iter().enumerate() {
            if !item.directory
                && item.label.rsplit_once('.').is_some_and(|(_, ext)| {
                    ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg")
                })
            {
                if !names.insert(item.label.clone()) {
                    return Err(crate::StorageError::Exists);
                }
                photos.push(i32::try_from(index).map_err(|_| crate::StorageError::Limit)?);
            }
        }
        let total = photos.len();
        if total == 0 {
            return Err(crate::StorageError::Changed);
        }
        progress(0, total);
        for (i, index) in photos.into_iter().enumerate() {
            self.download(index, folder).await?;
            progress(i + 1, total);
        }
        Ok(total)
    }

    /// # Errors: returns an error when the operation fails.
    /// Open a read-only hierarchical import view of the selected USB generation.
    pub async fn camera(row: Value) -> Result<(Self, Value)> {
        tokio::time::timeout(STALL, Self::attach_camera(row)).await.map_err(|_| GONE)?
    }
    async fn attach_camera(row: Value) -> Result<(Self, Value)> {
        let slot = crate::mtp::SESSION.try_acquire().map_err(|_| crate::StorageError::Busy)?;
        present(row.clone()).await?;
        let bus = row
            .get("uri")
            .and_then(Value::as_str)
            .and_then(|s| s.strip_prefix("mtp://[usb:"))
            .and_then(|s| s.strip_suffix("]/"))
            .ok_or(crate::StorageError::Invalid)?;
        let (bus, num) = bus.split_once(',').ok_or(crate::StorageError::Invalid)?;
        let url = Url::parse(&format!("mtp://usb-{bus}-{num}/"))
            .map_err(|_| crate::StorageError::Invalid)?;
        let lease = crate::admission::HostLease::reserve(&url)?;
        let exe = std::env::current_exe()
            .map_err(|_| crate::StorageError::MtpNative)?
            .with_file_name("hics-fm-mtp");
        let mut child = Command::new(exe)
            .args([bus, num])
            .env_clear()
            .env("HICS_MTP_DATES", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| crate::StorageError::MtpNative)?;
        let tx = child.stdin.take().ok_or(GONE)?;
        let rx = child.stdout.take().ok_or(GONE)?;
        let stop = CancellationToken::new();
        let end = stop.clone();
        let invalidated = CancellationToken::new();
        let changed = invalidated.clone();
        hics_fm_vfs::spawner::track_service(async move {
            let _slot = slot;
            // Closing the pipes lets libmtp release the device on cancellation.
            // Retain the admission until the worker is actually reaped.
            tokio::select! {
                () = end.cancelled() => {
                    if !matches!(tokio::time::timeout(Duration::from_secs(1), child.wait()).await, Ok(Ok(_)))
                        && let Err(error) = child.kill().await {
                            tracing::warn!(target:"hics_files", reason=?error.kind(), "Camera worker termination failed");
                        }
                },
                result = child.wait() => {
                    changed.cancel();
                    if let Err(error) = result {
                        tracing::warn!(target:"hics_files", reason=?error.kind(), "Camera worker wait failed");
                    }
                }
            }
        });
        let root = Folder { parent: 0, label: String::new(), children: Vec::new() };
        let mut session = Session {
            tx,
            rx,
            stop,
            tree: vec![root],
            current: 0,
            device_move: false,
            valid: true,
            invalidated,
        };
        let protocol = session.rx.read_u32_le().await.map_err(|_| GONE)?;
        if !matches!(protocol, 0x3250544d | 0x3350544d) {
            return Err(crate::StorageError::MtpNative);
        }
        session.device_move = match session.rx.read_u32_le().await.map_err(|_| GONE)? {
            0 => false,
            1 => true,
            _ => return Err(crate::StorageError::MtpNative),
        };
        let mut budget = 4 * 1024 * 1024;
        for directories in [true, false] {
            let mut index = 0u32;
            loop {
                let n = session.rx.read_u32_le().await.map_err(|_| GONE)? as usize;
                if n == 0 {
                    break;
                }
                if n > 4096 || n > budget || index as usize >= MAX_ROWS {
                    return Err(crate::StorageError::Limit);
                }
                budget -= n;
                let parent = session.rx.read_u32_le().await.map_err(|_| GONE)? as usize;
                if parent >= session.tree.len() {
                    return Err(crate::StorageError::Invalid);
                }
                let mut buf = vec![0; n];
                session.rx.read_exact(&mut buf).await.map_err(|_| GONE)?;
                let label = String::from_utf8(buf).map_err(|_| crate::StorageError::Invalid)?;
                if !valid_name(&label) {
                    return Err(crate::StorageError::Invalid);
                }
                let kind = if directories {
                    let slot = session.tree.len();
                    session.tree.push(Folder {
                        parent,
                        label: label.clone(),
                        children: Vec::new(),
                    });
                    Kind::Directory(slot)
                } else {
                    Kind::File(index, session.rx.read_u64_le().await.map_err(|_| GONE)?)
                };
                let day = if !directories && protocol == 0x3350544d {
                    session.rx.read_u32_le().await.map_err(|_| GONE)?
                } else {
                    0
                };
                session.tree.get_mut(parent).ok_or(GONE)?.children.push(Object {
                    label,
                    kind,
                    day,
                });
                index += 1;
            }
        }
        present(row).await?;
        let mut entries = Vec::new();
        let view = session.view(&url, &mut entries)?;
        Ok((
            Self {
                ranges: flow::Flow::new(1, 1),
                profile: (String::new(), String::new()),
                transport: Transport::Camera(session),
                stack: vec![url],
                entries,
                smb_pending: None,
                bridge: None,
                host_lease: lease,
                _connection: crate::connection::ConnectionId::start("mtp"),
            },
            view,
        ))
    }
}
impl Session {
    // Helper-local indices are independent of labels and USB object handles.
    pub(super) fn picker_uri(
        &self,
        base: &Url,
        generation: &str,
        row: Option<usize>,
    ) -> Option<String> {
        if !self.valid || self.invalidated.is_cancelled() || self.stop.is_cancelled() {
            return None;
        }
        let prefix = format!("{base}{generation}/");
        match row {
            None => Some(format!("{prefix}folder/{}/", self.current)),
            Some(i) => match self.tree.get(self.current)?.children.get(i)?.kind {
                Kind::Directory(slot) => Some(format!("{prefix}folder/{slot}/")),
                Kind::File(slot, _) => Some(format!("{prefix}file/{slot}")),
            },
        }
    }

    // Display labels are never used to resolve objects. Bound the caption even
    // for very deep device trees and retain the tail nearest to the selection.
    fn display_path(&self) -> String {
        let mut parts = Vec::new();
        let mut slot = self.current;
        let mut remaining = 4096usize;
        while slot != 0 {
            let Some(folder) = self.tree.get(slot) else {
                parts.push("…");
                break;
            };
            if parts.len() >= 128 || folder.label.len() > remaining {
                parts.push("…");
                break;
            }
            remaining -= folder.label.len();
            parts.push(folder.label.as_str());
            slot = folder.parent;
        }
        parts.push("MTP");
        parts.reverse();
        parts.join("/")
    }

    fn view(&self, url: &Url, entries: &mut Vec<Entry>) -> Result<Value> {
        if !self.valid || self.invalidated.is_cancelled() {
            return Err(GONE);
        }
        let folder = self.tree.get(self.current).ok_or(GONE)?;
        let mut items = Vec::with_capacity(folder.children.len());
        entries.clear();
        for object in &folder.children {
            let directory = matches!(object.kind, Kind::Directory(_));
            let size = match object.kind {
                Kind::Directory(_) => None,
                Kind::File(_, n) => Some(n),
            };
            items.push(json!({"photoDay":object.photo_day(),"label":object.label,"folder":directory,"guarded":false,"bytes":size.map(|n|n.to_string())}));
            entries.push(Entry {
                label: object.label.clone(),
                url: url.clone(),
                directory,
                etag: None,
                listed_size: size,
                sftp_mtime: None,
                confirmed_file: false,
            });
        }
        Ok(
            json!({"items":items,"scheme":"mtp","caps":{"readOnly":true,"deviceMove":self.device_move,"rename":false,"move":false},"title":folder.label,"displayPath":self.display_path(),"back":self.current!=0,"skipped":0}),
        )
    }
    /// # Errors: returns an error when the operation fails.
    pub(super) fn select(
        &mut self,
        index: i32,
        url: &Url,
        entries: &mut Vec<Entry>,
    ) -> Result<Value> {
        let folder = self.tree.get(self.current).ok_or(GONE)?;
        self.current = if index == -1 && self.current != 0 {
            folder.parent
        } else {
            match folder
                .children
                .get(usize::try_from(index).map_err(|_| crate::StorageError::Changed)?)
                .map(|o| &o.kind)
            {
                Some(Kind::Directory(slot)) => *slot,
                _ => return Err(crate::StorageError::Unsupported),
            }
        };
        self.view(url, entries)
    }

    /// # Errors: returns an error when the operation fails.
    pub(super) async fn download(
        &mut self,
        index: i32,
        out: &mut tokio::fs::File,
        report: &mut (dyn FnMut(u64, u64) + Send),
    ) -> Result<()> {
        if !self.valid || self.invalidated.is_cancelled() {
            return Err(GONE);
        }
        let object = self
            .tree
            .get(self.current)
            .ok_or(GONE)?
            .children
            .get(usize::try_from(index).map_err(|_| crate::StorageError::Invalid)?)
            .ok_or(crate::StorageError::Changed)?;
        let Kind::File(index, mut remaining) = object.kind else {
            return Err(crate::StorageError::Invalid);
        };
        let total = remaining;
        // A cancelled or incomplete reply cannot be reused for another object.
        self.valid = false;
        self.tx.write_u32_le(index).await.map_err(|_| GONE)?;
        let mut data = vec![
            0;
            usize::try_from(total.min(1024 * 1024))
                .map_err(|_| crate::StorageError::Limit)?
        ];
        loop {
            let n = tokio::time::timeout(STALL, async {
                let n = self.rx.read_u32_le().await.map_err(|_| GONE)? as usize;
                if n > data.len() || n as u64 > remaining {
                    return Err(crate::StorageError::Changed);
                }
                self.rx
                    .read_exact(data.get_mut(..n).ok_or(crate::StorageError::Changed)?)
                    .await
                    .map_err(|_| GONE)?;
                Ok(n)
            })
            .await
            .map_err(|_| GONE)??;
            if n == 0 {
                break;
            }
            out.write_all(data.get(..n).ok_or(crate::StorageError::Changed)?)
                .await
                .map_err(|_| crate::StorageError::Local)?;
            remaining -= n as u64;
            crate::progress::record(total - remaining, Some(total));
            report(total - remaining, total);
        }
        if remaining != 0 {
            return Err(crate::StorageError::Changed);
        }
        self.valid = true;
        Ok(())
    }
}
/// # Errors: returns an error when the operation fails.
pub(super) async fn present(row: Value) -> Result<()> {
    if tokio::task::spawn_blocking(move || crate::mtp::devices().contains(&row))
        .await
        .map_err(|_| GONE)?
    {
        Ok(())
    } else {
        Err(GONE)
    }
}

impl Object {
    fn photo_day(&self) -> Option<String> {
        if !matches!(self.kind, Kind::File(..))
            || !matches!(
                self.label.rsplit_once('.')?.1.to_ascii_lowercase().as_str(),
                "jpg"
                    | "jpeg"
                    | "heic"
                    | "heif"
                    | "png"
                    | "webp"
                    | "avif"
                    | "dng"
                    | "cr2"
                    | "cr3"
                    | "arw"
                    | "nef"
                    | "raf"
                    | "orf"
                    | "rw2"
                    | "tif"
                    | "tiff"
            )
        {
            return None;
        }
        let d = self.day;
        Some(if d == 0 {
            "Undated".to_owned()
        } else {
            format!("{:04}-{:02}-{:02}", d / 10000, d / 100 % 100, d % 100)
        })
    }
}
impl Session {
    pub(super) fn photo_plan(&self, choice: &str) -> Result<Vec<(i32, String, String)>> {
        let mut plan = Vec::new();
        for (i, obj) in self.tree.get(self.current).ok_or(GONE)?.children.iter().enumerate() {
            if let Some(day) = obj.photo_day()
                && (choice == "*" || choice == day)
            {
                plan.push((
                    i32::try_from(i).map_err(|_| crate::StorageError::Limit)?,
                    day,
                    obj.label.clone(),
                ));
            }
        }
        if plan.is_empty() {
            return Err(crate::StorageError::Changed);
        }
        Ok(plan)
    }
}

#[cfg(test)]
mod photo_test;
