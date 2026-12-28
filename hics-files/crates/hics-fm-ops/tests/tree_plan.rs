//! Real and fault-injected contracts for recursive source preparation.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, EntryId, EntryName, Uri};
use hics_fm_ops::{TreeLimits, TreeStep, plan_tree};
use hics_fm_vfs::{
    CopyPause, DirEntry, DirStream, DirectoryBatch, EntryKind, Follow, ListOptions, OpContext,
    StatSync, StatxLike, VfsBackend, VfsError,
};
use std::{
    future::Future,
    os::unix::{ffi::OsStrExt, fs::symlink, net::UnixListener},
    path::Path,
    pin::Pin,
    sync::Arc,
};
#[derive(Clone, Copy)]
enum Fault {
    Cycle,
    Duplicate,
    Identity,
    Generation,
    Eof,
    Error,
    Device(i32),
}
struct Broken {
    root: StatxLike,
    fault: Fault,
    calls: std::sync::atomic::AtomicUsize,
}
impl VfsBackend for Broken {
    fn stat(
        &self,
        _: &Uri,
        _: Follow,
        _: StatSync,
        _: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<StatxLike, VfsError>> + Send + Sync>> {
        let root = self.root.clone();
        Box::pin(async move { Ok(root) })
    }
    fn list(
        &self,
        _: &Uri,
        options: ListOptions,
        context: OpContext,
    ) -> Result<DirStream, VfsError> {
        let call = self.calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if matches!(self.fault, Fault::Device(_)) && call > 0 {
            return Err(VfsError::Worker("unexpected retry".into()));
        }
        assert!(
            options.expected_directory.is_some() && options.include_hidden && options.stat_all,
            "planner omitted hidden rows or full stat"
        );
        let (sender, receiver) = tokio::sync::mpsc::channel(1);
        let mut entry = DirEntry::new(
            EntryId(1),
            EntryName::new(b"child".to_vec()).map_err(|e| VfsError::InvalidInput(e.to_string()))?,
            EntryKind::Directory,
        );
        entry.local_identity =
            if matches!(self.fault, Fault::Identity) { None } else { self.root.local_identity };
        let entries = if matches!(self.fault, Fault::Duplicate) {
            vec![entry.clone(), entry]
        } else {
            vec![entry]
        };
        let generation = if matches!(self.fault, Fault::Generation) {
            DirGeneration(999)
        } else {
            context.generation
        };
        let value = if let Fault::Device(errno) = self.fault {
            Err(VfsError::Io { source: std::io::Error::from_raw_os_error(errno), uri: None })
        } else if matches!(self.fault, Fault::Error) {
            Err(VfsError::Worker("fixture failure".into()))
        } else {
            Ok(DirectoryBatch::new(generation, entries, !matches!(self.fault, Fault::Eof)))
        };
        let worker = tokio::spawn(async move {
            let _ = sender.send(value).await;
        });
        Ok(DirStream::new(receiver, context.child(), worker))
    }
}
fn uri(path: &Path) -> Result<Uri, Box<dyn std::error::Error>> {
    Ok(Uri::from_absolute_bytes(path.as_os_str().as_bytes())?)
}
fn context() -> OpContext {
    OpContext::new(DirGeneration(123))
}
async fn metadata(source: &Uri) -> Result<StatxLike, VfsError> {
    LocalBackend.stat(source, Follow::NoFollow, StatSync::Refresh, context()).await
}

#[tokio::test]
async fn real_tree_orders_steps_preserves_raw_names_and_groups_hardlinks_without_following_links()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    std::fs::create_dir(&source)?;
    std::fs::create_dir_all(source.join("sub/empty"))?;
    std::fs::write(source.join("a"), b"abc")?;
    std::fs::hard_link(source.join("a"), source.join("b"))?;
    std::fs::write(source.join(".hidden"), b"hidden")?;
    std::fs::write(source.join(std::ffi::OsStr::from_bytes(b"raw-\xff\n")), b"raw")?;
    std::fs::write(source.join("sub/file"), b"data")?;
    symlink(".", source.join("loop-link"))?;
    symlink("../outside", source.join("outside-link"))?;
    std::fs::create_dir(root.path().join("outside"))?;
    std::fs::write(root.path().join("outside/secret"), b"do not scan")?;
    let _socket = UnixListener::bind(source.join("socket"))?;
    let source_uri = uri(&source)?;
    let expected = metadata(&source_uri).await?.local_identity.ok_or("identity")?;
    let plan =
        plan_tree(Arc::new(LocalBackend), source_uri, expected, TreeLimits::default(), context())
            .await?;
    let outside = uri(&root.path().join("outside"))?;
    let outside_id = metadata(&outside).await?.local_identity.ok_or("outside identity")?;
    plan.check_destination(&LocalBackend, &outside, outside_id, context()).await?;
    let nested = uri(&source.join("sub"))?;
    let nested_id = metadata(&nested).await?.local_identity.ok_or("nested identity")?;
    assert!(
        matches!(
            plan.check_destination(&LocalBackend, &nested, nested_id, context()).await,
            Err(VfsError::DestinationInsideSource { .. })
        ),
        "destination inside source not rejected"
    );
    assert_eq!(plan.logical_bytes, Some(19));
    assert_eq!(plan.entries.len(), 11);
    assert_eq!(plan.hardlink_groups.len(), 1);
    assert_eq!(plan.hardlink_groups[0].len(), 2);
    assert!(
        plan.entries.iter().any(|n| n.entry.name.as_bytes() == b"raw-\xff\n"),
        "tree plan dropped raw FF and newline"
    );
    assert!(
        !plan.entries.iter().any(|n| n.entry.name.as_bytes() == b"secret"),
        "traversal followed link to secret"
    );
    assert_eq!(plan.steps.first(), Some(&TreeStep::CreateDirectory(0)));
    assert_eq!(plan.steps.last(), Some(&TreeStep::FinalizeDirectory(0)));
    for (index, node) in plan.entries.iter().enumerate() {
        if node.entry.kind == EntryKind::Directory {
            assert!(node.directory_metadata.is_some(), "directory lacks final metadata step");
            let create = plan
                .steps
                .iter()
                .position(|s| *s == TreeStep::CreateDirectory(index))
                .ok_or("create")?;
            let finish = plan
                .steps
                .iter()
                .position(|s| *s == TreeStep::FinalizeDirectory(index))
                .ok_or("finish")?;
            for (child, entry) in
                plan.entries.iter().enumerate().filter(|(_, e)| e.parent == Some(index))
            {
                let action = if entry.entry.kind == EntryKind::Directory {
                    TreeStep::CreateDirectory(child)
                } else {
                    TreeStep::CopyEntry(child)
                };
                let at = plan.steps.iter().position(|s| *s == action).ok_or("action")?;
                assert!(
                    create < at && at < finish,
                    "expected create < data < finish, got {create}, {at}, {finish}"
                );
                if entry.entry.kind != EntryKind::Directory {
                    for (sibling, _) in plan.entries.iter().enumerate().filter(|(_, e)| {
                        e.parent == Some(index) && e.entry.kind == EntryKind::Directory
                    }) {
                        assert!(
                            at < plan
                                .steps
                                .iter()
                                .position(|s| *s == TreeStep::CreateDirectory(sibling))
                                .ok_or("sibling")?,
                            "hardlink sibling precedes its anchor at {at}"
                        );
                    }
                }
            }
        } else {
            assert!(
                plan.steps.contains(&TreeStep::CopyEntry(index)),
                "missing copy step at index {index}"
            );
        }
    }
    assert!(source.join("a").try_exists()?, "source a missing under {source:?}");
    hics_fm_test_fs::assert_absent!(root.path().join("state"));
    Ok(())
}
#[tokio::test]
async fn guarded_listing_rejects_replacement_and_leaf_symlink_before_any_rows()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    std::fs::create_dir(&source)?;
    let source_uri = uri(&source)?;
    let expected = metadata(&source_uri).await?.local_identity.ok_or("identity")?;
    std::fs::rename(&source, root.path().join("old"))?;
    std::fs::create_dir(&source)?;
    std::fs::write(source.join("different"), b"different")?;
    let mut options = ListOptions::default();
    options.expected_directory = Some(expected);
    let mut stream = LocalBackend.list(&source_uri, options.clone(), context())?;
    assert!(
        matches!(stream.next().await, Some(Err(VfsError::SourceChanged { .. }))),
        "stale listing did not report SourceChanged"
    );
    stream.close().await?;
    std::fs::remove_dir_all(&source)?;
    symlink("old", &source)?;
    let mut stream = LocalBackend.list(&source_uri, options, context())?;
    assert!(
        matches!(stream.next().await, Some(Err(_))),
        "substituted listing emitted rows instead of error"
    );
    stream.close().await?;
    let mut trailing = source_uri.local_bytes().to_vec();
    trailing.push(b'/');
    let trailing = Uri::from_absolute_bytes(&trailing)?;
    let mut guarded = ListOptions::default();
    guarded.expected_directory = Some(expected);
    let mut stream = LocalBackend.list(&trailing, guarded, context())?;
    assert!(matches!(stream.next().await, Some(Err(_))), "unsafe listing omitted initial error");
    stream.close().await?;
    let mut normal = LocalBackend.list(&source_uri, ListOptions::default(), context())?;
    assert!(
        normal.next().await.ok_or("batch")??.complete,
        "normal listing first batch lacks completion"
    );
    normal.close().await?;
    Ok(())
}
#[tokio::test]
async fn iterative_depth_budgets_pause_and_cancellation_return_no_partial_plan()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    std::fs::create_dir(&source)?;
    let mut path = source.clone();
    for _ in 0..200 {
        path.push("a");
        std::fs::create_dir(&path)?;
    }
    let source_uri = uri(&source)?;
    let expected = metadata(&source_uri).await?.local_identity.ok_or("identity")?;
    let plan = plan_tree(
        Arc::new(LocalBackend),
        source_uri.clone(),
        expected,
        TreeLimits::default(),
        context(),
    )
    .await?;
    assert_eq!(plan.entries.len(), 201);
    assert_eq!(plan.steps.len(), 402);
    for limits in [
        {
            let mut limits = TreeLimits::default();
            limits.entries = 1;
            limits
        },
        {
            let mut limits = TreeLimits::default();
            limits.depth = 10;
            limits
        },
        {
            let mut limits = TreeLimits::default();
            limits.uri_bytes = 1;
            limits
        },
    ] {
        assert!(
            plan_tree(Arc::new(LocalBackend), source_uri.clone(), expected, limits, context())
                .await
                .is_err(),
            "tree budget overrun yielded partial plan"
        );
    }
    let mut paused = context();
    let control = Arc::new(CopyPause::default());
    control.request(true);
    paused.copy_pause = Some(control.clone());
    let mut pending = Box::pin(plan_tree(
        Arc::new(LocalBackend),
        source_uri.clone(),
        expected,
        TreeLimits::default(),
        paused.clone(),
    ));
    std::future::poll_fn(|cx| {
        assert!(pending.as_mut().poll(cx).is_pending(), "paused planning returned before resume");
        std::task::Poll::Ready(())
    })
    .await;
    paused.cancellation.cancel();
    assert!(
        matches!(pending.await, Err(VfsError::Cancelled)),
        "planning cancellation did not wake with Cancelled"
    );
    let mut resumed = context();
    resumed.copy_pause = Some(control.clone());
    let mut pending = Box::pin(plan_tree(
        Arc::new(LocalBackend),
        source_uri,
        expected,
        TreeLimits::default(),
        resumed,
    ));
    std::future::poll_fn(|cx| {
        assert!(pending.as_mut().poll(cx).is_pending(), "paused tree plan completed prematurely");
        std::task::Poll::Ready(())
    })
    .await;
    control.request(false);
    assert_eq!(pending.await?.entries.len(), 201);
    assert_eq!(std::fs::read_dir(&path)?.count(), 0);
    assert_eq!(metadata(&uri(&source)?).await?.local_identity, Some(expected));
    Ok(())
}
#[tokio::test]
async fn cycles_duplicate_names_missing_id_stale_generation_and_missing_eof_fail_closed()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = uri(root.path())?;
    let metadata = metadata(&source).await?;
    let expected = metadata.local_identity.ok_or("identity")?;
    for fault in [
        Fault::Cycle,
        Fault::Duplicate,
        Fault::Identity,
        Fault::Generation,
        Fault::Eof,
        Fault::Error,
    ] {
        let backend = Arc::new(Broken { root: metadata.clone(), fault, calls: Default::default() });
        assert!(
            plan_tree(backend, source.clone(), expected, TreeLimits::default(), context())
                .await
                .is_err(),
            "invalid tree stream produced a plan"
        );
    }
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn local_listing_producer_acknowledges_pause_before_emitting_and_wakes_on_cancel()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    std::fs::write(root.path().join("file"), b"data")?;
    let source = uri(root.path())?;
    for cancel in [false, true] {
        let mut request = context();
        let pause = Arc::new(CopyPause::default());
        pause.request(true);
        request.copy_pause = Some(pause.clone());
        let mut observation = pause.subscribe();
        let mut stream = LocalBackend.list(&source, ListOptions::default(), request.clone())?;
        while observation.borrow_and_update().status() != hics_fm_vfs::PauseStatus::Paused {
            tokio::time::timeout(std::time::Duration::from_secs(5), observation.changed())
                .await??;
        }
        let mut next = Box::pin(stream.next());
        std::future::poll_fn(|cx| {
            assert!(next.as_mut().poll(cx).is_pending(), "paused producer emitted a batch");
            std::task::Poll::Ready(())
        })
        .await;
        if cancel {
            request.cancellation.cancel();
            assert!(
                matches!(next.await, Some(Err(VfsError::Cancelled))),
                "cancelled producer failed to wake with Cancelled"
            );
        } else {
            pause.request(false);
            let batch = next.await.ok_or("batch")??;
            assert!(batch.complete, "resumed listing batch lacks completion");
            assert_eq!(batch.entries.len(), 1);
        }
        tokio::time::timeout(std::time::Duration::from_secs(5), stream.close()).await??;
    }
    assert_eq!(std::fs::read(root.path().join("file"))?, b"data");
    assert_eq!(std::fs::read_dir(root.path())?.count(), 1);
    Ok(())
}

#[tokio::test]
async fn device_loss_aborts_tree_plan_on_first_failed_page()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let source = uri(dir.path())?;
    let root = metadata(&source).await?;
    let expected = root.local_identity.ok_or("directory identity")?;
    for errno in [libc::EIO, libc::ENODEV] {
        let backend = Arc::new(Broken {
            root: root.clone(),
            fault: Fault::Device(errno),
            calls: Default::default(),
        });
        let result =
            plan_tree(backend.clone(), source.clone(), expected, TreeLimits::default(), context())
                .await;
        assert_eq!(
            backend.calls.load(std::sync::atomic::Ordering::Relaxed),
            1,
            "retry after device error {errno}"
        );
        let observed = match result {
            Err(VfsError::Io { source, .. }) => source.raw_os_error(),
            Err(other) => return Err(format!("device errno {errno} replaced by {other:?}").into()),
            Ok(_) => return Err(format!("partial plan after errno {errno}").into()),
        };
        assert_eq!(observed, Some(errno), "original device error must survive");
    }
    Ok(())
}
