//! retirement coverage tests module (tests).
use super::*;
use crate::{Limits, OperationEngine, TreeLimits, plan_tree_ref};
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::DirGeneration;
use hics_fm_vfs::{CopyFileOptions, Follow, OpContext, StatSync, VfsBackend};
use std::{fs, sync::Arc};
type TestResult = Result<(), Box<dyn std::error::Error>>;
fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}
fn uri(path: &std::path::Path) -> Result<Uri, Box<dyn std::error::Error>> {
    use std::os::unix::ffi::OsStrExt;
    Ok(Uri::from_absolute_bytes(path.as_os_str().as_bytes())?)
}
#[tokio::test]
async fn real_copy_receipts_cover_plan_but_count_equal_forged_receipts_do_not() -> TestResult {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let target = root.path().join("target");
    fs::create_dir(&source)?;
    fs::write(source.join("file"), b"data")?;
    fs::hard_link(source.join("file"), source.join("hard"))?;
    let backend = Arc::new(LocalBackend);
    let source_uri = uri(&source)?;
    let target_uri = uri(&target)?;
    let expected = backend
        .stat(&source_uri, Follow::NoFollow, StatSync::Refresh, context())
        .await?
        .local_identity
        .ok_or("source identity")?;
    let expected_parent = backend
        .stat(&uri(root.path())?, Follow::NoFollow, StatSync::Refresh, context())
        .await?
        .local_identity
        .ok_or("parent identity")?;
    let plan =
        plan_tree_ref(backend.as_ref(), source_uri, expected, TreeLimits::default(), context())
            .await?;
    let engine =
        OperationEngine::open(root.path().join("state/journal.jsonl"), backend, Limits::default())
            .await?;
    let receipts = engine
        .copy_tree(
            &plan,
            target_uri.clone(),
            expected_parent,
            CopyFileOptions::private_data(),
            context(),
        )
        .await?;
    let coverage = retirement_coverage(&plan, &receipts, &target_uri)?;
    assert_eq!(coverage.len(), plan.entries.len());
    let mut changed = receipts.clone();
    changed[1].op = changed[0].op;
    assert!(
        retirement_coverage(&plan, &changed, &target_uri).is_err(),
        "duplicate op IDs are not coverage"
    );
    let mut changed = receipts.clone();
    changed[1].target = uri(&root.path().join("wrong-target"))?;
    assert!(
        retirement_coverage(&plan, &changed, &target_uri).is_err(),
        "wrong target is not coverage"
    );
    let mut changed = receipts.clone();
    changed[1].observed.inode += 1;
    assert!(
        retirement_coverage(&plan, &changed, &target_uri).is_err(),
        "changed publication identity is not coverage"
    );
    let mut changed = receipts.clone();
    changed.swap(0, 1);
    assert!(
        retirement_coverage(&plan, &changed, &target_uri).is_err(),
        "reordered receipts are not coverage"
    );
    let mut changed = receipts.clone();
    changed.pop();
    assert!(
        retirement_coverage(&plan, &changed, &target_uri).is_err(),
        "missing finalization is not coverage"
    );
    let mut changed = receipts.clone();
    let file = changed
        .iter_mut()
        .find_map(|receipt| receipt.copied.as_mut())
        .ok_or("copied receipt missing")?;
    file.logical_bytes += 1;
    assert!(
        retirement_coverage(&plan, &changed, &target_uri).is_err(),
        "wrong logical length is not coverage"
    );
    assert_eq!(fs::read(source.join("file"))?, b"data");
    Ok(())
}
