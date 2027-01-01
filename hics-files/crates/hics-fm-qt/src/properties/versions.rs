//! E09. Read accessible Snapper trees only on explicit request.
use super::*;
use hics_fm_vfs::{CopyFileOptions, ListOptions, LocalIdentity, Timestamp};
use std::os::unix::ffi::OsStrExt;

#[derive(Clone, PartialEq)]
pub(super) struct Version {
    uri: Uri,
    parent: Uri,
    directory: LocalIdentity,
    file: LocalIdentity,
    size: u64,
    modified: Option<Timestamp>,
    changed: Option<Timestamp>,
    number: u64,
}

async fn identity(uri: &Uri, cx: &OpContext) -> Option<LocalIdentity> {
    cx.check().ok()?;
    if hics_fm_vfs::mounts::listing_kind(uri).await.is_some() {
        return None;
    }
    let stat =
        LocalBackend.stat(uri, Follow::NoFollow, StatSync::Refresh, cx.child()).await.ok()?;
    (stat.kind == EntryKind::Directory).then_some(stat.local_identity)?
}

async fn read_version(uri: Uri, number: u64, cx: &OpContext) -> Option<Version> {
    let path = uri.to_local_path().ok()?;
    let parent = Uri::from_absolute_bytes(path.parent()?.as_os_str().as_bytes()).ok()?;
    let directory = identity(&parent, cx).await?;
    if hics_fm_vfs::mounts::listing_kind(&uri).await.is_some() {
        return None;
    }
    let stat =
        LocalBackend.stat(&uri, Follow::NoFollow, StatSync::Refresh, cx.child()).await.ok()?;
    if stat.kind != EntryKind::File {
        return None;
    }
    Some(Version {
        uri,
        parent,
        directory,
        file: stat.local_identity?,
        size: stat.size?,
        modified: stat.mtime,
        changed: stat.ctime,
        number,
    })
}

async fn numbers(dir: &Uri, cx: &OpContext) -> Option<Vec<u64>> {
    let mut stream = LocalBackend.list(dir, ListOptions::default(), cx.child()).ok()?;
    let result = async {
        let mut ids = Vec::new();
        let mut left = 4096usize;
        while let Some(batch) = stream.next().await {
            cx.check().ok()?;
            let batch = batch.ok()?;
            left = left.checked_sub(batch.entries.len())?;
            for entry in batch.entries {
                let name = entry.name.as_bytes();
                if let Ok(id) = std::str::from_utf8(name).unwrap_or_default().parse::<u64>()
                    && id > 0
                    && id.to_string().as_bytes() == name
                {
                    ids.push(id);
                }
            }
            if batch.complete {
                ids.sort_unstable_by(|a, b| b.cmp(a));
                return Some(ids);
            }
        }
        None
    }
    .await;
    stream.close().await.ok()?;
    result
}

async fn discover(current: &Version, cx: &OpContext) -> Option<Vec<Version>> {
    let file = current.uri.to_local_path().ok()?;
    let mut rows = Vec::new();
    for root in file.parent()?.ancestors().take(32) {
        cx.check().ok()?;
        let dir = Uri::from_absolute_bytes(root.join(".snapshots").as_os_str().as_bytes()).ok()?;
        if identity(&dir, cx).await.is_none() {
            continue;
        }
        let relative = file.strip_prefix(root).ok()?;
        for id in numbers(&dir, cx).await?.into_iter().take(128) {
            cx.check().ok()?;
            let base = dir.join(id.to_string().as_bytes()).ok()?;
            let mut cursor = base.join(b"snapshot").ok()?;
            if identity(&base, cx).await.is_none() || identity(&cursor, cx).await.is_none() {
                continue;
            }
            let mut valid = true;
            for part in relative.parent()?.iter() {
                cursor = cursor.join(part.as_bytes()).ok()?;
                if identity(&cursor, cx).await.is_none() {
                    valid = false;
                    break;
                }
            }
            if valid
                && let Some(row) =
                    read_version(cursor.join(relative.file_name()?.as_bytes()).ok()?, id, cx).await
            {
                rows.push(row);
            }
        }
        break;
    }
    cx.check().ok()?;
    Some(rows)
}

impl Version {
    async fn digest(&self, cx: &OpContext) -> Option<String> {
        let name = self.uri.to_local_path().ok()?.file_name()?.as_bytes().to_vec();
        hics_fm_backend_local::checksum_sha256_at(
            self.parent.clone(),
            self.directory,
            name,
            Some(self.file),
            cx.child(),
        )
        .await
        .ok()
    }
    async fn unchanged(&self, cx: &OpContext) -> bool {
        read_version(self.uri.clone(), self.number, cx).await.as_ref() == Some(self)
    }
}

async fn execute(current: &Version, row: &Version, restore: bool, cx: OpContext) -> Option<String> {
    if !row.unchanged(&cx).await || !current.unchanged(&cx).await {
        return None;
    }
    if !restore {
        let equal =
            current.size == row.size && current.digest(&cx).await? == row.digest(&cx).await?;
        return (row.unchanged(&cx).await && current.unchanged(&cx).await)
            .then(|| if equal { "equal" } else { "different" }.to_owned());
    }
    let path = current.uri.to_local_path().ok()?;
    let mut name = format!("restored-{}-", row.number).into_bytes();
    name.extend_from_slice(path.file_name()?.as_bytes());
    let target = current.parent.join(&name).ok()?;
    let mut options = CopyFileOptions::private_data();
    options.expected_source = Some(row.file);
    options.expected_target_parent = Some(current.directory);
    options.strict_durability = true;
    crate::operations::engine()
        .await
        .ok()?
        .execute(hics_fm_ops::Mutation::CopyFile { source: row.uri.clone(), target, options }, cx)
        .await
        .ok()?;
    Some(format!("saved:{}", EntryName::new(name).ok()?.display_one_line()))
}

impl qobject::PropertiesModel {
    pub fn version_request(mut self: Pin<&mut Self>, index: i32, restore: bool) {
        if *self.version_busy()
            || *self.busy()
            || !*self.can_checksum()
            || self.rust().cancellation.is_cancelled()
        {
            return;
        }
        let (Some(uri), Some(id), Some(runtime)) =
            (self.rust().uri.clone(), self.rust().inspected_identity, crate::runtime_handle())
        else {
            return;
        };
        let selected =
            usize::try_from(index).ok().and_then(|i| self.rust().version_rows.get(i)).cloned();
        if selected.is_none() && (index != -1 || restore) {
            return;
        }
        if index == -1 {
            self.as_mut().rust_mut().version_rows.clear();
            self.as_mut().set_versions(QString::default());
        }
        let mut cx = OpContext::new(DirGeneration(self.rust().generation));
        cx.cancellation = self.rust().cancellation.child_token();
        cx.deadline = Some(Instant::now() + Duration::from_secs(if index < 0 { 15 } else { 600 }));
        let token = cx.cancellation.clone();
        let qt = self.qt_thread();
        self.as_mut().set_version_busy(true);
        self.as_mut().set_version_result(QString::default());
        runtime.spawn(async move {
            let work = async move {
                let current = read_version(uri, 0, &cx).await?;
                if current.file != id {
                    return None;
                }
                if let Some(row) = selected {
                    return Some((None, execute(&current, &row, restore, cx).await?));
                }
                let rows = discover(&current, &cx).await?;
                let status = if rows.is_empty() { "empty" } else { "found" };
                let labels: Vec<_> = rows
                    .iter()
                    .map(|r| {
                        serde_json::json!({
                            "id": r.number.to_string(),
                            "size": r.size.to_string(),
                            "time": r.modified.map(|t| t.sec)
                        })
                    })
                    .collect();
                let json = serde_json::Value::Array(labels).to_string();
                Some((Some((rows, json)), status.to_owned()))
            };
            let result = crate::worker::recover_worker("previous versions", work).await;
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if token.is_cancelled() {
                    return;
                }
                let (rows, status) =
                    result.ok().flatten().unwrap_or_else(|| (None, "failed".to_owned()));
                if let Some((rows, json)) = rows {
                    model.as_mut().rust_mut().version_rows = rows;
                    model.as_mut().set_versions(QString::from(&json));
                }
                model.as_mut().set_version_result(QString::from(&status));
                model.set_version_busy(false);
            }));
        });
    }
}
