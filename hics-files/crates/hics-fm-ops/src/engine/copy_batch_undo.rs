//! One durable Undo record for a completed local copy batch.
use super::*;
use crate::journal::CopyBatchEntry;
use hics_fm_vfs::{CopyUndoGuard, CopyUndoLink, LocalIdentity};
use std::collections::HashSet;

// Directory entries may have different mount/birth observations. Never
// treat that as evidence that the underlying inodes are independent.
fn inode(id: LocalIdentity) -> (u32, u32, u64) {
    (id.device_major, id.device_minor, id.inode)
}

async fn parent_identity(
    engine: &OperationEngine,
    target: &Uri,
    context: &OpContext,
) -> Result<LocalIdentity, OperationError> {
    let parent =
        Uri::from_absolute_bytes(validated_parent(target)?).map_err(|e| invalid(&e.to_string()))?;
    let row = engine
        .0
        .backend
        .stat(&parent, Follow::NoFollow, StatSync::Refresh, context.child())
        .await?;
    row.local_identity
        .filter(|_| row.kind == EntryKind::Directory)
        .ok_or_else(|| VfsError::SourceChanged { uri: parent }.into())
}

impl OperationEngine {
    /// # Errors: returns an error when the operation fails.
    /// Persist the single copy-batch Undo record after a successful batch.
    pub async fn remember_copy_batch(
        &self,
        mut entries: Vec<CopyBatchEntry>,
        context: OpContext,
    ) -> Result<OpId, OperationError> {
        context.check()?;
        if entries.is_empty() || entries.len() > 10_000 {
            return Err(invalid("copy batch requires 1..10000 entries"));
        }
        let mut pairs = std::collections::HashMap::new();
        let mut targets = HashSet::with_capacity(entries.len());
        for entry in &mut entries {
            context.check()?;
            let target = Uri::parse(&entry.target).map_err(|e| invalid(&e.to_string()))?;
            if !target.is_local() {
                return Err(invalid("local copy undo required"));
            }
            let expected = entry.identity.local();
            let guard = if let Some(rows) = &context.copy_publications {
                rows.guard(&target, expected)
            } else {
                // Explicit standalone registrations have no copy job to observe.
                let parent = parent_identity(self, &target, &context).await?;
                let row = self
                    .0
                    .backend
                    .stat(&target, Follow::NoFollow, StatSync::Refresh, context.child())
                    .await?;
                CopyUndoGuard::capture(parent, &row).filter(|_| {
                    row.local_identity.is_some_and(|id| expected.matches_observation(id))
                })
            }
            .ok_or_else(|| VfsError::SourceChanged { uri: target })?;
            if context.copy_publications.is_some() {
                let (paired, count) = pairs.entry(expected).or_insert((guard.paired, 0usize));
                if *paired != guard.paired {
                    return Err(invalid("inconsistent copy pair"));
                }
                *count += 1;
            }
            entry.identity.copy_undo = Some(Box::new(guard));
            if !targets.insert(entry.target.clone()) {
                return Err(invalid("duplicate copy batch target"));
            }
        }
        if pairs.values().any(|&(paired, count)| count != if paired { 2 } else { 1 }) {
            return Err(invalid("incomplete or unverified copy pair"));
        }
        drop(targets);
        drop(pairs);
        context.check()?;
        let op = OpId::new()?;
        self.journal(move |journal| {
            journal.append_copy(op, entries)?;
            Ok(op)
        })
        .await
    }

    /// # Errors: returns an error when the operation fails.
    /// Latest completed copy group that is still the last journal record.
    pub async fn latest_copy_batch(
        &self,
    ) -> Result<Option<(OpId, Vec<CopyBatchEntry>)>, OperationError> {
        self.journal(|journal| {
            let Some((id, mut entries)) = journal.last_copy_batch()? else { return Ok(None) };
            // Legacy identity-only records remain readable, but cannot prove
            // that the contents are still the ones published by this job.
            if entries.iter().any(|e| e.identity.copy_undo.is_none()) {
                return Ok(None);
            }
            for entry in &mut entries {
                entry.identity.copy_undo = None;
            }
            Ok(Some((id, entries)))
        })
        .await
    }

    /// # Errors: returns an error when the operation fails.
    /// Delete the exact targets of one completed copy group, checking each identity.
    pub async fn undo_copy_batch(
        &self,
        op: OpId,
        context: OpContext,
    ) -> Result<Vec<Receipt>, OperationError> {
        context.check()?;
        let entries = self
            .journal(move |journal| {
                let (found, entries) = journal
                    .last_copy_batch()?
                    .ok_or_else(|| invalid("copy batch undo unavailable"))?;
                if found != op {
                    return Err(invalid("copy batch undo is not the latest record"));
                }
                Ok(entries)
            })
            .await?;
        // A replaced ancestor must stop the whole plan before a single child
        // is removed. Recheck at execution too, then let rmdir reject arrivals.
        let mut counts = BTreeMap::new();
        for entry in &entries {
            let id = entry.identity.local();
            let paired = entry.identity.copy_undo.as_ref().is_some_and(|guard| guard.paired);
            let (original, count, marked) = counts.entry(inode(id)).or_insert((id, 0u32, paired));
            if *original != id || *marked != paired {
                return Err(invalid("inconsistent hardlink observations"));
            }
            *count += 1;
        }
        let mut plan = Vec::with_capacity(entries.len());
        for entry in entries {
            context.check()?;
            let source = Uri::parse(&entry.target).map_err(|e| invalid(&e.to_string()))?;
            let expected = entry.identity.local();
            let guard = entry.identity.copy_undo.ok_or_else(|| invalid("missing copy version"))?;
            if !source.is_local()
                || !guard
                    .parent
                    .matches_observation(parent_identity(self, &source, &context).await?)
            {
                return Err(VfsError::SourceChanged { uri: source }.into());
            }
            let stat = self
                .0
                .backend
                .stat(&source, Follow::NoFollow, StatSync::Refresh, context.child())
                .await?;
            if !guard.matches(&stat)
                || !stat.local_identity.is_some_and(|actual| expected.matches_observation(actual))
            {
                return Err(VfsError::SourceChanged { uri: source }.into());
            }
            let key = inode(expected);
            let aliases = counts.get(&key).ok_or_else(|| invalid("missing copy identity"))?.1;
            let links = if guard.paired {
                if aliases != 2 || stat.kind != EntryKind::File || stat.nlink != Some(2) {
                    return Err(VfsError::SourceChanged { uri: source }.into());
                }
                stat.nlink
            } else if aliases > 1 {
                // Explicit link creation leaves an original name outside Undo.
                if stat.kind != EntryKind::File || stat.nlink.is_none_or(|n| n <= aliases) {
                    return Err(VfsError::SourceChanged { uri: source }.into());
                }
                stat.nlink
            } else {
                None
            };
            let depth = source.local_bytes().iter().filter(|b| **b == b'/').count();
            let mutation = if stat.kind == EntryKind::Directory {
                Mutation::RemoveEmptyDirectory { source, expected }
            } else {
                Mutation::DeletePermanent { source, expected }
            };
            plan.push((std::cmp::Reverse(depth), mutation, *guard, key, links));
        }
        plan.sort_by_key(|(depth, ..)| *depth);
        let mut receipts = Vec::with_capacity(plan.len());
        let mut previous = BTreeMap::<_, Arc<CopyUndoLink>>::new();
        for (_, mutation, mut guard, key, links) in plan {
            context.check()?;
            let mut removal = context.child();
            if let Some(mut before) = links {
                if let Some(link) = previous.get(&key) {
                    let Some((_, _, changed)) = &mut guard.version else {
                        return Err(invalid("missing hardlink version"));
                    };
                    *changed = *link.after.get().ok_or_else(|| invalid("unverified unlink"))?;
                    before = link.before - 1;
                }
                let link = Arc::new(CopyUndoLink { before, after: Default::default() });
                removal.copy_undo_link = Some(link.clone());
                previous.insert(key, link);
            }
            removal.copy_undo = Some(guard);
            let receipt = self.execute(mutation, removal).await?;
            receipts.push(receipt);
        }
        Ok(receipts)
    }
}

fn invalid(message: &str) -> OperationError {
    VfsError::InvalidInput(message.into()).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_backend_local::LocalBackend;
    use hics_fm_core::{DirGeneration, Uri};
    use hics_fm_vfs::{Follow, StatSync, VfsBackend};
    use std::{fs, sync::Arc};

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn context() -> OpContext {
        OpContext::new(DirGeneration(1))
    }

    fn uri(path: &std::path::Path) -> Result<Uri, hics_fm_core::UriError> {
        use std::os::unix::ffi::OsStrExt;
        Uri::from_absolute_bytes(path.as_os_str().as_bytes())
    }

    #[tokio::test]
    async fn hardlink_copy_undo_keeps_external_original() -> TestResult {
        use std::os::unix::fs::MetadataExt;
        let root = tempfile::tempdir()?;
        let source = root.path().join("original");
        fs::write(&source, b"keep")?;
        let backend = Arc::new(LocalBackend);
        let path = root.path().join("state/undo.jsonl");
        let engine = OperationEngine::open(&path, backend.clone(), Limits::default()).await?;
        let mut entries = Vec::new();
        for name in ["first", "second", "third"] {
            let created = root.path().join(name);
            fs::hard_link(&source, &created)?;
            let target = uri(&created)?;
            let identity = backend
                .stat(&target, Follow::NoFollow, StatSync::Refresh, context())
                .await?
                .local_identity
                .ok_or("no hardlink identity")?;
            entries.push(CopyBatchEntry { target: target.to_string(), identity: identity.into() });
        }
        let group = engine.remember_copy_batch(entries, context()).await?;
        drop(engine);
        let reopened = OperationEngine::open(&path, backend, Limits::default()).await?;
        let removed = reopened.undo_copy_batch(group, context()).await?;
        assert_eq!(removed.len(), 3, "link count or ctime was not advanced after unlink");
        for name in ["first", "second", "third"] {
            hics_fm_test_fs::assert_absent!(root.path().join(name), "created hardlink remains");
        }
        assert_eq!(fs::metadata(&source)?.nlink(), 1, "unexpected link count after Undo");
        assert_eq!(fs::read(source)?, b"keep", "external source changed");
        Ok(())
    }

    #[tokio::test]
    async fn merge_undo_refuses_in_place_edit_before_registration() -> TestResult {
        use std::os::unix::fs::MetadataExt;
        let root = tempfile::tempdir()?;
        let dst = root.path().join("merged");
        fs::create_dir(&dst)?;
        let backend = Arc::new(LocalBackend);
        let path = root.path().join("state/undo.jsonl");
        let engine = OperationEngine::open(&path, backend.clone(), Limits::default()).await?;
        let mut job = context();
        job.copy_publications = Some(Arc::new(hics_fm_vfs::CopyPublications::default()));
        let mut entries = Vec::new();
        for name in ["first", "edited"] {
            let from = root.path().join(name);
            fs::write(&from, b"copy")?;
            let source = uri(&from)?;
            let target = uri(&dst.join(name))?;
            let mut options = CopyFileOptions::private_data();
            options.expected_source = backend
                .stat(&source, Follow::NoFollow, StatSync::Refresh, context())
                .await?
                .local_identity;
            options.expected_target_parent = backend
                .stat(&uri(&dst)?, Follow::NoFollow, StatSync::Refresh, context())
                .await?
                .local_identity;
            let receipt =
                engine.execute(Mutation::CopyFile { source, target, options }, job.child()).await?;
            let id = receipt.copied.and_then(|r| r.published_identity).ok_or("no publication")?;
            entries
                .push(CopyBatchEntry { target: receipt.target.to_string(), identity: id.into() });
        }
        let edited = dst.join("edited");
        let inode = fs::metadata(&edited)?.ino();
        fs::write(&edited, b"user")?;
        fs::File::options().write(true).open(&edited)?.set_modified(std::time::UNIX_EPOCH)?;
        assert_eq!(fs::metadata(&edited)?.ino(), inode, "fixture replaced the inode");
        let group = engine.remember_copy_batch(entries, job).await?;
        drop(engine);
        let reopened = OperationEngine::open(&path, backend, Limits::default()).await?;
        assert!(
            matches!(
                reopened.undo_copy_batch(group, context()).await,
                Err(OperationError::Backend(VfsError::SourceChanged { .. }))
            ),
            "edited copy authorized deletion after restart"
        );
        assert_eq!(fs::read(dst.join("first"))?, b"copy", "partial deletion before preflight");
        assert_eq!(fs::read(edited)?, b"user", "in-place edit lost");
        Ok(())
    }

    #[tokio::test]
    async fn merge_undo_refuses_swapped_parent_with_same_hardlink() -> TestResult {
        let root = tempfile::tempdir()?;
        let dst = root.path().join("merged");
        let other = root.path().join("other");
        fs::create_dir(&dst)?;
        fs::create_dir(&other)?;
        let child = dst.join("file");
        fs::write(&child, b"copy")?;
        fs::hard_link(&child, other.join("file"))?;
        let target = uri(&child)?;
        let backend = Arc::new(LocalBackend);
        let before = backend.stat(&target, Follow::NoFollow, StatSync::Refresh, context()).await?;
        let id = before.local_identity.ok_or("no child identity")?;
        let path = root.path().join("state/undo.jsonl");
        let engine = OperationEngine::open(&path, backend.clone(), Limits::default()).await?;
        let entries = vec![CopyBatchEntry { target: target.to_string(), identity: id.into() }];
        let group = engine.remember_copy_batch(entries, context()).await?;
        drop(engine);
        let saved = root.path().join("saved");
        fs::rename(&dst, &saved)?;
        fs::rename(&other, &dst)?;
        let after = backend.stat(&target, Follow::NoFollow, StatSync::Refresh, context()).await?;
        assert_eq!(after.local_identity, Some(id), "fixture changed the hardlink identity");
        assert_eq!(after.ctime, before.ctime, "fixture changed the leaf version");
        let reopened = OperationEngine::open(&path, backend, Limits::default()).await?;
        assert!(
            matches!(
                reopened.undo_copy_batch(group, context()).await,
                Err(OperationError::Backend(VfsError::SourceChanged { .. }))
            ),
            "unchanged hardlink in substituted parent authorized deletion"
        );
        assert_eq!(fs::read(child)?, b"copy", "foreign hardlink removed");
        assert_eq!(fs::read(saved.join("file"))?, b"copy", "original target removed");
        Ok(())
    }

    #[tokio::test]
    async fn merge_undo_legacy_group_replays_without_delete_authority() -> TestResult {
        let root = tempfile::tempdir()?;
        let file = root.path().join("old");
        fs::write(&file, b"keep")?;
        let target = uri(&file)?;
        let backend = Arc::new(LocalBackend);
        let row = backend.stat(&target, Follow::NoFollow, StatSync::Refresh, context()).await?;
        let id = row.local_identity.ok_or("no legacy file identity")?;
        let path = root.path().join("undo.jsonl");
        let mut journal = Journal::open(&path, Limits::default())?;
        let op = OpId::new()?;
        journal.append_copy(
            op,
            vec![CopyBatchEntry { target: target.to_string(), identity: id.into() }],
        )?;
        drop(journal);
        let before = fs::read(&path)?;
        let engine = OperationEngine::open(&path, backend, Limits::default()).await?;
        assert!(engine.latest_copy_batch().await?.is_none(), "unsafe legacy offer");
        assert!(engine.undo_copy_batch(op, context()).await.is_err(), "legacy deletion allowed");
        assert_eq!(fs::read(file)?, b"keep", "legacy target deleted");
        assert_eq!(fs::read(path)?, before, "legacy journal rewritten");
        Ok(())
    }

    #[tokio::test]
    async fn paired_window_rotation_restores_group_undo_after_restart() -> TestResult {
        paired_rotation(None).await
    }

    #[tokio::test]
    async fn window_publications_survive_rotation_and_protect_edits() -> TestResult {
        paired_rotation(Some(false)).await?;
        paired_rotation(Some(true)).await
    }

    async fn paired_rotation(edit_before_registration: Option<bool>) -> TestResult {
        use std::os::unix::fs::MetadataExt;
        // Match CopyJob's per-job observations. A standalone registration
        // uses the original path without a publication map.
        let mut job = context();
        if edit_before_registration.is_some() {
            job.copy_publications = Some(Arc::new(hics_fm_vfs::CopyPublications::default()));
        }

        let root = tempfile::tempdir()?;
        let dst = root.path().join("out");
        fs::create_dir(&dst)?;
        let log = root.path().join("state/undo.jsonl");
        let backend = Arc::new(LocalBackend);
        // Keep one receipt from the first window alongside the second.
        let limits = Limits { operations: 3, ..Limits::default() };
        let engine = OperationEngine::open(&log, backend.clone(), limits).await?;
        let original_inode = fs::metadata(&log)?.ino();
        let parent = backend
            .stat(&uri(&dst)?, Follow::NoFollow, StatSync::Refresh, context())
            .await?
            .local_identity
            .ok_or("missing destination identity")?;
        let mut entries = Vec::new();
        let mut ids = Vec::new();
        for names in [["a", "b"], ["c", "d"]] {
            let mut ctx = job.child();
            ctx.batch_directory = Some((uri(&dst)?, Arc::new(fs::File::open(&dst)?)));
            let mut requests = Vec::new();
            for name in names {
                let source = root.path().join(name);
                fs::write(&source, name)?;
                let from = uri(&source)?;
                let mut options = CopyFileOptions::private_data();
                options.expected_source = backend
                    .stat(&from, Follow::NoFollow, StatSync::Refresh, context())
                    .await?
                    .local_identity;
                options.expected_target_parent = Some(parent);
                requests.push((from, uri(&dst.join(name))?, options, 1));
            }
            let results = engine.copy_regular_window(requests, ids.clone(), ctx).await?;
            assert_eq!(results.len(), 2, "declined normal window {names:?}");
            for result in results {
                let receipt = result?;
                ids.push(receipt.op);
                let identity = backend
                    .stat(&receipt.target, Follow::NoFollow, StatSync::Refresh, context())
                    .await?
                    .local_identity
                    .ok_or("published copy lacks identity")?;
                assert_eq!(
                    receipt.observed,
                    ObjectIdentity::from(identity),
                    "copy receipt identity changed"
                );
                entries.push(CopyBatchEntry {
                    target: receipt.target.to_string(),
                    identity: identity.into(),
                });
            }
            let paired = engine.journal(|journal| Ok(journal.paired_receipts)).await?;
            assert_eq!(paired, ids.len(), "window {names:?} fell back to separate writes");
        }
        assert_ne!(fs::metadata(&log)?.ino(), original_inode, "second window did not rotate");
        let edited = edit_before_registration == Some(true);
        if edited {
            // The individual commit for a has already rotated out. Make the
            // same-size edit deterministic even on coarse timestamp filesystems.
            let file = dst.join("a");
            let before = fs::metadata(&file)?;
            fs::write(&file, b"!")?;
            fs::File::open(&file)?.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(42))?;
            let after = fs::metadata(&file)?;
            assert_eq!(before.ino(), after.ino(), "fixture replaced the inode");
            assert_eq!(before.len(), after.len(), "fixture changed file length");
            assert_ne!(before.modified()?, after.modified()?, "fixture did not change mtime");
        }
        let group = engine.remember_copy_batch(entries.clone(), job.child()).await?;
        assert!(engine.drain(Duration::from_secs(2)).await, "copy writer did not drain");
        drop(engine);

        let replay = Journal::open_existing(&log, limits)?;
        assert_eq!(replay.state(ids[0]), None, "rotation retained the oldest operation");
        for id in &ids[1..] {
            assert_eq!(replay.state(*id), Some(crate::State::Committed), "lost commit {id}");
        }
        drop(replay);
        let reopened = OperationEngine::open(&log, backend, limits).await?;
        assert_eq!(
            reopened.latest_copy_batch().await?,
            Some((group, entries)),
            "restart lost the group or the target whose individual receipt expired"
        );
        if edited {
            assert!(
                matches!(
                    reopened.undo_copy_batch(group, context()).await,
                    Err(OperationError::Backend(VfsError::SourceChanged { .. }))
                ),
                "stale group must be rejected before the first removal"
            );
            for name in ["a", "b", "c", "d"] {
                let expected = if name == "a" { "!" } else { name };
                assert_eq!(fs::read(dst.join(name))?, expected.as_bytes(), "changed target {name}");
                assert_eq!(
                    fs::read(root.path().join(name))?,
                    name.as_bytes(),
                    "changed source {name}"
                );
            }
            return Ok(());
        }
        let undone = reopened.undo_copy_batch(group, context()).await?;
        assert_eq!(undone.len(), 4, "Undo skipped a rotated copy");
        for name in ["a", "b", "c", "d"] {
            hics_fm_test_fs::assert_absent!(dst.join(name), "Undo left a copy behind");
            assert_eq!(fs::read(root.path().join(name))?, name.as_bytes(), "source changed");
        }
        assert!(reopened.undo_copy_batch(group, context()).await.is_err(), "Undo ran twice");
        Ok(())
    }

    #[tokio::test]
    async fn copy_batch_undo_deletes_only_observed_targets() -> TestResult {
        let root = tempfile::tempdir()?;
        let created = root.path().join("created");
        let source = root.path().join("source");

        fs::write(&source, b"original source")?;
        let backend = Arc::new(LocalBackend);
        let target_uri = uri(&created)?;
        backend
            .copy_file(
                &uri(&source)?,
                &target_uri,
                hics_fm_vfs::CopyFileOptions::private_data(),
                context(),
            )
            .await?;
        assert_eq!(fs::read(&created)?, b"original source");
        let identity = backend
            .stat(&target_uri, Follow::NoFollow, StatSync::Refresh, context())
            .await?
            .local_identity
            .ok_or("copy batch target identity unavailable")?;
        let engine = OperationEngine::open(
            root.path().join("state/journal.jsonl"),
            backend,
            Limits::default(),
        )
        .await?;
        let op = engine
            .remember_copy_batch(
                vec![CopyBatchEntry { target: target_uri.to_string(), identity: identity.into() }],
                context(),
            )
            .await?;
        assert!(
            engine.latest_copy_batch().await?.is_some(),
            "a completed copy batch must expose one undo record"
        );
        assert!(engine.drain(std::time::Duration::from_secs(2)).await, "journal did not drain");
        drop(engine);
        let engine = OperationEngine::open(
            root.path().join("state/journal.jsonl"),
            Arc::new(LocalBackend),
            Limits::default(),
        )
        .await?;
        assert_eq!(engine.latest_copy_batch().await?.ok_or("lost undo after restart")?.0, op);
        let stopped = context();
        stopped.cancellation.cancel();
        assert!(engine.undo_copy_batch(op, stopped).await.is_err(), "cancelled undo succeeded");
        assert_eq!(fs::read(&created)?, b"original source", "cancelled undo removed target");
        assert_eq!(engine.latest_copy_batch().await?.ok_or("cancelled undo lost receipt")?.0, op);
        let receipts = engine.undo_copy_batch(op, context()).await?;
        assert_eq!(receipts.len(), 1, "one target must be removed per recorded entry");
        hics_fm_test_fs::assert_absent!(&created, "copy batch undo must delete the created target");
        assert_eq!(fs::read(source)?, b"original source");
        assert!(engine.undo_copy_batch(op, context()).await.is_err(), "replayed undo succeeded");
        assert!(
            engine.latest_copy_batch().await?.is_none(),
            "copy batch undo must not be offered twice"
        );
        Ok(())
    }
    async fn undo_tree(scenario: &str) -> TestResult {
        let root = tempfile::tempdir()?;
        let dir = root.path().join("created");
        let nested = dir.join("sub");
        let leaf = nested.join("leaf");
        let outside = root.path().join("outside");
        let link = dir.join("link");
        fs::create_dir_all(&nested)?;
        fs::write(&leaf, b"copy")?;
        fs::write(&outside, b"external")?;
        std::os::unix::fs::symlink(&outside, &link)?;
        let backend = Arc::new(LocalBackend);
        let mut entries = Vec::new();
        for path in [&dir, &nested, &leaf, &link] {
            let target = uri(path)?;
            let id = backend
                .stat(&target, Follow::NoFollow, StatSync::Refresh, context())
                .await?
                .local_identity
                .ok_or("identity")?;
            entries.push(CopyBatchEntry { target: target.to_string(), identity: id.into() });
        }
        let engine =
            OperationEngine::open(root.path().join("state/undo.jsonl"), backend, Limits::default())
                .await?;
        let op = engine.remember_copy_batch(entries, context()).await?;
        if scenario == "replacement" {
            fs::rename(&link, root.path().join("old-link"))?;
            fs::write(&link, b"replacement")?;
        } else if scenario == "arrival" {
            fs::write(nested.join("new"), b"foreign")?;
        }
        let result = engine.undo_copy_batch(op, context()).await;
        match scenario {
            "replacement" => {
                assert!(result.is_err(), "a replaced link must block the whole preflight");
                assert_eq!(fs::read(&link)?, b"replacement", "replacement must survive");
                assert_eq!(fs::read(&leaf)?, b"copy", "preflight must run before deletion");
            },
            "arrival" => {
                assert!(result.is_err(), "a nonempty directory cannot be removed");
                assert_eq!(
                    fs::read(nested.join("new"))?,
                    b"foreign",
                    "unrecorded descendants must survive"
                );
            },
            _ => {
                assert_eq!(result?.len(), 4, "remove two directories, one file and a link");
                hics_fm_test_fs::assert_absent!(&dir, "created tree must be gone");
            },
        }
        assert_eq!(fs::read(outside)?, b"external", "must never follow the link");
        Ok(())
    }
    #[tokio::test]
    async fn undo_created_tree_is_postorder() -> TestResult {
        undo_tree("normal").await
    }
    #[tokio::test]
    async fn undo_created_tree_refuses_replaced_link() -> TestResult {
        undo_tree("replacement").await
    }
    #[tokio::test]
    async fn undo_created_tree_preserves_unrecorded_arrivals() -> TestResult {
        undo_tree("arrival").await
    }
    mod large {
        use super::super::*;
        use hics_fm_backend_local::LocalBackend;
        use hics_fm_core::DirGeneration;
        use hics_fm_vfs::{Follow, StatSync, VfsBackend};
        use std::{fs, os::unix::ffi::OsStrExt, sync::Arc};

        #[tokio::test]
        async fn multipart_copy_undo_reopens_and_removes_only_created_files()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = tempfile::tempdir()?;
            let path = root.path().join("state/undo.jsonl");
            let ctx = || OpContext::new(DirGeneration(1));
            let backend = Arc::new(LocalBackend);
            let source = root.path().join("source");
            fs::write(&source, b"untouched")?;
            let mut entries = Vec::new();
            let folder = root.path().join("copies");
            fs::create_dir(&folder)?;
            for i in 0..512 {
                let file = folder.join(format!("copy-{i}"));
                fs::copy(&source, &file)?;
                let target = Uri::from_absolute_bytes(file.as_os_str().as_bytes())?;
                let id = backend
                    .stat(&target, Follow::NoFollow, StatSync::Refresh, ctx())
                    .await?
                    .local_identity
                    .ok_or("no identity")?;
                entries.push(CopyBatchEntry { target: target.to_string(), identity: id.into() });
            }
            let engine =
                OperationEngine::open(path.clone(), backend.clone(), Limits::default()).await?;
            let op = engine.remember_copy_batch(entries.clone(), ctx()).await?;
            drop(engine);
            let raw = fs::read(&path)?;
            let mut lines = raw.split_inclusive(|b| *b == b'\n');
            let first = lines.next().ok_or("no first part")?;
            let second = lines.next().ok_or("no second part")?;
            assert!(
                first.len() <= 65536 && second.len() <= 65536,
                "Undo parts must fit the record limit"
            );
            fs::write(&path, first)?;
            let interrupted =
                OperationEngine::open(path.clone(), backend.clone(), Limits::default()).await?;
            assert!(
                interrupted.latest_copy_batch().await?.is_none(),
                "prefix must never authorize partial deletion"
            );
            drop(interrupted);
            fs::write(&path, second)?;
            assert!(
                OperationEngine::open(path.clone(), backend.clone(), Limits::default())
                    .await
                    .is_err(),
                "noninitial part cannot start a group"
            );
            fs::write(&path, &raw)?;
            let reopened = OperationEngine::open(path, backend, Limits::default()).await?;
            assert_eq!(
                reopened.latest_copy_batch().await?,
                Some((op, entries)),
                "all identities must survive restart"
            );
            let receipts = reopened.undo_copy_batch(op, ctx()).await?;
            assert_eq!(receipts.len(), 512, "one receipt per created file");
            assert!(fs::read_dir(&folder)?.next().is_none(), "every created file must be removed");
            assert_eq!(fs::read(source)?, b"untouched", "source data must survive Undo");
            Ok(())
        }
    }
}
