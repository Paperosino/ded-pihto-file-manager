//! An advisory snapshot, deliberately separate from copy inputs and conflict decisions.
use super::*;
use hics_fm_core::portability::{Risk, Target};

// Read immediate children, including implicit directories and hidden names.
// No member payloads are needed. Never treat a partial listing as an empty ZIP.
async fn zip_names(source: Source, token: CancellationToken) -> Option<Vec<EntryName>> {
    use hics_fm_backend_archive::{Address, ArchiveBackend};
    let expected = source.expected?;
    let mut cx = OpContext::new(DirGeneration(0));
    cx.cancellation = token;
    let same_file = || async {
        let stat = LocalBackend
            .stat(&source.uri, Follow::NoFollow, StatSync::Refresh, cx.child())
            .await
            .ok()?;
        (stat.kind == EntryKind::File && expected.matches_observation(stat.local_identity?))
            .then_some((stat.size, stat.mtime, stat.ctime))
    };
    let before = same_file().await?;
    let root = Address::container_root(&source.uri).ok()?;
    let mut options = hics_fm_vfs::ListOptions::default();
    options.include_hidden = true;
    let stream = ArchiveBackend::default().list(&root, options, cx.child()).ok()?;
    let names = read_names(stream, &cx).await?;
    (before == same_file().await?).then_some(names)
}

async fn read_names(mut stream: hics_fm_vfs::DirStream, cx: &OpContext) -> Option<Vec<EntryName>> {
    let result = async {
        let mut names = Vec::new();
        let mut bytes = 0usize;
        loop {
            cx.check().ok()?;
            let batch = stream.next().await?.ok()?;
            for entry in batch.entries {
                bytes = bytes.checked_add(entry.name.as_bytes().len())?;
                if entry.archive_truncated || names.len() >= 100_000 || bytes > 16 * 1024 * 1024 {
                    return None;
                }
                names.push(entry.name);
            }
            if batch.complete {
                return Some(names);
            }
        }
    }
    .await;
    stream.close().await.ok()?;
    result
}

// Only positively identified ordinary Linux destinations skip the advisory.
// A mount snapshot never authorizes a write or replaces the engine's guards.
fn volume_profile(fs: &[u8], path: &[u8]) -> Option<&'static str> {
    match fs {
        b"vfat" | b"fat" | b"msdos" => Some("fat"),
        b"exfat" | b"fuse.exfat" => Some("exfat"),
        b"cifs" | b"smb3" | b"smbfs" | b"fuse.smbnetfs" => Some("smb"),
        b"fuse.gvfsd-fuse" if path.split(|b| *b == b'/').any(|p| p.starts_with(b"smb-share:")) => {
            Some("smb")
        },
        b"ext4" | b"ext3" | b"ext2" | b"btrfs" | b"xfs" | b"tmpfs" | b"overlay" | b"f2fs"
        | b"zfs" => None,
        _ => Some("unknown"),
    }
}

async fn directory_names(uri: &Uri, token: CancellationToken) -> Option<Vec<EntryName>> {
    let mut cx = OpContext::new(DirGeneration(0));
    cx.cancellation = token;
    cx.deadline = Some(std::time::Instant::now() + std::time::Duration::from_secs(10));
    let mounted = hics_fm_vfs::mounts::listing_kind(uri).await.is_some();
    cx.check().ok()?;
    let mut options = hics_fm_vfs::ListOptions::default();
    options.include_hidden = true;
    let stream =
        crate::network_runtime::listing(mounted, || LocalBackend.list(uri, options, cx.child()))
            .ok()?;
    read_names(stream, &cx).await
}

// Keep disjoint sibling namespaces separate. Reuse the copy planner for
// no-follow traversal; the advisory plan cannot be replayed as a mutation.
struct Siblings {
    sources: Vec<Source>,
    occupied: Vec<EntryName>,
    prefix: usize,
}

async fn descendants(
    roots: &[Source],
    destination: Option<&Uri>,
    occupied: &[EntryName],
    token: CancellationToken,
) -> Option<Vec<Siblings>> {
    let mut groups = Vec::new();
    let mut cx = OpContext::new(DirGeneration(0));
    cx.cancellation = token;
    cx.deadline = Some(std::time::Instant::now() + std::time::Duration::from_secs(30));
    let mut limits = TreeLimits::default();
    limits.entries = 50_000;
    limits.uri_bytes = 16 * 1024 * 1024;
    limits.depth = 256;
    let mut occupied_left = 100_000usize.checked_sub(occupied.len())?;
    for root in roots {
        cx.check().ok()?;
        if !root.uri.is_local() {
            return None;
        }
        let stat = LocalBackend
            .stat(&root.uri, Follow::NoFollow, StatSync::Refresh, cx.child())
            .await
            .ok()?;
        if stat.kind != EntryKind::Directory {
            continue;
        }
        let identity = stat.local_identity?;
        if root.expected.is_some_and(|id| !id.matches_observation(identity)) {
            return None;
        }
        let plan = plan_tree_ref(&LocalBackend, root.uri.clone(), identity, limits, cx.child())
            .await
            .ok()?;
        limits.entries = limits.entries.checked_sub(plan.entries.len())?;
        let mut parents = std::collections::BTreeMap::<usize, Vec<usize>>::new();
        for (i, row) in plan.entries.iter().enumerate() {
            limits.uri_bytes = limits.uri_bytes.checked_sub(row.source.as_str().len())?;
            if let Some(parent) = row.parent {
                parents.entry(parent).or_default().push(i);
            }
        }
        let base = root.uri.local_bytes();
        let start = base.iter().rposition(|b| *b == b'/')? + 1;
        let mut targets = std::collections::BTreeMap::new();
        if let Some(dir) = destination
            && occupied.iter().any(|name| name.as_bytes() == &base[start..])
        {
            targets.insert(0, dir.join(&base[start..]).ok()?);
        }
        for (index, children) in parents {
            cx.check().ok()?;
            let parent = &plan.entries[index];
            let mut existing = Vec::new();
            if let Some(target) = targets.remove(&index) {
                let stat = LocalBackend
                    .stat(&target, Follow::NoFollow, StatSync::Refresh, cx.child())
                    .await
                    .ok()?;
                if stat.kind == EntryKind::Directory {
                    existing = directory_names(&target, cx.cancellation.child_token()).await?;
                    occupied_left = occupied_left.checked_sub(existing.len())?;
                    let entries = existing
                        .iter()
                        .map(EntryName::as_bytes)
                        .collect::<std::collections::HashSet<_>>();
                    for &i in &children {
                        let row = &plan.entries[i];
                        if row.entry.kind == EntryKind::Directory
                            && entries.contains(row.entry.name.as_bytes())
                        {
                            targets.insert(i, target.join(row.entry.name.as_bytes()).ok()?);
                        }
                    }
                }
            }
            let sources = children
                .into_iter()
                .map(|i| {
                    let row = &plan.entries[i];
                    Source { uri: row.source.clone(), expected: row.entry.local_identity }
                })
                .collect();
            groups.push(Siblings {
                sources,
                occupied: existing,
                prefix: parent.source.local_bytes().len().checked_sub(start)? + 1,
            });
        }
    }
    Some(groups)
}

async fn inspect(
    snapshot: String,
    profile: String,
    guard: CancellationToken,
) -> Option<(Arc<Value>, String)> {
    use std::os::unix::ffi::OsStrExt;
    let mut existing = Vec::new();
    let mut profile = profile;
    let mut destination = None;
    let mut sources = if let Some(path) = profile.strip_prefix("copy:") {
        let path = path.to_owned();
        let (sources, uri) = tokio::task::spawn_blocking(move || parse_request(&snapshot, &path))
            .await
            .ok()?
            .ok()?;
        let plan = hics_fm_vfs::mounts::MountPlan::try_load().await.ok();
        let bytes = uri.local_bytes();
        let fs = plan
            .as_ref()
            .and_then(|p| p.at(std::path::Path::new(std::ffi::OsStr::from_bytes(bytes))))
            .map(|v| v.key.filesystem.as_slice())
            .unwrap_or_default();
        let Some(kind) = volume_profile(fs, bytes) else {
            return Some((Arc::new(Value::Null), r#"{"skip":true}"#.into()));
        };
        profile = kind.into();
        existing = directory_names(&uri, guard.clone()).await?;
        destination = Some(uri);
        sources
    } else {
        tokio::task::spawn_blocking(move || copy_sources::decode(&snapshot)).await.ok()?.ok()?
    };
    if let Some(index) = profile.strip_prefix("zip-add-") {
        let index = index.parse::<usize>().ok()?;
        if sources.len() != 2 || index >= sources.len() {
            return None;
        }
        existing = zip_names(sources.remove(index), guard.clone()).await?;
        profile = "zip".into();
    }
    let children = descendants(&sources, destination.as_ref(), &existing, guard.clone()).await?;
    tokio::task::spawn_blocking(move || {
        if guard.is_cancelled() {
            return None;
        }
        let mut map = prepare(sources, &profile, &existing, 0).ok()?;
        let mut affected = map["affected"].as_u64()?;
        for group in children {
            if guard.is_cancelled() {
                return None;
            }
            let mut child = prepare(group.sources, &profile, &group.occupied, group.prefix).ok()?;
            affected += child["affected"].as_u64()?;
            map["entries"].as_array_mut()?.append(child["entries"].as_array_mut()?);
        }
        map["affected"] = json!(affected);
        let rows = map["entries"]
            .as_array()?
            .iter()
            .filter(|row| row["issues"].as_array().is_some_and(|v| !v.is_empty()))
            .take(100)
            .collect::<Vec<_>>();
        let preview = json!({"affected":map["affected"],"rows":rows,"uncertain":map["uncertain"]})
            .to_string();
        Some((Arc::new(map), preview))
    })
    .await
    .ok()
    .flatten()
}

fn prepare(
    sources: Vec<Source>,
    profile: &str,
    existing: &[EntryName],
    prefix: usize,
) -> Result<Value, String> {
    let target = match profile {
        "fat" => Target::Fat,
        "exfat" => Target::ExFat,
        "smb" => Target::Smb,
        "zip" => Target::Zip,
        _ => Target::Unknown,
    };
    let names = sources
        .iter()
        .map(|source| {
            if !source.uri.is_local() {
                return Err("unsupported".to_owned());
            }
            let bytes = source.uri.local_bytes().rsplit(|b| *b == b'/').next().unwrap_or_default();
            EntryName::new(bytes.to_vec()).map_err(|e| e.to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut entries=names.iter().zip(&sources).map(|(name,source)|json!({
        "uri":source.uri.as_str(),"original":name.edit_text(),"proposed":name.edit_text(),"issues":[]
    })).collect::<Vec<_>>();
    let findings = target.check(&names, existing, None, prefix);
    for finding in &findings {
        let row = &mut entries[finding.index];
        row["proposed"] = json!(finding.suggestion.as_ref().map(EntryName::edit_text));
        row["issues"] = json!(
            finding
                .risks
                .iter()
                .map(|risk| match risk {
                    Risk::Character => "character",
                    Risk::Length => "length",
                    Risk::Collision => "collision",
                    Risk::Encoding => "encoding",
                })
                .collect::<Vec<_>>()
        );
    }
    Ok(
        json!({"version":1,"profile":profile,"uncertain":target.uncertain(),"affected":findings.len(),"entries":entries}),
    )
}

impl qobject::CopyJob {
    pub fn review_names(mut self: Pin<&mut Self>, snapshot: &QString, profile: &QString) {
        let token = CancellationToken::new();
        {
            let mut state = self.as_mut().rust_mut();
            state.name_token.cancel();
            state.name_token = token.clone();
            state.name_map = None;
        }
        self.as_mut().set_saving_map(false);
        self.as_mut().set_map_status(QString::default());
        self.as_mut().set_name_review(QString::default());
        if snapshot.is_empty() {
            return;
        }
        let Some(runtime) = crate::runtime_handle() else {
            self.set_name_review(QString::from(r#"{"failed":true}"#));
            return;
        };
        let snapshot = snapshot.to_string();
        let profile = profile.to_string();
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let result = inspect(snapshot, profile, token.clone()).await;
            crate::delivery(qt.queue(move |mut job| {
                crate::require_gui_thread();
                if token.is_cancelled() {
                    return;
                }
                if let Some((map, preview)) = result {
                    job.as_mut().rust_mut().name_map = (!map.is_null()).then_some(map);
                    job.set_name_review(QString::from(&preview));
                } else {
                    job.set_name_review(QString::from(r#"{"failed":true}"#));
                }
            }));
        });
    }

    pub fn save_name_map(mut self: Pin<&mut Self>) {
        if *self.saving_map() {
            return;
        }
        let Some(map) = self.rust().name_map.clone() else { return };
        let Some(runtime) = crate::runtime_handle() else { return };
        let token = self.rust().name_token.clone();
        let qt = self.qt_thread();
        self.as_mut().set_saving_map(true);
        self.as_mut().set_map_status(crate::model::message("report_saving", &[]));
        runtime.spawn(async move {
            let guard = token.clone();
            let result = tokio::task::spawn_blocking(move || -> Result<_, String> {
                let journal = crate::operations::journal_path().map_err(|e| e.to_string())?;
                let dir = journal.parent().ok_or("state")?.join("reports");
                crate::report_store::save_name_map(&map, &dir, &|| guard.is_cancelled())
                    .map_err(|e| e.to_string())
            })
            .await
            .map_err(|e| e.to_string())
            .and_then(|v| v);
            crate::delivery(qt.queue(move |mut job| {
                crate::require_gui_thread();
                if token.is_cancelled() {
                    return;
                }
                job.as_mut().set_saving_map(false);
                job.set_map_status(match result {
                    Ok(saved) => {
                        let status = if let Some(detail) = saved.durability_warning {
                            crate::model::message("report_durability", &[&detail])
                        } else {
                            crate::model::message("report_saved", &[])
                        };
                        QString::from(&format!("{} {}", status, saved.path.display()))
                    },
                    Err(error) => crate::model::message("report_save_failed", &[&error]),
                });
            }));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn nested_names_are_scoped_by_parent() -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("folder");
        for name in ["a", "b"] {
            std::fs::create_dir_all(root.join(name))?;
            std::fs::write(root.join(name).join("readme"), "one")?;
        }
        std::fs::write(root.join("a/README"), "two")?;
        std::os::unix::fs::symlink(&root, root.join("loop"))?;
        let inputs = copy_sources::encode(&[Source {
            uri: Uri::from_absolute_bytes(root.as_os_str().as_encoded_bytes())?,
            expected: None,
        }])?;
        let (map, _) = inspect(inputs, "zip".into(), CancellationToken::new())
            .await
            .ok_or("no nested names")?;
        assert_eq!(map["affected"], 2, "only siblings collide");
        assert_eq!(map["entries"].as_array().map(Vec::len), Some(7), "do not follow symlinks");
        Ok(())
    }

    #[test]
    fn mount_profiles_keep_uncertainty_distinct() {
        for (fs, profile) in [
            ("vfat", Some("fat")),
            ("fuse.exfat", Some("exfat")),
            ("exfat", Some("exfat")),
            ("cifs", Some("smb")),
            ("smb3", Some("smb")),
            ("btrfs", None),
            ("ext4", None),
            ("", Some("unknown")),
            ("fuse.gvfsd-fuse", Some("unknown")),
        ] {
            assert_eq!(volume_profile(fs.as_bytes(), b"/dir"), profile, "filesystem {fs}");
        }
        assert_eq!(
            volume_profile(b"fuse.gvfsd-fuse", b"/gvfs/smb-share:server=host,share=docs/a"),
            Some("smb"),
            "mounted SMB share uses server-side semantics"
        );
    }

    #[tokio::test]
    async fn destination_includes_hidden_entries_and_honours_cancel()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        std::fs::write(dir.path().join(".Hidden"), b"existing")?;
        std::fs::create_dir(dir.path().join("Readme"))?;
        let uri = Uri::from_absolute_bytes(dir.path().as_os_str().as_encoded_bytes())?;
        let token = CancellationToken::new();
        let names = directory_names(&uri, token.clone()).await.ok_or("directory read failed")?;
        let sources = [b"/src/.hidden".as_slice(), b"/src/README"]
            .iter()
            .map(|name| Ok(Source { uri: Uri::from_absolute_bytes(name)?, expected: None }))
            .collect::<Result<Vec<_>, Box<dyn std::error::Error>>>()?;
        for profile in ["fat", "exfat", "smb", "unknown"] {
            let map = prepare(sources.clone(), profile, &names, 0)?;
            assert_eq!(map["affected"], 2, "both names collide for {profile}");
            assert_eq!(
                map["uncertain"],
                matches!(profile, "smb" | "unknown"),
                "server rules for {profile}"
            );
        }
        token.cancel();
        assert!(directory_names(&uri, token).await.is_none(), "late listing cannot authorize copy");
        Ok(())
    }
}
