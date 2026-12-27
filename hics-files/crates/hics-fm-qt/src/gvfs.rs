//! Bind the lifetime of the registry observer to the open storage dialog.
use super::*;
use hics_fm_backend_gvfs::{Client, monitor, mounts};
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_storage::StorageError;
use hics_fm_vfs::{Capability, EntryKind, OpContext, capability::supports, mounts::MountedKind};
use serde_json::{Value, json};
use std::{ffi::OsStr, os::unix::ffi::OsStrExt, path::Path};

pub(super) fn start(mut model: Pin<&mut qobject::StorageModel>) {
    let Some(runtime) = crate::runtime_handle() else { return };
    model.rust().registry.cancel();
    let cx = OpContext::new(DirGeneration(1));
    let token = cx.cancellation.clone();
    model.as_mut().rust_mut().registry = token.clone();
    let qt = model.qt_thread();
    runtime.spawn(async move {
        let (tx, mut rx) = tokio::sync::watch::channel((String::new(), Vec::<String>::new()));
        let work = monitor(&cx, |result| {
            let rows = result
                .unwrap_or_default()
                .into_iter()
                .filter(|m| {
                    m.visible()
                        && !matches!(
                            m.kind(),
                            "mtp" | "gphoto2" | "trash" | "network" | "computer" | "recent"
                        )
                })
                .map(|m| {
                    // ftpis is GVfs' internal name for implicit FTPS, not a URI
                    // scheme understood by the native transfer client.
                    let protocol = match m.kind() {
                        "ftpis" => "FTPS".to_owned(),
                        kind => kind.to_uppercase(),
                    };
                    json!({"gvfs":true,"network":true,"id":m.key(),
                    "label":format!("{} · {}",protocol,m.label())})
                })
                .collect::<Vec<_>>();
            let ids = rows.iter().filter_map(|r| r.get("id").and_then(|v| v.as_str()).map(str::to_owned)).collect();
            tx.send_replace((json!(rows).to_string(), ids));
        });
        let publish = async {
            while rx.changed().await.is_ok() {
                let (rows, ids) = rx.borrow_and_update().clone();
                let active = token.clone();
                let (sent, received) = tokio::sync::oneshot::channel();
                if qt
                    .queue(move |mut model| {
                        crate::require_gui_thread();
                        if !active.is_cancelled() {
                            if model
                                .rust()
                                .gvfs_current
                                .as_ref()
                                .is_some_and(|key| !ids.contains(key))
                            {
                                model.as_mut().rust_mut().gvfs_current = None;
                                model.as_mut().rust_mut().gvfs_page = None;
                                model.as_mut().cancel();
                                model.as_mut().set_remote(QString::default());
                                model.as_mut().set_failure(QString::from("backendUnavailable"));
                            }
                            if !active.is_cancelled() {
                                model.as_mut().set_gvfs_rows(QString::from(&rows));
                            }
                        }
                        if sent.send(()).is_err() { tracing::debug!(target:"hics_files", component="gvfs", "Request closed before reply"); }
                    })
                    .is_err()
                    || received.await.is_err()
                {
                    break;
                }
            }
        };
        tokio::select! {_=work=>{},_=publish=>{}}
    });
}

#[must_use = "handle the opened resource or propagate the failure"]
pub(super) async fn open(input: &str) -> Result<Value, StorageError> {
    open_with_budget(std::time::Duration::from_secs(30), |cx| open_inner(input, cx)).await
}

// Include mountinfo worker admission and revalidation in the same budget as
// D-Bus. StorageModel's outer select cancels this whole future on navigation.
async fn open_with_budget<F: Future<Output = Result<Value, StorageError>>>(
    budget: std::time::Duration,
    operation: impl FnOnce(OpContext) -> F,
) -> Result<Value, StorageError> {
    let deadline = std::time::Instant::now() + budget;
    let mut cx = OpContext::new(DirGeneration(1));
    cx.deadline = Some(deadline);
    tokio::time::timeout_at(deadline.into(), operation(cx))
        .await
        .map_err(|_| StorageError::Timeout)?
}

fn storage_error(error: hics_fm_vfs::VfsError) -> StorageError {
    match error {
        hics_fm_vfs::VfsError::Timeout => StorageError::Timeout,
        hics_fm_vfs::VfsError::Cancelled => StorageError::Cancelled,
        _ => StorageError::BackendUnavailable,
    }
}

async fn open_inner(input: &str, cx: OpContext) -> Result<Value, StorageError> {
    let row: Value = serde_json::from_str(input).map_err(|_| StorageError::Invalid)?;
    let id = row.get("id").and_then(|v| v.as_str()).ok_or(StorageError::Invalid)?;
    let mount = mounts(&cx)
        .await
        .map_err(storage_error)?
        .into_iter()
        .find(|m| m.visible() && m.key() == id)
        .ok_or(StorageError::Changed)?;
    if row.get("parts").is_some() || mount.fuse_path().is_none() {
        return browse(&mount, &row, &cx).await;
    }
    let bytes = mount.fuse_path().ok_or(StorageError::NoBridge)?;
    let root = std::path::PathBuf::from(
        std::env::var_os("XDG_RUNTIME_DIR").ok_or(StorageError::NoBridge)?,
    );
    if !root.is_absolute() {
        return Err(StorageError::NoBridge);
    }
    let path = Path::new(OsStr::from_bytes(bytes));
    if path.parent() != Some(Path::new(&root).join("gvfs").as_path()) || path.file_name().is_none()
    {
        return Err(StorageError::NoBridge);
    }
    let uri = Uri::from_absolute_bytes(bytes).map_err(|_| StorageError::Invalid)?;
    let before = hics_fm_vfs::mounts::listing_mount(&uri).await;
    if !matches!(before, Some((MountedKind::Fuse, _))) {
        return Err(StorageError::NoBridge);
    }
    let mut client = Client::default();
    if !supports(&client, Capability::Stat) {
        return Err(StorageError::Unsupported);
    }
    let info = client.stat(&mount, b"/", &cx).await.map_err(storage_error)?;
    if info.metadata.kind != EntryKind::Directory {
        return Err(StorageError::MissingFolder);
    }
    if hics_fm_vfs::mounts::listing_mount(&uri).await != before
        || !mounts(&cx)
            .await
            .map_err(storage_error)?
            .iter()
            .any(|m| m.key() == id && m.fuse_path() == Some(bytes))
    {
        return Err(StorageError::Changed);
    }
    Ok(json!({"open":uri.as_str()}))
}

/// Without a FUSE bridge the dialog can still enumerate directories. Preserve
/// bytes across QML round trips; a display label is never a path component.
async fn browse(
    mount: &hics_fm_backend_gvfs::Mount,
    row: &Value,
    cx: &OpContext,
) -> Result<Value, StorageError> {
    use hics_fm_core::EntryName;
    use hics_fm_vfs::VfsError;
    let parts: Vec<Vec<u8>> = match row.get("parts") {
        None => Vec::new(),
        Some(raw) => serde_json::from_value(raw.clone()).map_err(|_| StorageError::Invalid)?,
    };
    let mut path = vec![b'/'];
    let mut title = mount.label().to_string();
    if parts.len() > 128 {
        return Err(StorageError::Limit);
    }
    for component in &parts {
        let name = EntryName::new(component.clone()).map_err(|_| StorageError::Invalid)?;
        if path.len() > 1 {
            path.push(b'/');
        }
        path.extend_from_slice(name.as_bytes());
        if path.len() > 4096 {
            return Err(StorageError::Limit);
        }
        title.push('/');
        title.push_str(&name.display_one_line());
    }
    let origin = mount.picker_origin();
    let directory = origin.and_then(|base| {
        let local = Uri::from_absolute_bytes(&path).ok()?;
        let encoded = local.as_str().strip_prefix("file://")?;
        Some(format!("{base}{encoded}{}", if encoded.ends_with('/') { "" } else { "/" }))
    });
    let mut items = Vec::new();
    let mut bytes = 0usize;
    let mut limit = false;
    let mut client = Client::default();
    if !supports(&client, Capability::List) {
        return Err(StorageError::Unsupported);
    }
    client.list(mount,&path,hics_fm_backend_gvfs::StatPolicy::CheapOnly,cx,|batch|{
        for info in batch{
            let name=EntryName::new(info.name.unwrap_or_default()).map_err(|_|VfsError::InvalidInput("entry".into()))?;
            bytes=bytes.saturating_add(name.as_bytes().len());
            if bytes>1024*1024 || items.len()>=10000{
                limit=true;
                return Err(VfsError::InvalidInput("limit".into()))
            }
            let folder=info.metadata.kind==EntryKind::Directory;
            let leaf = if origin.is_some() && (folder || info.metadata.kind == EntryKind::File) {
                let mut raw = vec![b'/'];
                raw.extend_from_slice(name.as_bytes());
                let local = Uri::from_absolute_bytes(&raw).map_err(|_|VfsError::InvalidInput("entry".into()))?;
                local.as_str().strip_prefix("file:///").map(str::to_owned)
            } else { None };
            items.push(json!({"label":name.display_one_line(),"folder":folder,"leaf":leaf,"raw":folder.then(||name.as_bytes())}));
        }
        Ok(())
    }).await.map_err(|e|if limit{StorageError::Limit}else{storage_error(e)})?;
    let id = mount.key();
    if !mounts(cx).await.map_err(storage_error)?.iter().any(|m| m.key() == id) {
        return Err(StorageError::Changed);
    }
    items.sort_by_key(|v| v.get("folder").and_then(|v| v.as_bool()) != Some(true));
    Ok(
        json!({"gvfsListing":{"scheme":"gvfs","directory":directory,"id":id,"title":title,"back":!parts.is_empty(),"parts":parts,"items":items}}),
    )
}

/// Resolve one step from a committed page. The caller navigates by index,
/// never by a user-supplied path. Validate the entire suffix before moving.
pub(super) fn picker_child(page: &Value, target: &str) -> Option<i32> {
    let dir = page.get("directory")?.as_str()?;
    if !dir.ends_with('/') || !target.ends_with('/') || target.len() > 16384 {
        return None;
    }
    let suffix = target.strip_prefix(dir)?.strip_suffix('/')?;
    let depth = page.get("parts")?.as_array()?.len();
    if depth + suffix.split('/').count() > 128 {
        return None;
    }
    let local = Uri::parse(&format!("file:///{suffix}")).ok()?;
    if local.as_str().strip_prefix("file:///")? != suffix
        || local
            .local_bytes()
            .split(|b| *b == b'/')
            .skip(1)
            .any(|part| matches!(part, b"" | b"." | b".."))
    {
        return None;
    }
    let next = suffix.split('/').next()?;
    let mut matching = page
        .get("items")?
        .as_array()?
        .iter()
        .enumerate()
        .filter(|(_, row)| row.get("leaf").and_then(Value::as_str) == Some(next));
    let (index, row) = matching.next()?;
    if matching.next().is_some() || !row.get("folder")?.as_bool()? {
        return None;
    }
    i32::try_from(index).ok()
}

#[cfg(test)]
mod tests {
    use super::{Client, DirGeneration, OpContext, Uri, supports};
    use hics_fm_backend_archive::ArchiveBackend;
    use hics_fm_backend_local::LocalBackend;
    use hics_fm_search::SearchBackend;
    use hics_fm_vfs::{
        Capability as C, CopyFileOptions, RenameFlags, VfsBackend, VfsError, capability::Provider,
    };

    #[tokio::test]
    async fn stalled_mount_lookup_times_out_even_outside_dbus() {
        use super::{StorageError, open_with_budget, storage_error};
        use std::time::Duration;

        let lookup = open_with_budget(Duration::from_millis(20), |cx| async move {
            assert!(cx.deadline.is_some(), "missing shared GVfs deadline");
            std::future::pending().await
        });
        let result = tokio::time::timeout(Duration::from_secs(2), lookup).await;
        assert!(matches!(result, Ok(Err(StorageError::Timeout))), "open stalled: {result:?}");
        assert!(
            matches!(storage_error(VfsError::Timeout), StorageError::Timeout),
            "GVfs timeouts must reach the storage dialog"
        );
        assert!(
            matches!(storage_error(VfsError::Cancelled), StorageError::Cancelled),
            "GVfs cancellation must not be reported as disconnection"
        );
    }

    #[test]
    fn picker_step_requires_unique_descendant_on_same_mount() {
        use super::{json, picker_child};
        let base = "ftps://example.org:2121/root/";
        let mut page = json!({"directory":base,"parts":[[1]],"items":[
            {"leaf":"file","folder":false},{"leaf":"raw%FF","folder":true}
        ]});
        assert_eq!(picker_child(&page, &format!("{base}raw%FF/a%20b/")), Some(1));
        for suffix in [
            "file/",
            "missing/",
            "raw%FF/../",
            "raw%FF/%2E%2E/",
            "raw%FF/%2f/",
            "raw%FF/%00/",
            "raw%FF//",
            "raw%FF/?x/",
            "raw%FF/#x/",
            "raw%FF/%GG/",
        ] {
            assert_eq!(picker_child(&page, &format!("{base}{suffix}")), None);
        }
        for changed in [
            "ftp://example.org:2121/root/",
            "ftps://example.org/root/",
            "ftps://user@example.org:2121/root/",
            "ftps://example.org:2121/root2/",
        ] {
            assert_eq!(picker_child(&page, &format!("{changed}raw%FF/")), None);
        }
        assert_eq!(picker_child(&page, &format!("{base}raw%FF/{}", "a/".repeat(127))), None);
        page["items"] = json!([{"leaf":"raw%FF","folder":true},{"leaf":"raw%FF","folder":false}]);
        assert_eq!(picker_child(&page, &format!("{base}raw%FF/")), None);
    }

    #[tokio::test]
    async fn four_backend_capabilities() -> Result<(), Box<dyn std::error::Error>> {
        let archive = ArchiveBackend::default();
        let search = SearchBackend::default();
        let client = Client::default();
        let local = &[
            C::Stat,
            C::List,
            C::Read,
            C::Watch,
            C::Mode,
            C::Acl,
            C::DirectorySync,
            C::TreeCheck,
            C::Space,
            C::Copy,
            C::RenameNoReplace,
            C::Trash,
            C::RemoveEmpty,
            C::Unlink,
            C::Mkdir,
            C::SymlinkCopy,
            C::DirectoryMetadata,
            C::HardLink,
            C::Create,
            C::CopyXattrs,
            C::SparseCopy,
        ];
        let cases: [(&str, &dyn Provider, &[C]); 4] = [
            ("local", &LocalBackend, local),
            ("archive", &archive, &[C::Stat, C::List, C::Read, C::Stream]),
            ("search", &search, &[C::Stat, C::List]),
            ("gvfs", &client, &[C::Stat, C::List]),
        ];
        for (name, provider, expected) in cases {
            assert_eq!(provider.capabilities().len(), expected.len(), "{name}");
            for &operation in expected {
                assert!(supports(provider, operation), "{name}: {operation:?}");
            }
            for operation in [C::RenameNoReplace, C::CopyXattrs, C::SparseCopy, C::AtomicReplace] {
                assert_eq!(
                    supports(provider, operation),
                    expected.contains(&operation),
                    "{name}: {operation:?}"
                );
            }
        }
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("query");
        std::fs::write(&source, b"unchanged")?;
        let target = dir.path().join("output");
        let dest = Uri::from_absolute_bytes(target.as_os_str().as_encoded_bytes())?;
        let query = Uri::from_parts(
            hics_fm_core::UriScheme::Search,
            "",
            source.as_os_str().as_encoded_bytes(),
        )?;
        let cx = || OpContext::new(DirGeneration(1));
        assert!(
            matches!(
                search.rename(&query, &dest, RenameFlags::NoReplace, cx()).await,
                Err(VfsError::Unsupported { .. })
            ),
            "search must refuse rename before lookup"
        );
        assert!(
            matches!(
                search.copy_file(&query, &dest, CopyFileOptions::private_data(), cx()).await,
                Err(VfsError::Unsupported { .. })
            ),
            "search must refuse copy before lookup"
        );
        hics_fm_test_fs::assert_absent!(target, "refused search mutation created a destination");
        assert_eq!(std::fs::read(source)?, b"unchanged");
        Ok(())
    }
}
