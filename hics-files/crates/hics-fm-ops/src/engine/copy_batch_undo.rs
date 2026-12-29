//! One durable Undo record for a completed local copy batch.
use super::*;
use crate::journal::CopyBatchEntry;
use std::collections::HashSet;

impl OperationEngine {
    /// # Errors: returns an error when the operation fails.
    /// Persist the single copy-batch Undo record after a successful batch.
    pub async fn remember_copy_batch(
        &self,
        entries: Vec<CopyBatchEntry>,
        context: OpContext,
    ) -> Result<OpId, OperationError> {
        context.check()?;
        if entries.is_empty() || entries.len() > 10_000 {
            return Err(invalid("copy batch requires 1..10000 entries"));
        }
        let mut targets = HashSet::with_capacity(entries.len());
        for entry in &entries {
            context.check()?;
            Uri::parse(&entry.target).map_err(|e| invalid(&e.to_string()))?;
            if !targets.insert(&entry.target) {
                return Err(invalid("duplicate copy batch target"));
            }
        }
        drop(targets);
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
        self.journal(|journal| Ok(journal.last_copy_batch()?)).await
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
        let mut plan = Vec::with_capacity(entries.len());
        for entry in entries {
            context.check()?;
            let source = Uri::parse(&entry.target).map_err(|e| invalid(&e.to_string()))?;
            let expected = entry.identity.local();
            let stat = self
                .0
                .backend
                .stat(&source, Follow::NoFollow, StatSync::Refresh, context.child())
                .await?;
            if !stat.local_identity.is_some_and(|actual| expected.matches_observation(actual)) {
                return Err(VfsError::SourceChanged { uri: source }.into());
            }
            let depth = source.local_bytes().iter().filter(|b| **b == b'/').count();
            let mutation = if stat.kind == EntryKind::Directory {
                Mutation::RemoveEmptyDirectory { source, expected }
            } else {
                Mutation::DeletePermanent { source, expected }
            };
            plan.push((std::cmp::Reverse(depth), mutation));
        }
        plan.sort_by_key(|(depth, _)| *depth);
        let mut receipts = Vec::with_capacity(plan.len());
        for (_, mutation) in plan {
            context.check()?;
            let receipt = self.execute(mutation, context.child()).await?;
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
    async fn paired_window_rotation_restores_group_undo_after_restart() -> TestResult {
        use std::os::unix::fs::MetadataExt;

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
            let mut ctx = context();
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
        let group = engine.remember_copy_batch(entries.clone(), context()).await?;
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
