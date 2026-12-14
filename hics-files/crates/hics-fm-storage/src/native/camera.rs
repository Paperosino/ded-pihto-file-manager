//! One process owns the device. It returns no USB object handles or filesystem paths.
use super::*;
use std::process::Stdio;
use tokio::{
    io::AsyncWriteExt,
    process::{ChildStdin, ChildStdout, Command},
};
use tokio_util::sync::CancellationToken;

const GONE: &str = "backendUnavailable";
const STALL: Duration = Duration::from_secs(4);
pub(super) struct Session {
    tx: ChildStdin,
    rx: ChildStdout,
    sizes: Vec<u64>,
    stop: CancellationToken,
    valid: bool,
    invalidated: CancellationToken,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}
async fn present(row: Value) -> Result<()> {
    if tokio::task::spawn_blocking(move || crate::mtp::devices().contains(&row))
        .await
        .map_err(|_| GONE)?
    {
        Ok(())
    } else {
        Err(GONE)
    }
}
impl Browser {
    /// Notification for this camera generation only. Closing the session
    /// releases the observer without marking a subsequent session stale.
    pub fn camera_expiry(&self) -> Option<impl Future<Output = bool> + Send + 'static + use<>> {
        let Transport::Camera(session) = &self.transport else { return None };
        let changed = session.invalidated.clone();
        let stop = session.stop.clone();
        Some(async move {
            tokio::select! {_=changed.cancelled()=>true,_=stop.cancelled()=>false}
        })
    }
    /// Import JPEG objects serially. Already published files survive an error.
    pub async fn import_jpegs(
        &mut self,
        folder: &str,
        mut progress: impl FnMut(usize, usize) + Send,
    ) -> Result<usize> {
        if !matches!(self.transport, Transport::Camera(_)) {
            return Err("unsupported");
        }
        let mut names = std::collections::HashSet::new();
        let mut photos = Vec::new();
        for (index, item) in self.entries.iter().enumerate() {
            if item.label.rsplit_once('.').is_some_and(|(_, ext)| {
                ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg")
            }) {
                if !names.insert(item.label.clone()) {
                    return Err("exists");
                }
                photos.push(i32::try_from(index).map_err(|_| "limit")?);
            }
        }
        let total = photos.len();
        if total == 0 {
            return Err("changed");
        }
        progress(0, total);
        for (i, index) in photos.into_iter().enumerate() {
            self.download(index, folder).await?;
            progress(i + 1, total);
        }
        Ok(total)
    }

    /// Open a read-only flat import view of the selected USB generation.
    pub async fn camera(row: Value) -> Result<(Self, Value)> {
        tokio::time::timeout(STALL, Self::attach_camera(row)).await.map_err(|_| GONE)?
    }
    async fn attach_camera(row: Value) -> Result<(Self, Value)> {
        let slot = crate::mtp::SESSION.try_acquire().map_err(|_| "busy")?;
        present(row.clone()).await?;
        let bus = row["uri"]
            .as_str()
            .and_then(|s| s.strip_prefix("mtp://[usb:"))
            .and_then(|s| s.strip_suffix("]/"))
            .ok_or("invalid")?;
        let (bus, num) = bus.split_once(',').ok_or("invalid")?;
        let url = Url::parse(&format!("mtp://usb-{bus}-{num}/")).map_err(|_| "invalid")?;
        let lease = crate::admission::HostLease::reserve(&url)?;
        let exe = std::env::current_exe().map_err(|_| "mtpNative")?.with_file_name("hics-fm-mtp");
        let mut child = Command::new(exe)
            .args([bus, num])
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| "mtpNative")?;
        let tx = child.stdin.take().ok_or(GONE)?;
        let rx = child.stdout.take().ok_or(GONE)?;
        let stop = CancellationToken::new();
        let end = stop.clone();
        let invalidated = CancellationToken::new();
        let changed = invalidated.clone();
        tokio::spawn(async move {
            let _slot = slot;
            // Closing the pipes lets libmtp release the device on cancellation.
            // Retain the admission until the worker is actually reaped.
            tokio::select! {
                _=end.cancelled()=>{
                    if tokio::time::timeout(Duration::from_secs(1),child.wait()).await.is_err(){
                        let _=child.kill().await;
                    }
                },
                _=child.wait()=>{changed.cancel();}
            }
        });
        let mut session = Session { tx, rx, stop, sizes: Vec::new(), valid: true, invalidated };
        let mut entries = Vec::new();
        let mut items = Vec::new();
        let mut budget = 4 * 1024 * 1024;
        loop {
            let n = session.rx.read_u32_le().await.map_err(|_| GONE)? as usize;
            if n == 0 {
                break;
            }
            if n > 4096 || n > budget || entries.len() >= MAX_ROWS {
                return Err("limit");
            }
            budget -= n;
            let mut buf = vec![0; n];
            session.rx.read_exact(&mut buf).await.map_err(|_| GONE)?;
            let label = String::from_utf8(buf).map_err(|_| "invalid")?;
            if !valid_name(&label) {
                return Err("invalid");
            }
            let size = session.rx.read_u64_le().await.map_err(|_| GONE)?;
            session.sizes.push(size);
            items.push(
                json!({"label":label,"folder":false,"guarded":false,"bytes":size.to_string()}),
            );
            entries.push(Entry {
                label,
                url: url.clone(),
                directory: false,
                etag: None,
                listed_size: None,
                confirmed_file: false,
            });
        }
        present(row).await?;
        let view =
            json!({"items":items,"scheme":"mtp","caps":{"readOnly":true},"back":false,"skipped":0});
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
    pub(super) async fn download(
        &mut self,
        index: i32,
        out: &mut tokio::fs::File,
        report: &mut (dyn FnMut(u64, u64) + Send),
    ) -> Result<()> {
        if !self.valid || self.invalidated.is_cancelled() {
            return Err(GONE);
        }
        let index = u32::try_from(index).map_err(|_| "invalid")?;
        let mut remaining = *self.sizes.get(index as usize).ok_or("changed")?;
        let total = remaining;
        // A cancelled or incomplete reply cannot be reused for another object.
        self.valid = false;
        self.tx.write_u32_le(index).await.map_err(|_| GONE)?;
        let mut data = vec![0; usize::try_from(total.min(1024 * 1024)).map_err(|_| "limit")?];
        loop {
            let n = tokio::time::timeout(STALL, async {
                let n = self.rx.read_u32_le().await.map_err(|_| GONE)? as usize;
                if n > data.len() || n as u64 > remaining {
                    return Err("changed");
                }
                self.rx.read_exact(&mut data[..n]).await.map_err(|_| GONE)?;
                Ok(n)
            })
            .await
            .map_err(|_| GONE)??;
            if n == 0 {
                break;
            }
            out.write_all(&data[..n]).await.map_err(|_| "local")?;
            remaining -= n as u64;
            crate::progress::record(total - remaining, Some(total));
            report(total - remaining, total);
        }
        if remaining != 0 {
            return Err("changed");
        }
        self.valid = true;
        Ok(())
    }
}
