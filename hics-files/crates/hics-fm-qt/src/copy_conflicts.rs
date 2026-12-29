//! Advisory preflight only. The engine still enforces no-replace at publication.
use super::*;
use std::collections::HashSet;

impl qobject::CopyJob {
    pub fn inspect_conflicts(
        mut self: Pin<&mut Self>,
        sources: &QString,
        target: &QString,
        check_links: bool,
    ) {
        self.rust().probe.cancel();
        self.as_mut().rust_mut().link_request = None;
        self.as_mut().set_hardlink_ready(false);
        self.as_mut().set_hardlink_scanned(QString::default());
        let token = CancellationToken::new();
        self.as_mut().rust_mut().probe = token.clone();
        self.as_mut().set_conflict_rows(QString::default());
        let Some(runtime) = crate::runtime_handle() else { return };
        let sources = sources.to_string();
        let target = target.to_string();
        if sources.is_empty() || target.is_empty() {
            return;
        }
        let qt_rows = self.qt_thread();
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let mut ctx = OpContext::new(DirGeneration(0));
            ctx.cancellation = token.clone();
            ctx.deadline = Some(Instant::now() + std::time::Duration::from_secs(10));
            let rows =
                crate::worker::recover_worker("copy.conflicts", conflicts(&sources, &target, &ctx))
                    .await
                    .unwrap_or_default();
            let rows_token = token.clone();
            crate::delivery(qt_rows.queue(move |mut model| {
                crate::require_gui_thread();
                if !rows_token.is_cancelled() {
                    model.as_mut().set_conflict_rows(QString::from(
                        &rows.map_or_else(|| "null".into(), |v| json!(v).to_string()),
                    ));
                }
            }));
            if !check_links || token.is_cancelled() {
                return;
            }
            let eligible = crate::worker::recover_worker(
                "copy.hardlink",
                hardlink_destination(&sources, &target, &ctx),
            )
            .await
            .unwrap_or_default();
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if !token.is_cancelled() && !*model.busy() {
                    let scanned = QString::from(&target);
                    if let Some((dir, id)) = eligible {
                        model.as_mut().rust_mut().link_request = Some((sources, target, dir, id));
                        model.as_mut().set_hardlink_ready(true);
                    }
                    model.as_mut().set_hardlink_scanned(scanned);
                }
            }));
        });
    }
}

impl qobject::CopyJob {
    pub fn compare_conflict(
        mut self: Pin<&mut Self>,
        sources: &QString,
        target: &QString,
        index: i32,
    ) {
        self.rust().detail_probe.cancel();
        let token = CancellationToken::new();
        self.as_mut().rust_mut().detail_probe = token.clone();
        self.as_mut().set_conflict_detail(QString::default());
        let (Ok(index), Some(runtime)) = (usize::try_from(index), crate::runtime_handle()) else {
            return;
        };
        let qt = self.qt_thread();
        let sources = sources.to_string();
        let target = target.to_string();
        runtime.spawn(async move {
            let mut context = OpContext::new(DirGeneration(0));
            context.cancellation = token.clone();
            context.deadline = Some(Instant::now() + std::time::Duration::from_secs(5));
            let result = crate::worker::recover_worker(
                "copy.comparison",
                comparison(&sources, &target, index, &context),
            )
            .await
            .unwrap_or_default();
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if !token.is_cancelled() {
                    model.as_mut().set_conflict_detail(QString::from(&json!(result).to_string()));
                }
            }));
        });
    }
}

pub(crate) async fn conflicts(
    sources: &str,
    target: &str,
    context: &OpContext,
) -> Option<Vec<usize>> {
    context.check().ok()?;
    let (sources, dir) = parse_request_for_copy(sources, target, true).ok()?;
    let mut seen = HashSet::new();
    let mut conflicts = Vec::new();
    for (i, source) in sources.iter().enumerate() {
        context.check().ok()?;
        let leaf = source.uri.local_bytes().rsplit(|b| *b == b'/').next()?;
        if !seen.insert(leaf) {
            conflicts.push(i);
            continue;
        }
        let mut bytes = dir.local_bytes().to_vec();
        if !bytes.ends_with(b"/") {
            bytes.push(b'/');
        }
        bytes.extend_from_slice(leaf);
        let uri = Uri::from_absolute_bytes(&bytes).ok()?;
        match LocalBackend.stat(&uri, Follow::NoFollow, StatSync::Cached, context.child()).await {
            Ok(_) => conflicts.push(i),
            Err(VfsError::NotFound { .. }) => {},
            Err(_) => return None,
        }
    }
    context.check().ok()?;
    Some(conflicts)
}

async fn facts(uri: &Uri, ctx: &OpContext) -> Option<Value> {
    ctx.check().ok()?;
    let info =
        LocalBackend.stat(uri, Follow::NoFollow, StatSync::Refresh, ctx.child()).await.ok()?;
    let kind = match info.kind {
        EntryKind::File => "file",
        EntryKind::Directory => "folder",
        EntryKind::Symlink => "link",
        _ => "other",
    };
    Some(json!({"uri":uri.as_str(),"kind":kind,"size":info.size.map(|n|n.to_string()),
        "seconds":info.mtime.map(|t|t.sec.to_string()),"nanos":info.mtime.map(|t|t.nsec)}))
}

async fn local_pair(items: &[Source], dir: &Uri, ctx: &OpContext) -> Option<()> {
    ctx.check().ok()?;
    let mounts = hics_fm_vfs::mounts::MountPlan::load().await;
    ctx.check().ok()?;
    if mounts.lookup(dir).is_some() {
        return None;
    }
    for item in items {
        ctx.check().ok()?;
        if mounts.lookup(&item.uri).is_some() {
            return None;
        }
    }
    Some(())
}

async fn comparison(sources: &str, target: &str, index: usize, ctx: &OpContext) -> Option<Value> {
    ctx.check().ok()?;
    let (items, dir) = parse_request(sources, target).ok()?;
    local_pair(&items, &dir, ctx).await?;
    let source = &items.get(index)?.uri;
    let leaf = source.local_bytes().rsplit(|b| *b == b'/').next()?;
    let name = EntryName::new(leaf.to_vec()).ok()?;
    let child = |leaf: &[u8]| {
        let mut bytes = dir.local_bytes().to_vec();
        if !bytes.ends_with(b"/") {
            bytes.push(b'/');
        }
        bytes.extend_from_slice(leaf);
        Uri::from_absolute_bytes(&bytes).ok()
    };
    let dest = child(leaf)?;
    let left = facts(source, ctx).await?;
    let right = facts(&dest, ctx).await?;
    // This is a hint only. The copy engine must recheck the selected policy
    // and publish with no-replace even if the user inspected this pair.
    ctx.check().ok()?;
    let mut candidate = None;
    let limit = LocalBackend
        .filesystem_space(&dir, ctx.child())
        .await
        .ok()
        .and_then(|s| s.max_name_bytes)
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| *n > 0);
    if let Some(max) = limit {
        for n in 2..=10_000 {
            ctx.check().ok()?;
            let Some(numbered) = name.numbered(n, max) else { break };
            let path = child(numbered.as_bytes())?;
            match LocalBackend.stat(&path, Follow::NoFollow, StatSync::Refresh, ctx.child()).await {
                Ok(_) => continue,
                Err(VfsError::NotFound { .. }) => {
                    candidate = Some(numbered.edit_text().into_owned());
                    break;
                },
                Err(_) => break,
            }
        }
    }
    ctx.check().ok()?;
    Some(json!({"left":left,"right":right,"candidate":candidate}))
}

pub(super) async fn hardlink_destination(
    sources: &str,
    target: &str,
    context: &OpContext,
) -> Option<(Uri, hics_fm_vfs::LocalIdentity)> {
    context.check().ok()?;
    let (items, dir) = parse_request(sources, target).ok()?;
    local_pair(&items, &dir, context).await?;
    if items.is_empty() {
        return None;
    }
    let observed =
        LocalBackend.stat(&dir, Follow::NoFollow, StatSync::Refresh, context.child()).await.ok()?;
    let parent = observed.local_identity?;
    if observed.kind != EntryKind::Directory
        || LocalBackend.filesystem_space(&dir, context.child()).await.ok()?.read_only
    {
        return None;
    }
    for item in items {
        context.check().ok()?;
        let meta = LocalBackend
            .stat(&item.uri, Follow::NoFollow, StatSync::Refresh, context.child())
            .await
            .ok()?;
        let id = meta.local_identity?;
        if meta.kind != EntryKind::File
            || !item.expected?.matches_observation(id)
            || !hics_fm_backend_local::same_link_volume(id, parent)
        {
            return None;
        }
    }
    Some((dir, parent))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    #[tokio::test]
    async fn duplicate_raw_names_and_dangling_link_are_conflicts()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        symlink("missing", dir.path().join("occupied"))?;
        let mut inputs = Vec::new();
        for name in [b"/a/occupied".as_slice(), b"/b/raw-\xff", b"/c/raw-\xff", b"/d/raw-\xfe"] {
            inputs.push(Source { uri: Uri::from_absolute_bytes(name)?, expected: None });
        }
        let json = copy_sources::encode(&inputs)?;
        let ctx = OpContext::new(DirGeneration(0));
        let dest = dir.path().to_string_lossy();
        assert_eq!(
            conflicts(&json, &dest, &ctx).await,
            Some(vec![0, 2]),
            "dangling symlink and repeated basename only"
        );
        ctx.cancellation.cancel();
        assert!(
            hardlink_destination(&json, &dest, &ctx).await.is_none(),
            "cancelled hardlink scan enabled publication"
        );
        assert_eq!(
            conflicts(&json, &dest, &ctx).await,
            None,
            "cancellation must not imply no conflicts"
        );
        Ok(())
    }
    #[tokio::test]
    async fn comparison_previews_without_mutations_and_preserves_links()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("photo.bmp");
        let target = dir.path().join("folder");
        std::fs::create_dir(&target)?;
        std::fs::write(&source, b"abc")?;
        std::fs::write(target.join("photo.bmp"), b"12345")?;
        symlink("missing", target.join("photo (2).bmp"))?;
        let inputs = copy_sources::encode(&[Source {
            uri: Uri::from_absolute_bytes(source.as_os_str().as_encoded_bytes())?,
            expected: None,
        }])?;
        let ctx = OpContext::new(DirGeneration(0));
        let path = target.to_string_lossy();
        let pair = comparison(&inputs, &path, 0, &ctx).await.ok_or("no comparison")?;
        assert_eq!(pair["left"]["size"], "3");
        assert_eq!(pair["right"]["size"], "5");
        assert_eq!(pair["candidate"], "photo (3).bmp");
        for side in ["left", "right"] {
            assert_eq!(pair[side]["kind"], "file");
            assert!(pair[side]["seconds"].is_string(), "missing timestamp for {side}");
        }
        assert_eq!(std::fs::read_dir(&target)?.count(), 2);
        assert_eq!(std::fs::read(target.join("photo.bmp"))?, b"12345");
        std::fs::remove_file(target.join("photo.bmp"))?;
        symlink("missing", target.join("photo.bmp"))?;
        let pair = comparison(&inputs, &path, 0, &ctx).await.ok_or("dangling link")?;
        assert_eq!(pair["right"]["kind"], "link");
        ctx.cancellation.cancel();
        assert_eq!(comparison(&inputs, &path, 0, &ctx).await, None);
        Ok(())
    }
    mod decisions {
        use super::super::*;
        use crate::copy_job::tests::{capture_sources, engine, uri};
        use std::error::Error;

        #[test]
        fn malformed_policy_cannot_enable_keep_both() {
            for invalid in ["[-1]", "[10000]", "[true]", "null", "{}", "[1.2]"] {
                assert!(
                    ConflictPolicy::decode(false, invalid).is_none(),
                    "invalid policy {invalid}"
                );
            }
            assert!(
                ConflictPolicy::decode(false, &" ".repeat(65537)).is_none(),
                "oversized policy accepted"
            );
        }

        #[tokio::test]
        async fn hundred_conflicts_preserve_originals_and_undo_mixed_batch()
        -> Result<(), Box<dyn Error>> {
            let root = tempfile::tempdir()?;
            let target = root.path().join("target");
            std::fs::create_dir(&target)?;
            let mut input = Vec::new();
            for index in 0..=100 {
                let name = format!("entry-{index}.txt");
                let file = root.path().join(&name);
                std::fs::write(&file, format!("source-{index}"))?;
                input.push(uri(&file)?);
                if index != 0 {
                    std::fs::write(target.join(name), format!("existing-{index}"))?;
                }
            }
            let engine = engine(root.path()).await?;
            let ctx = || OpContext::new(DirGeneration(1));
            let sources = capture_sources(input).await;
            let encoded = copy_sources::encode(&sources)?;
            assert_eq!(
                conflicts::conflicts(&encoded, uri(&target)?.as_str(), &ctx()).await,
                Some((1..=100).collect())
            );
            let report = run_batch(
                &engine,
                &LocalBackend,
                sources,
                uri(&target)?,
                ctx(),
                BatchOptions {
                    keep_both: true,
                    exceptions: (1..=100).step_by(2).collect(),
                    ..BatchOptions::default()
                },
                &mut |_| {},
            )
            .await;
            assert_eq!(
                (report.processed, report.copied, report.skipped, report.created_targets.len()),
                (101, 51, 50, 51),
                "{}",
                report.error
            );
            assert_eq!(std::fs::read_dir(&target)?.count(), 151);
            for i in 1..=100 {
                let numbered = target.join(format!("entry-{i} (2).txt"));
                if i % 2 == 0 {
                    assert_eq!(std::fs::read_to_string(numbered)?, format!("source-{i}"));
                } else {
                    assert_eq!(
                        std::fs::symlink_metadata(numbered).err().map(|e| e.kind()),
                        Some(std::io::ErrorKind::NotFound)
                    );
                }
            }
            let entries = report
                .created_targets
                .into_iter()
                .map(|(target, id)| hics_fm_ops::CopyBatchEntry { target, identity: id.into() })
                .collect();
            let op = engine.remember_copy_batch(entries, ctx()).await?;
            engine.undo_copy_batch(op, ctx()).await?;
            assert_eq!(std::fs::read_dir(&target)?.count(), 100);
            for i in 1..=100 {
                let name = format!("entry-{i}.txt");
                assert_eq!(std::fs::read_to_string(target.join(&name))?, format!("existing-{i}"));
                assert_eq!(std::fs::read_to_string(root.path().join(name))?, format!("source-{i}"));
            }
            Ok(())
        }

        #[tokio::test]
        async fn pair_override_numbers_past_newcomer_and_skips_directory()
        -> Result<(), Box<dyn Error>> {
            let root = tempfile::tempdir()?;
            let target = root.path().join("target");
            let a = root.path().join("a.txt");
            let b = root.path().join("b");
            std::fs::create_dir(&target)?;
            std::fs::write(&a, b"first")?;
            std::fs::write(&b, b"second")?;
            std::fs::write(target.join("a.txt"), b"occupied")?;
            std::fs::create_dir(target.join("b"))?;
            std::fs::write(target.join("b/keep"), b"intact")?;
            let sources = capture_sources(vec![uri(&a)?, uri(&b)?]).await;
            let ctx = OpContext::new(DirGeneration(1));
            let conflicts = conflicts::conflicts(
                &copy_sources::encode(&sources)?,
                uri(&target)?.as_str(),
                &ctx,
            )
            .await;
            assert_eq!(conflicts, Some(vec![0, 1]));
            std::fs::write(target.join("a (2).txt"), b"newcomer")?;
            let policy = ConflictPolicy::decode(false, "[0]").ok_or("rejected policy")?;
            let report = run_batch(
                &engine(root.path()).await?,
                &LocalBackend,
                sources,
                uri(&target)?,
                ctx,
                BatchOptions {
                    keep_both: policy.keep_both,
                    exceptions: policy.exceptions,
                    ..BatchOptions::default()
                },
                &mut |_| {},
            )
            .await;
            assert_eq!((report.copied, report.skipped), (1, 1), "{:?}", report.rows);
            assert_eq!(std::fs::read(target.join("a.txt"))?, b"occupied");
            assert_eq!(std::fs::read(target.join("a (2).txt"))?, b"newcomer");
            assert_eq!(std::fs::read(target.join("a (3).txt"))?, b"first");
            assert_eq!(std::fs::read(target.join("b/keep"))?, b"intact");
            Ok(())
        }
    }
}
