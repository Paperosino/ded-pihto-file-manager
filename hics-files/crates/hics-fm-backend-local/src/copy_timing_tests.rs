//! copy timing tests module (tests).
use super::*;
use std::path::Path;
use std::time::{Duration, Instant};
type TestResult = Result<(), Box<dyn std::error::Error>>;
fn roomy() -> hics_fm_core::ModeDecision {
    hics_fm_core::choose_mode(0, Some(u128::MAX / 2), 1 << 40)
}
fn uri(path: &Path) -> Result<Uri, hics_fm_core::UriError> {
    use std::os::unix::ffi::OsStrExt;
    Uri::from_absolute_bytes(path.as_os_str().as_bytes())
}
fn context() -> OpContext {
    OpContext::new(hics_fm_core::DirGeneration(1))
}
fn options() -> CopyFileOptions {
    let mut options = CopyFileOptions::private_data();
    options.reflink = false;
    options
}
#[test]
fn rename_of_pinned_source_continues_operation() -> TestResult {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let moved = root.path().join("moved");
    let target = root.path().join("target");
    std::fs::write(&source, b"original")?;
    let mut changed = Ok(());
    let result =
        copy_inner(&uri(&source)?, &uri(&target)?, options(), roomy(), &context(), |point| {
            if matches!(point, Checkpoint::SourcePinned) {
                changed = std::fs::rename(&source, &moved);
            }
        });
    changed?;
    result?;
    assert_eq!(std::fs::read(&target)?, b"original");
    assert_eq!(std::fs::read(&moved)?, b"original");
    hics_fm_test_fs::assert_absent!(source, "renamed source must not remain under its old name");
    Ok(())
}

#[test]
fn cancellation_is_acknowledged_within_one_second_at_every_copy_checkpoint() -> TestResult {
    let stages = [
        Checkpoint::SourcePinned,
        Checkpoint::SourceOpened,
        Checkpoint::StageOpened,
        Checkpoint::CloneAttempted,
        Checkpoint::Chunk(CopyMethod::Buffered),
        Checkpoint::DataComplete,
        Checkpoint::OwnerResolved,
        Checkpoint::MetadataApplied,
        Checkpoint::ModeApplied,
        Checkpoint::PrivilegeBitsApplied,
        Checkpoint::TimesApplied,
        Checkpoint::Synced,
        Checkpoint::BeforePublish,
        Checkpoint::SourceRevalidated,
        Checkpoint::Published,
    ];
    for stage in stages {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        std::fs::write(&source, b"timed cancellation data")?;
        if stage == Checkpoint::PrivilegeBitsApplied {
            std::fs::set_permissions(
                &source,
                std::os::unix::fs::PermissionsExt::from_mode(0o4755),
            )?;
        }
        let context = context();
        let cancellation = context.cancellation.clone();
        let mut test_options = options();
        test_options.preserve_mode = true;
        test_options.preserve_times = true;
        test_options.reflink = stage == Checkpoint::CloneAttempted;
        test_options.strict_durability = true;
        // Measure from the cancellation request, excluding transfer and
        // earlier syncs. A missing checkpoint must fail even after publication.
        let mut requested = None;
        let result =
            copy_inner(&uri(&source)?, &uri(&target)?, test_options, roomy(), &context, |point| {
                if point == stage {
                    requested.get_or_insert_with(Instant::now);
                    cancellation.cancel();
                }
            });
        let elapsed =
            requested.ok_or_else(|| format!("checkpoint {stage:?} not reached"))?.elapsed();
        assert!(
            elapsed < Duration::from_secs(1),
            "cancellation at {stage:?} exceeded one second: {elapsed:?}, result={result:?}"
        );
        if stage == Checkpoint::Published {
            result?;
            assert_eq!(std::fs::read(&target)?, b"timed cancellation data");
        } else {
            assert!(
                matches!(result, Err(VfsError::Cancelled)),
                "cancellation at {stage:?} must return Cancelled, got {result:?}"
            );
            hics_fm_test_fs::assert_absent!(target, "a cancelled copy must not publish its target");
        }
        assert_eq!(std::fs::read(&source)?, b"timed cancellation data");
    }
    Ok(())
}
#[tokio::test(start_paused = true)]
async fn blocking_pause_cancellation_acknowledges_within_one_second() -> TestResult {
    use hics_fm_vfs::{CopyPause, PauseStatus};
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::write(&source, b"blocked cancellation data")?;
    let pause = Arc::new(CopyPause::default());
    let mut states = pause.subscribe();
    let mut context = context();
    context.copy_pause = Some(pause.clone());
    let cancellation = context.cancellation.clone();
    let from = uri(&source)?;
    let to = uri(&target)?;
    let worker = tokio::task::spawn_blocking(move || {
        copy_inner(&from, &to, options(), roomy(), &context, |point| {
            if point == Checkpoint::BeforePublish {
                if let Some(pause) = &context.copy_pause {
                    pause.request(true);
                }
            }
        })
    });
    {
        let _state = tokio::time::timeout(
            Duration::from_secs(3),
            states.wait_for(|state| state.status() == PauseStatus::Paused),
        )
        .await??;
    }
    let started = Instant::now();
    cancellation.cancel();
    let result = tokio::time::timeout(Duration::from_secs(1), worker).await??;
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_secs(1),
        "blocked pause cancellation exceeded one second: {elapsed:?}"
    );
    assert!(
        matches!(result, Err(VfsError::Cancelled)),
        "blocked pause cancellation must return Cancelled, got {result:?}"
    );
    hics_fm_test_fs::assert_absent!(target, "a cancelled blocked copy must not publish");
    Ok(())
}
