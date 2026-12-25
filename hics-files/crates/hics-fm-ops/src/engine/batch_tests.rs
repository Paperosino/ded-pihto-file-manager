//! batch tests module (tests).
use super::*;
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{Follow, OpContext, StatSync, VfsBackend};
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
async fn batch_redo_reapplies_undo_and_refuses_a_second_redo() -> TestResult {
    let root = tempfile::tempdir()?;
    let first = root.path().join("first");
    let second = root.path().join("second");
    fs::write(&first, b"batch redo bytes")?;
    let backend = Arc::new(LocalBackend);
    let source = uri(&first)?;
    let target = uri(&second)?;
    let expected_source = backend
        .stat(&source, Follow::NoFollow, StatSync::Refresh, context())
        .await?
        .local_identity
        .ok_or("source identity unavailable")?;
    let expected_parent = backend
        .stat(&uri(root.path())?, Follow::NoFollow, StatSync::Refresh, context())
        .await?
        .local_identity
        .ok_or("parent identity unavailable")?;
    let engine =
        OperationEngine::open(root.path().join("state/journal.jsonl"), backend, Limits::default())
            .await?;
    let entry = BatchRenameEntry { source, target, expected_source, expected_parent };
    let original = engine.rename_batch(vec![entry], context()).await?;
    assert!(second.exists(), "forward batch rename must create the target");
    let undo = engine.undo_batch(original.op, context()).await?;
    assert!(first.exists(), "undo must restore the original name");
    hics_fm_test_fs::assert_absent!(&second, "undo must remove the target name");
    assert!(
        engine.latest_redo().await?.is_some(),
        "a committed undo group must be offered for redo"
    );
    let redo = engine.redo_batch(undo.op, context()).await?;
    assert_eq!(
        fs::read(&second)?,
        b"batch redo bytes",
        "redo must restore exact bytes at the target (op={})",
        redo.op
    );
    hics_fm_test_fs::assert_absent!(&first, "redo must remove the original name");
    assert!(engine.latest_redo().await?.is_none(), "a second redo must not be offered");
    Ok(())
}
