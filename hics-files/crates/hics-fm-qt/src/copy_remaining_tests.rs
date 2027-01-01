use super::*;

#[tokio::test]
async fn shortage_tail_preserves_captured_identity_and_excludes_consumed_slots()
-> Result<(), Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    let mut urls = Vec::new();
    for name in ["published", "skipped", "still here #1", "last"] {
        let path = dir.path().join(name);
        std::fs::write(&path, name)?;
        urls.push(uri(&path)?);
    }
    let mut items = capture_sources(urls).await;
    let wire = copy_sources::encode(&items)?;
    let mut report = Report {
        phase: 6,
        space_warning_kind: "short".into(),
        total: items.len(),
        ..Report::default()
    };
    let tail = controller::remaining_selection;
    assert_eq!(tail(&report, &wire).as_ref(), Some(&wire), "initial shortage keeps all roots");
    report.processed = 2;
    report.copied = 1;
    report.skipped = 1;
    report.failed = 1;
    let rest = tail(&report, &wire).ok_or("missing remaining selection")?;
    assert_eq!(
        copy_sources::decode(&rest)?,
        items[2..],
        "only untouched roots with original identities"
    );
    items[2].expected = None;
    assert!(tail(&report, &copy_sources::encode(&items)?).is_none(), "no unguarded retry");
    assert!(tail(&report, &rest).is_none(), "reject mismatched source count");
    report.phase = 5;
    assert!(tail(&report, &wire).is_none(), "failure is not a clean pre-mutation stop");
    Ok(())
}

#[tokio::test]
async fn shortage_tail_after_publication_starts_fresh_safe_batch() -> Result<(), Box<dyn Error>> {
    struct Shrinking(std::sync::atomic::AtomicUsize);
    impl VfsBackend for Shrinking {
        fn filesystem_space(
            &self,
            _: &Uri,
            _: OpContext,
        ) -> Pin<
            Box<
                dyn std::future::Future<Output = Result<hics_fm_vfs::FilesystemSpace, VfsError>>
                    + Send
                    + Sync,
            >,
        > {
            let n = self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Box::pin(async move {
                Ok(hics_fm_vfs::FilesystemSpace {
                    available_bytes: if n < 2 { 1 << 30 } else { 0 },
                    total_bytes: 1 << 30,
                    allocation_unit: 4096,
                    read_only: false,
                    max_name_bytes: Some(255),
                })
            })
        }
        fn stat(
            &self,
            uri: &Uri,
            follow: Follow,
            sync: StatSync,
            context: OpContext,
        ) -> Pin<
            Box<
                dyn std::future::Future<Output = Result<hics_fm_vfs::StatxLike, VfsError>>
                    + Send
                    + Sync,
            >,
        > {
            LocalBackend.stat(uri, follow, sync, context)
        }
        fn list(
            &self,
            uri: &Uri,
            options: hics_fm_vfs::ListOptions,
            context: OpContext,
        ) -> Result<hics_fm_vfs::DirStream, VfsError> {
            LocalBackend.list(uri, options, context)
        }
    }

    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let first = root.join("first");
    let last = root.join("last");
    let old = root.join("old");
    let new = root.join("new");
    std::fs::create_dir(&old)?;
    std::fs::create_dir(&new)?;
    std::fs::write(&first, vec![42u8; 1024 * 1024 + 1])?;
    std::fs::write(&last, b"remaining")?;
    let engine = engine(root).await?;
    let items = capture_sources(vec![uri(&first)?, uri(&last)?]).await;
    let wire = copy_sources::encode(&items)?;
    let report = run_batch(
        &engine,
        &Shrinking(Default::default()),
        items,
        uri(&old)?,
        OpContext::new(DirGeneration(1)),
        BatchOptions::default(),
        &mut |_| {},
    )
    .await;
    assert_eq!(
        (report.phase, report.processed, report.copied),
        (6, 1, 1),
        "stop before second publication: {}",
        report.error
    );
    let tail = controller::remaining_selection(&report, &wire).ok_or("no continuation")?;
    let result = run_batch(
        &engine,
        &LocalBackend,
        copy_sources::decode(&tail)?,
        uri(&new)?,
        OpContext::new(DirGeneration(2)),
        BatchOptions::default(),
        &mut |_| {},
    )
    .await;
    assert_eq!((result.copied, result.direct_copies), (1, 0), "safe copy of remaining file");
    assert_eq!(std::fs::read(old.join("first"))?, std::fs::read(first)?, "first retained");
    assert_eq!(std::fs::read(new.join("last"))?, std::fs::read(last)?, "second retained");
    hics_fm_test_fs::assert_absent!(new.join("first"), "must not replay a published root");
    hics_fm_test_fs::assert_absent!(old.join("last"), "must stop before next root");
    Ok(())
}
