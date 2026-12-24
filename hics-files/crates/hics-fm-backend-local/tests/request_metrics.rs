//! End-to-end debug receipts for actual backend operations, not synthetic UI labels.
use hics_fm_backend_archive::ArchiveBackend;
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{
    CopyFileOptions, Follow, OpContext, RenameFlags, StatSync, VfsBackend, VfsError,
};
use std::{collections::BTreeSet, fs, path::Path, sync::Mutex, time::Instant};

fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}
fn uri(path: &Path) -> Result<Uri, hics_fm_core::UriError> {
    Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())
}

#[tokio::test]
async fn real_requests_report_one_terminal_outcome_without_paths()
-> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let root = tempfile::tempdir()?;
    let log = root.path().join("debug.log");
    tracing_subscriber::fmt()
        .without_time()
        .with_ansi(false)
        .with_max_level(tracing_subscriber::filter::LevelFilter::DEBUG)
        .with_writer(Mutex::new(fs::File::create(&log)?))
        .try_init()?;
    let source = root.path().join("private-receipt-source");
    let target = root.path().join("private-receipt-target");
    let renamed = root.path().join("private-receipt-renamed");
    fs::write(&source, b"receipt")?;
    let source_uri = uri(&source)?;
    let target_uri = uri(&target)?;
    let renamed_uri = uri(&renamed)?;
    LocalBackend.stat(&source_uri, Follow::NoFollow, StatSync::Refresh, context()).await?;
    assert!(
        matches!(
            LocalBackend.stat(&target_uri, Follow::NoFollow, StatSync::Refresh, context()).await,
            Err(VfsError::NotFound { .. })
        ),
        "missing target stat did not fail"
    );
    let cancelled = context();
    cancelled.cancellation.cancel();
    assert!(
        matches!(
            LocalBackend.stat(&source_uri, Follow::NoFollow, StatSync::Refresh, cancelled).await,
            Err(VfsError::Cancelled)
        ),
        "stat ignored cancellation"
    );
    let mut expired = context();
    expired.deadline = Some(Instant::now());
    assert!(
        matches!(
            LocalBackend.stat(&source_uri, Follow::NoFollow, StatSync::Refresh, expired).await,
            Err(VfsError::Timeout)
        ),
        "stat ignored elapsed deadline"
    );
    drop(LocalBackend.stat(&source_uri, Follow::NoFollow, StatSync::Refresh, context()));
    drop(LocalBackend.open_read(&source_uri, context()).await?);
    assert!(LocalBackend.open_read(&target_uri, context()).await.is_err(), "missing read accepted");
    LocalBackend.filesystem_space(&uri(root.path())?, context()).await?;
    LocalBackend
        .copy_file(&source_uri, &target_uri, CopyFileOptions::private_data(), context())
        .await?;
    LocalBackend.rename(&target_uri, &renamed_uri, RenameFlags::NoReplace, context()).await?;
    assert!(
        LocalBackend
            .rename(&renamed_uri, &source_uri, RenameFlags::NoReplace, context())
            .await
            .is_err(),
        "rename overwrote old source"
    );
    assert_eq!(fs::read(&source)?, b"receipt", "source changed");
    assert_eq!(fs::read(&renamed)?, b"receipt", "copy or rename lost data");
    hics_fm_test_fs::assert_absent!(&target, "old target remained after rename");

    let archive_path = root.path().join("private-receipt-empty.tar");
    fs::write(&archive_path, [0u8; 1024])?;
    let archive_root = Uri::parse(&format!("archive://{}!/", archive_path.display()))?;
    let archive_missing = Uri::parse(&format!("archive://{}!/missing", archive_path.display()))?;
    let backend = ArchiveBackend::default();
    backend.stat(&archive_root, Follow::NoFollow, StatSync::Refresh, context()).await?;
    assert!(
        backend.open_read(&archive_missing, context()).await.is_err(),
        "missing archive read accepted"
    );
    assert!(
        backend.open_stream_source(&archive_missing, context()).await.is_err(),
        "missing archive stream accepted"
    );

    // Distinguish a synthetic post-publication error from an ordinary refusal.
    // This does not claim that a real fsync failure was injected here.
    let after_publication = hics_fm_vfs::telemetry::ListingScheme::File
        .measure_request(
            hics_fm_vfs::telemetry::RequestOperation::CopyFile,
            Box::pin(async {
                Err::<(), _>(VfsError::Published {
                    uri: renamed_uri,
                    source: std::io::Error::other("synthetic receipt error"),
                })
            }),
        )
        .await;
    assert!(matches!(after_publication, Err(VfsError::Published { .. })), "published status lost");
    let mut listing =
        LocalBackend.list(&uri(root.path())?, hics_fm_vfs::ListOptions::default(), context())?;
    assert!(
        listing.next().await.ok_or("missing listing result")??.complete,
        "small fixture did not produce terminal listing"
    );
    drop(listing);

    let all = fs::read_to_string(&log)?;
    let rows: Vec<_> = all.lines().filter(|line| line.contains("operation=")).collect();
    let expected = [
        ("file", "stat", "ok"),
        ("file", "stat", "error"),
        ("file", "stat", "cancelled"),
        ("file", "stat", "timeout"),
        ("file", "stat", "unobserved"),
        ("file", "open_read", "ok"),
        ("file", "open_read", "error"),
        ("file", "filesystem_space", "ok"),
        ("file", "copy_file", "ok"),
        ("file", "rename", "ok"),
        ("file", "rename", "error"),
        ("archive", "stat", "ok"),
        ("archive", "open_read", "error"),
        ("archive", "open_stream_source", "error"),
        ("file", "copy_file", "published"),
        ("file", "list", "ok"),
    ];
    // copy/admission.rs checks space through space_mode::decide_for, which
    // invokes the same public VFS capacity request as the explicit query.
    assert_eq!(
        rows.len(),
        expected.len() + 1,
        "duplicate or missing terminal event; synthetic fixture receipts: {rows:?}"
    );
    for (scheme, op, result) in expected {
        let fields = [
            format!("scheme=\"{scheme}\""),
            format!("operation=\"{op}\""),
            format!("result=\"{result}\""),
        ];
        assert_eq!(
            rows.iter().filter(|row| fields.iter().all(|field| row.contains(field))).count(),
            if op == "filesystem_space" { 2 } else { 1 },
            "missing or duplicate {scheme}/{op}/{result}"
        );
    }
    let preflight = rows
        .iter()
        .rposition(|row| row.contains("operation=\"filesystem_space\""))
        .ok_or("copy preflight receipt missing")?;
    let copied = rows
        .iter()
        .position(|row| row.contains("operation=\"copy_file\"") && row.contains("result=\"ok\""))
        .ok_or("copy receipt missing")?;
    assert!(preflight < copied, "copy was reported before its capacity preflight");
    let mut ids = BTreeSet::new();
    for row in rows {
        assert!(!row.contains("private-receipt"), "file path leaked to structured receipt");
        let field = |key| row.split_whitespace().find_map(|part| part.strip_prefix(key));
        let id = field("op_id=").ok_or("missing id")?.parse::<u64>()?;
        let duration = field("duration=").ok_or("missing duration")?.parse::<f64>()?;
        assert!(ids.insert(id), "duplicate op id {id}");
        assert!(duration.is_finite() && duration >= 0.0, "invalid duration {duration}");
    }
    Ok(())
}
