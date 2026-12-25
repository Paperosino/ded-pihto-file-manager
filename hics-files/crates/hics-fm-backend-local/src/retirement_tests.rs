//! retirement tests module (tests).
use super::*;
use hics_fm_core::DirGeneration;
use std::{
    fs,
    os::unix::{
        ffi::OsStrExt,
        fs::{OpenOptionsExt, symlink},
    },
    path::{Path, PathBuf},
};
type TestResult = Result<(), Box<dyn std::error::Error>>;
fn uri(path: &Path) -> Result<Uri, Box<dyn std::error::Error>> {
    Ok(Uri::from_absolute_bytes(path.as_os_str().as_bytes())?)
}
fn observed(path: &Path) -> Result<LocalIdentity, Box<dyn std::error::Error>> {
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
        .open(path)?;
    stat(&file)?.local_identity.ok_or_else(|| "missing fixture identity".into())
}
struct Fixture {
    _root: tempfile::TempDir,
    source: PathBuf,
    target: PathBuf,
    nodes: Vec<RetirementNode>,
}
impl Fixture {
    fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("destination");
        fs::create_dir(&source)?;
        fs::create_dir(&target)?;
        fs::write(source.join("file"), b"verified bytes")?;
        fs::write(target.join("file"), b"verified bytes")?;
        let nodes = vec![
            RetirementNode {
                relative: vec![],
                kind: EntryKind::Directory,
                source: observed(&source)?,
                target: observed(&target)?,
            },
            RetirementNode {
                relative: b"file".to_vec(),
                kind: EntryKind::File,
                source: observed(&source.join("file"))?,
                target: observed(&target.join("file"))?,
            },
        ];
        Ok(Self { _root: root, source, target, nodes })
    }
    async fn prepare(&self) -> Result<PreparedRetirement, VfsError> {
        crate::LocalBackend
            .prepare_retirement(
                uri(&self.source).map_err(|e| invalid(e.to_string()))?,
                uri(&self.target).map_err(|e| invalid(e.to_string()))?,
                self.nodes.clone(),
                context(),
            )
            .await
    }
}
fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}
#[tokio::test]
async fn verified_claim_keeps_every_source_byte_and_reports_retained_not_deleted() -> TestResult {
    let f = Fixture::new()?;
    let result =
        claim(f.prepare().await?, b".hics-retained-test".to_vec(), &context(), |_| Ok(()))?;
    assert_eq!(result.disposition, RetirementDisposition::RetainedVerified);
    hics_fm_test_fs::assert_absent!(f.source);
    let retained = f._root.path().join(".hics-retained-test/payload");
    assert_eq!(fs::read(retained.join("file"))?, b"verified bytes");
    assert_eq!(fs::read(f.target.join("file"))?, b"verified bytes");
    assert!(
        result
            .payload
            .as_ref()
            .ok_or("confirmed payload missing")?
            .as_str()
            .ends_with("/.hics-retained-test/payload"),
        "retained payload URI missing private claim path"
    );
    Ok(())
}
#[tokio::test]
async fn before_claim_root_swap_restores_foreign_directory_without_deleting_anything() -> TestResult
{
    let f = Fixture::new()?;
    let saved = f._root.path().join("selected-saved");
    let result = claim(f.prepare().await?, b".hics-retained-test".to_vec(), &context(), |stage| {
        if matches!(stage, ClaimStage::BeforeRename) {
            fs::rename(&f.source, &saved)?;
            fs::create_dir(&f.source)?;
            fs::write(f.source.join("foreign"), b"must survive")?;
        }
        Ok(())
    })?;
    assert_eq!(result.disposition, RetirementDisposition::RestoredChanged);
    assert_eq!(fs::read(f.source.join("foreign"))?, b"must survive");
    assert_eq!(fs::read(saved.join("file"))?, b"verified bytes");
    hics_fm_test_fs::assert_absent!(f._root.path().join(".hics-retained-test/payload"));
    Ok(())
}
#[tokio::test]
async fn occupied_original_name_never_gets_overwritten_during_recovery() -> TestResult {
    let f = Fixture::new()?;
    let saved = f._root.path().join("selected-saved");
    let result = claim(f.prepare().await?, b".hics-retained-test".to_vec(), &context(), |stage| {
        match stage {
            ClaimStage::BeforeRename => {
                fs::rename(&f.source, &saved)?;
                fs::create_dir(&f.source)?;
                fs::write(f.source.join("foreign"), b"claimed foreign")?;
            },
            ClaimStage::AfterRename => {
                fs::create_dir(&f.source)?;
                fs::write(f.source.join("new"), b"never overwrite")?;
            },
        }
        Ok(())
    })?;
    assert_eq!(result.disposition, RetirementDisposition::RetainedChanged);
    assert_eq!(fs::read(f.source.join("new"))?, b"never overwrite");
    assert_eq!(fs::read(saved.join("file"))?, b"verified bytes");
    assert_eq!(
        fs::read(f._root.path().join(".hics-retained-test/payload/foreign"))?,
        b"claimed foreign"
    );
    Ok(())
}
#[tokio::test]
async fn newly_added_unplanned_data_survives_claim_and_safe_restoration() -> TestResult {
    let f = Fixture::new()?;
    let result = claim(f.prepare().await?, b".hics-retained-test".to_vec(), &context(), |stage| {
        if matches!(stage, ClaimStage::BeforeRename) {
            fs::write(f.source.join("new-data"), b"not copied")?;
        }
        Ok(())
    })?;
    assert_eq!(result.disposition, RetirementDisposition::RestoredChanged);
    assert_eq!(fs::read(f.source.join("new-data"))?, b"not copied");
    hics_fm_test_fs::assert_absent!(f.target.join("new-data"));
    Ok(())
}
#[tokio::test]
async fn in_place_source_edit_after_readback_is_preserved() -> TestResult {
    let f = Fixture::new()?;
    let before = observed(&f.source.join("file"))?;
    let result = claim(f.prepare().await?, b".hics-retained-test".to_vec(), &context(), |stage| {
        if matches!(stage, ClaimStage::BeforeRename) {
            fs::write(f.source.join("file"), b"new same inode")?;
        }
        Ok(())
    })?;
    assert_eq!(result.disposition, RetirementDisposition::RestoredChanged);
    assert_eq!(observed(&f.source.join("file"))?, before);
    assert_eq!(fs::read(f.source.join("file"))?, b"new same inode");
    assert_eq!(fs::read(f.target.join("file"))?, b"verified bytes");
    Ok(())
}
#[tokio::test]
async fn leaf_symlink_replacement_never_follows_or_modifies_outside_data() -> TestResult {
    let f = Fixture::new()?;
    let outside = f._root.path().join("outside");
    fs::write(&outside, b"outside sentinel")?;
    let saved = f._root.path().join("saved-file");
    let result = claim(f.prepare().await?, b".hics-retained-test".to_vec(), &context(), |stage| {
        if matches!(stage, ClaimStage::BeforeRename) {
            fs::rename(f.source.join("file"), &saved)?;
            symlink(&outside, f.source.join("file"))?;
        }
        Ok(())
    })?;
    assert_eq!(result.disposition, RetirementDisposition::RestoredChanged);
    assert_eq!(fs::read(&outside)?, b"outside sentinel");
    assert_eq!(fs::read(saved)?, b"verified bytes");
    assert!(
        fs::symlink_metadata(f.source.join("file"))?.file_type().is_symlink(),
        "replacement symlink lost after claim"
    );
    Ok(())
}
#[tokio::test]
async fn preverification_refuses_content_mismatch_and_unplanned_entries_without_mutations()
-> TestResult {
    let f = Fixture::new()?;
    fs::write(f.source.join("file"), b"different data")?;
    assert!(f.prepare().await.is_err(), "changed contents passed retirement preflight");
    assert!(f.source.exists(), "preflight failure removed source: {:?}", f.source);
    fs::write(f.source.join("file"), b"verified bytes")?;
    fs::write(f.source.join("new"), b"never copied")?;
    assert!(f.prepare().await.is_err(), "unplanned entry passed preflight");
    assert_eq!(fs::read(f.source.join("new"))?, b"never copied");
    assert_eq!(fs::read_dir(f._root.path())?.count(), 2);
    Ok(())
}
#[tokio::test]
async fn cancellation_before_claim_leaves_source_and_namespace_intact() -> TestResult {
    let f = Fixture::new()?;
    let prepared = f.prepare().await?;
    let ctx = context();
    ctx.cancellation.cancel();
    assert!(
        matches!(
            claim(prepared, b".hics-retained-test".to_vec(), &ctx, |_| Ok(())),
            Err(VfsError::Cancelled)
        ),
        "cancelled claim did not report Cancelled"
    );
    assert!(f.source.exists(), "cancelled claim removed source: {:?}", f.source);
    assert_eq!(fs::read_dir(f._root.path())?.count(), 2);
    Ok(())
}

#[tokio::test]
async fn raw_names_literal_links_and_hardlinks_survive_retained_claim() -> TestResult {
    use std::ffi::OsStr;
    let mut f = Fixture::new()?;
    let raw = OsStr::from_bytes(b"raw-\xff");
    fs::rename(f.source.join("file"), f.source.join(raw))?;
    fs::rename(f.target.join("file"), f.target.join(raw))?;
    f.nodes[1].relative = raw.as_bytes().to_vec();
    fs::hard_link(f.source.join(raw), f.source.join("hard"))?;
    fs::hard_link(f.target.join(raw), f.target.join("hard"))?;
    symlink(OsStr::from_bytes(b"../outside-\xfe"), f.source.join("link"))?;
    symlink(OsStr::from_bytes(b"../outside-\xfe"), f.target.join("link"))?;
    for (name, kind) in [("hard", EntryKind::File), ("link", EntryKind::Symlink)] {
        f.nodes.push(RetirementNode {
            relative: name.as_bytes().to_vec(),
            kind,
            source: observed(&f.source.join(name))?,
            target: observed(&f.target.join(name))?,
        });
    }
    let result =
        claim(f.prepare().await?, b".hics-retained-test".to_vec(), &context(), |_| Ok(()))?;
    assert_eq!(result.disposition, RetirementDisposition::RetainedVerified);
    let payload = f._root.path().join(".hics-retained-test/payload");
    assert_eq!(fs::read(payload.join(raw))?, b"verified bytes");
    assert_eq!(fs::metadata(payload.join(raw))?.ino(), fs::metadata(payload.join("hard"))?.ino());
    assert_eq!(fs::read_link(payload.join("link"))?.as_os_str().as_bytes(), b"../outside-\xfe");
    Ok(())
}

#[tokio::test]
async fn source_parent_symlink_pivot_only_restores_through_pinned_parent() -> TestResult {
    let container = tempfile::tempdir()?;
    let parent = container.path().join("parent");
    let saved = container.path().join("saved-parent");
    let outside = container.path().join("outside");
    fs::create_dir(&parent)?;
    fs::create_dir(&outside)?;
    let f = Fixture::new()?;
    let source = parent.join("source");
    fs::create_dir(&source)?;
    fs::write(source.join("file"), b"verified bytes")?;
    fs::create_dir(outside.join("source"))?;
    fs::write(outside.join("source/sentinel"), b"never touch")?;
    let nodes = vec![
        RetirementNode {
            relative: vec![],
            kind: EntryKind::Directory,
            source: observed(&source)?,
            target: observed(&f.target)?,
        },
        RetirementNode {
            relative: b"file".to_vec(),
            kind: EntryKind::File,
            source: observed(&source.join("file"))?,
            target: observed(&f.target.join("file"))?,
        },
    ];
    let prepared = crate::LocalBackend
        .prepare_retirement(uri(&source)?, uri(&f.target)?, nodes, context())
        .await?;
    let result = claim(prepared, b".hics-retained-test".to_vec(), &context(), |stage| {
        if matches!(stage, ClaimStage::BeforeRename) {
            fs::rename(&parent, &saved)?;
            symlink(&outside, &parent)?;
        }
        Ok(())
    })?;
    assert_eq!(result.disposition, RetirementDisposition::RestoredChanged);
    assert_eq!(fs::read(saved.join("source/file"))?, b"verified bytes");
    assert_eq!(fs::read(outside.join("source/sentinel"))?, b"never touch");
    assert_eq!(fs::read_dir(&outside)?.count(), 1);
    Ok(())
}

#[tokio::test]
async fn parent_rename_after_claim_reports_actual_retained_location() -> TestResult {
    let container = tempfile::tempdir()?;
    let parent = container.path().join("parent");
    let moved = container.path().join("moved");
    fs::create_dir(&parent)?;
    let f = Fixture::new()?;
    let source = parent.join("source");
    fs::create_dir(&source)?;
    fs::write(source.join("file"), b"verified bytes")?;
    let mut nodes = f.nodes.clone();
    nodes[0].source = observed(&source)?;
    nodes[1].source = observed(&source.join("file"))?;
    let prepared = crate::LocalBackend
        .prepare_retirement(uri(&source)?, uri(&f.target)?, nodes, context())
        .await?;
    let result = claim(prepared, b".hics-retained-test".to_vec(), &context(), |stage| {
        if matches!(stage, ClaimStage::AfterRename) {
            fs::rename(&parent, &moved)?;
            fs::create_dir(&parent)?;
            // Occupy pinned original name so recovery retains rather than restoring.
            fs::create_dir(moved.join("source"))?;
            fs::write(moved.join("source/sentinel"), b"preserve")?;
        }
        Ok(())
    })?;
    assert_eq!(result.disposition, RetirementDisposition::RetainedChanged);
    assert_eq!(result.payload, Some(uri(&moved.join(".hics-retained-test/payload"))?));
    assert_ne!(result.payload.as_ref(), Some(&result.intended_payload));
    assert_eq!(fs::read(moved.join("source/sentinel"))?, b"preserve");
    assert_eq!(fs::read(moved.join(".hics-retained-test/payload/file"))?, b"verified bytes");
    Ok(())
}

#[tokio::test]
async fn failed_barrier_aborts_before_claim_instead_of_testing_an_unperformed_swap() -> TestResult {
    let f = Fixture::new()?;
    let error =
        claim(
            f.prepare().await?,
            b".hics-retained-test".to_vec(),
            &context(),
            |stage| match stage {
                ClaimStage::BeforeRename => Err(io::Error::other("injected barrier failure")),
                ClaimStage::AfterRename => Ok(()),
            },
        );
    assert!(
        matches!(error, Err(VfsError::InvalidInput(message)) if message.contains("injected barrier failure")),
        "injected barrier error did not propagate"
    );
    assert_eq!(fs::read(f.source.join("file"))?, b"verified bytes");
    hics_fm_test_fs::assert_absent!(f._root.path().join(".hics-retained-test/payload"));
    Ok(())
}

async fn retained_fixture() -> Result<(Fixture, RetirementClaim), Box<dyn std::error::Error>> {
    let f = Fixture::new()?;
    let claim =
        claim(f.prepare().await?, b".hics-retained-restore".to_vec(), &context(), |_| Ok(()))?;
    Ok((f, claim))
}
fn restore_fixture(
    f: &Fixture,
    claim: &RetirementClaim,
    barrier: impl FnMut(RestoreStage) -> io::Result<()>,
) -> Result<RetainedSourceRestore, VfsError> {
    restore(
        uri(&f.source).map_err(|e| invalid(e.to_string()))?,
        claim.payload.clone().ok_or_else(|| invalid("no payload"))?,
        claim.anchor.ok_or_else(|| invalid("no anchor"))?,
        b".hics-restore-test".to_vec(),
        &context(),
        barrier,
    )
}
#[tokio::test]
async fn explicit_restore_is_no_clobber_and_preserves_retained_and_destination() -> TestResult {
    let (f, claim) = retained_fixture().await?;
    fs::create_dir(&f.source)?;
    fs::write(f.source.join("occupant"), b"never replace")?;
    let result = restore_fixture(&f, &claim, |_| Ok(()))?;
    assert!(
        matches!(result, RetainedSourceRestore::Unknown { .. }),
        "occupied restore destination must leave Unknown outcome"
    );
    assert_eq!(fs::read(f.source.join("occupant"))?, b"never replace");
    assert_eq!(
        fs::read(f._root.path().join(".hics-retained-restore/.hics-restore-test/payload/file"))?,
        b"verified bytes"
    );
    assert_eq!(fs::read(f.target.join("file"))?, b"verified bytes");
    Ok(())
}
#[tokio::test]
async fn explicit_restore_claim_detects_preclaim_payload_swap_and_retains_both() -> TestResult {
    let (f, claim) = retained_fixture().await?;
    let private = f._root.path().join(".hics-retained-restore");
    let result = restore_fixture(&f, &claim, |stage| {
        if matches!(stage, RestoreStage::BeforeClaim) {
            fs::rename(private.join("payload"), private.join("selected-saved"))?;
            fs::create_dir(private.join("payload"))?;
            fs::write(private.join("payload/foreign"), b"foreign bytes")?;
        }
        Ok(())
    })?;
    assert!(
        matches!(result, RetainedSourceRestore::Unknown { .. }),
        "payload swap before claim not reported as Unknown"
    );
    hics_fm_test_fs::assert_absent!(f.source);
    assert_eq!(fs::read(private.join("selected-saved/file"))?, b"verified bytes");
    assert_eq!(fs::read(private.join(".hics-restore-test/payload/foreign"))?, b"foreign bytes");
    Ok(())
}
#[tokio::test]
async fn explicit_restore_final_claim_swap_is_unknown_and_drops_no_data() -> TestResult {
    let (f, claim) = retained_fixture().await?;
    let stage_dir = f._root.path().join(".hics-retained-restore/.hics-restore-test");
    let result = restore_fixture(&f, &claim, |stage| {
        if matches!(stage, RestoreStage::BeforePublish) {
            fs::rename(stage_dir.join("payload"), stage_dir.join("selected-saved"))?;
            fs::create_dir(stage_dir.join("payload"))?;
            fs::write(stage_dir.join("payload/foreign"), b"foreign bytes")?;
        }
        Ok(())
    })?;
    assert!(
        matches!(result, RetainedSourceRestore::Unknown { .. }),
        "last claim swap not reported as Unknown"
    );
    assert_eq!(fs::read(stage_dir.join("selected-saved/file"))?, b"verified bytes");
    assert_eq!(fs::read(f.source.join("foreign"))?, b"foreign bytes");
    Ok(())
}
#[tokio::test]
async fn explicit_restore_confirms_selected_inode_and_raw_name() -> TestResult {
    use std::ffi::OsStr;
    let f = Fixture::new()?;
    let source = f.source.with_file_name(OsStr::from_bytes(b"source-\xff%#"));
    fs::rename(&f.source, &source)?;
    let prepared = crate::LocalBackend
        .prepare_retirement(uri(&source)?, uri(&f.target)?, f.nodes.clone(), context())
        .await?;
    let claim = claim(prepared, b".hics-retained-restore".to_vec(), &context(), |_| Ok(()))?;
    let result = restore(
        uri(&source)?,
        claim.payload.ok_or("missing payload")?,
        claim.anchor.ok_or("missing anchor")?,
        b".hics-restore-test".to_vec(),
        &context(),
        |_| Ok(()),
    )?;
    assert!(
        matches!(result, RetainedSourceRestore::Restored { .. }),
        "valid raw-name payload did not return Restored"
    );
    assert_eq!(observed(&source)?, f.nodes[0].source);
    assert_eq!(fs::read(source.join("file"))?, b"verified bytes");
    Ok(())
}
#[tokio::test]
async fn explicit_restore_cancellation_after_claim_retains_data_for_review() -> TestResult {
    let (f, claim) = retained_fixture().await?;
    let ctx = context();
    let result = restore(
        uri(&f.source)?,
        claim.payload.ok_or("missing payload")?,
        claim.anchor.ok_or("missing anchor")?,
        b".hics-restore-test".to_vec(),
        &ctx,
        |stage| {
            if matches!(stage, RestoreStage::AfterClaim) {
                ctx.cancellation.cancel();
            }
            Ok(())
        },
    )?;
    assert!(
        matches!(result, RetainedSourceRestore::Unknown { .. }),
        "late cancellation lost review status"
    );
    hics_fm_test_fs::assert_absent!(f.source);
    assert_eq!(
        fs::read(f._root.path().join(".hics-retained-restore/.hics-restore-test/payload/file"))?,
        b"verified bytes"
    );
    Ok(())
}
#[tokio::test]
async fn explicit_restore_crash_boundary_reports_claim_and_preserves_data() -> TestResult {
    let (f, claim) = retained_fixture().await?;
    let result = restore_fixture(&f, &claim, |stage| {
        if matches!(stage, RestoreStage::AfterClaim) {
            return Err(io::Error::other("simulated stop after claim"));
        }
        Ok(())
    })?;
    assert!(
        matches!(result, RetainedSourceRestore::Unknown { confirmed: Some(_), .. }),
        "crash boundary lost confirmed claim"
    );
    assert_eq!(
        fs::read(f._root.path().join(".hics-retained-restore/.hics-restore-test/payload/file"))?,
        b"verified bytes"
    );
    Ok(())
}
#[tokio::test]
async fn explicit_restore_rejects_replaced_parent_quarantine_and_payload_before_mutation()
-> TestResult {
    for changed in 0..3 {
        let (f, mut claim) = retained_fixture().await?;
        let anchor = claim.anchor.as_mut().ok_or("missing anchor")?;
        match changed {
            0 => anchor.source_parent.inode += 1,
            1 => anchor.quarantine.inode += 1,
            _ => anchor.payload.inode += 1,
        }
        assert!(
            restore_fixture(&f, &claim, |_| Ok(())).is_err(),
            "replaced recovery component accepted"
        );
        hics_fm_test_fs::assert_absent!(f.source);
        assert_eq!(
            fs::read(f._root.path().join(".hics-retained-restore/payload/file"))?,
            b"verified bytes"
        );
        hics_fm_test_fs::assert_absent!(
            f._root.path().join(".hics-retained-restore/.hics-restore-test")
        );
    }
    Ok(())
}

#[tokio::test]
async fn explicit_restore_parent_pivot_never_touches_replacement_namespace() -> TestResult {
    let container = tempfile::tempdir()?;
    let parent = container.path().join("parent");
    let moved = container.path().join("moved-parent");
    fs::create_dir(&parent)?;
    let f = Fixture::new()?;
    let source = parent.join("source");
    fs::create_dir(&source)?;
    fs::write(source.join("file"), b"verified bytes")?;
    let mut nodes = f.nodes.clone();
    nodes[0].source = observed(&source)?;
    nodes[1].source = observed(&source.join("file"))?;
    let prepared = crate::LocalBackend
        .prepare_retirement(uri(&source)?, uri(&f.target)?, nodes, context())
        .await?;
    let retained = claim(prepared, b".hics-retained-restore".to_vec(), &context(), |_| Ok(()))?;
    let result = restore(
        uri(&source)?,
        retained.payload.ok_or("missing payload")?,
        retained.anchor.ok_or("missing anchor")?,
        b".hics-restore-test".to_vec(),
        &context(),
        |stage| {
            if matches!(stage, RestoreStage::BeforePublish) {
                fs::rename(&parent, &moved)?;
                fs::create_dir(&parent)?;
                fs::create_dir(parent.join("source"))?;
                fs::write(parent.join("source/sentinel"), b"replacement bytes")?;
            }
            Ok(())
        },
    )?;
    assert!(
        matches!(result, RetainedSourceRestore::Unknown { .. }),
        "parent pivot reported safe completion"
    );
    assert_eq!(fs::read(parent.join("source/sentinel"))?, b"replacement bytes");
    assert_eq!(fs::read(moved.join("source/file"))?, b"verified bytes");
    Ok(())
}

#[test]
fn explicit_restore_process_stop_child() -> TestResult {
    let Some(root) = std::env::var_os("HICS_RESTORE_CRASH_FIXTURE") else {
        return Ok(());
    };
    let root = PathBuf::from(root);
    let source = root.join("source");
    let target = root.join("target");
    fs::create_dir(&source)?;
    fs::create_dir(&target)?;
    fs::write(source.join("file"), b"crash retained bytes")?;
    fs::write(target.join("file"), b"crash retained bytes")?;
    let nodes = vec![
        RetirementNode {
            relative: vec![],
            kind: EntryKind::Directory,
            source: observed(&source)?,
            target: observed(&target)?,
        },
        RetirementNode {
            relative: b"file".to_vec(),
            kind: EntryKind::File,
            source: observed(&source.join("file"))?,
            target: observed(&target.join("file"))?,
        },
    ];
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let prepared = runtime.block_on(crate::LocalBackend.prepare_retirement(
        uri(&source)?,
        uri(&target)?,
        nodes,
        context(),
    ))?;
    let claim = claim(prepared, b".hics-retained-crash".to_vec(), &context(), |_| Ok(()))?;
    let _ = restore(
        uri(&source)?,
        claim.payload.ok_or("missing payload")?,
        claim.anchor.ok_or("missing anchor")?,
        b".hics-restore-crash".to_vec(),
        &context(),
        |stage| {
            if matches!(stage, RestoreStage::AfterClaim) {
                // Real process termination: skips the restore result and every Rust destructor.
                std::process::exit(93);
            }
            Ok(())
        },
    )?;
    Err("child did not reach crash boundary".into())
}
#[test]
fn explicit_restore_process_stop_preserves_all_data_at_durable_intended_claim() -> TestResult {
    let root = tempfile::tempdir()?;
    // The child deliberately exits before its libtest summary. Capture that partial
    // harness output instead of interleaving it with the parent's complete results.
    let output = std::process::Command::new(std::env::current_exe()?)
        .args(["--exact", "retirement::tests::explicit_restore_process_stop_child"])
        .env("HICS_RESTORE_CRASH_FIXTURE", root.path())
        .output()?;
    assert_eq!(
        output.status.code(),
        Some(93),
        "child stdout={}; stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    hics_fm_test_fs::assert_absent!(root.path().join("source"));
    assert_eq!(
        fs::read(root.path().join(".hics-retained-crash/.hics-restore-crash/payload/file"))?,
        b"crash retained bytes"
    );
    assert_eq!(fs::read(root.path().join("target/file"))?, b"crash retained bytes");
    Ok(())
}

#[tokio::test]
async fn explicit_restore_without_persisted_birth_never_mutates_namespace() -> TestResult {
    for missing in 0..3 {
        let (f, mut claim) = retained_fixture().await?;
        let anchor = claim.anchor.as_mut().ok_or("missing anchor")?;
        match missing {
            0 => anchor.source_parent.birth = None,
            1 => anchor.quarantine.birth = None,
            _ => anchor.payload.birth = None,
        }
        assert!(
            restore_fixture(&f, &claim, |_| Ok(())).is_err(),
            "missing birth timestamp allowed recovery"
        );
        hics_fm_test_fs::assert_absent!(f.source);
        hics_fm_test_fs::assert_absent!(
            f._root.path().join(".hics-retained-restore/.hics-restore-test")
        );
        assert_eq!(
            fs::read(f._root.path().join(".hics-retained-restore/payload/file"))?,
            b"verified bytes"
        );
    }
    Ok(())
}

#[tokio::test]
async fn explicit_restore_external_replacement_after_publish_is_unknown() -> TestResult {
    let (f, claim) = retained_fixture().await?;
    let saved = f._root.path().join("published-selected-saved");
    let result = restore_fixture(&f, &claim, |stage| {
        if matches!(stage, RestoreStage::AfterPublish) {
            fs::rename(&f.source, &saved)?;
            fs::create_dir(&f.source)?;
            fs::write(f.source.join("foreign"), b"replacement survives")?;
        }
        Ok(())
    })?;
    assert!(
        matches!(result, RetainedSourceRestore::Unknown { .. }),
        "replacement after restore not marked Unknown"
    );
    assert_eq!(fs::read(saved.join("file"))?, b"verified bytes");
    assert_eq!(fs::read(f.source.join("foreign"))?, b"replacement survives");
    assert_eq!(fs::read(f.target.join("file"))?, b"verified bytes");
    Ok(())
}

#[tokio::test]
async fn explicit_restore_claim_rename_error_is_unknown_and_retains_both_names() -> TestResult {
    let (f, claim) = retained_fixture().await?;
    let private = f._root.path().join(".hics-retained-restore");
    let result = restore_fixture(&f, &claim, |stage| {
        if matches!(stage, RestoreStage::BeforeClaim) {
            fs::create_dir(private.join(".hics-restore-test/payload"))?;
            fs::write(
                private.join(".hics-restore-test/payload/foreign"),
                b"foreign claim occupant",
            )?;
        }
        Ok(())
    })?;
    assert!(
        matches!(result, RetainedSourceRestore::Unknown { confirmed: Some(_), .. }),
        "claim rename failure lost confirmed location"
    );
    hics_fm_test_fs::assert_absent!(f.source);
    assert_eq!(fs::read(private.join("payload/file"))?, b"verified bytes");
    assert_eq!(
        fs::read(private.join(".hics-restore-test/payload/foreign"))?,
        b"foreign claim occupant"
    );
    Ok(())
}

#[tokio::test]
async fn single_file_retirement_verifies_bytes_before_and_after_claim() -> TestResult {
    for stage in ["initial", "source", "target", "verified"] {
        let dir = tempfile::tempdir()?;
        let src = dir.path().join("original");
        let dst = dir.path().join("copy");
        fs::write(&src, b"original")?;
        fs::write(&dst, if stage == "initial" { b"modified" } else { b"original" })?;
        let identity = observed(&src)?;
        let nodes = vec![RetirementNode {
            relative: Vec::new(),
            kind: EntryKind::File,
            source: identity,
            target: observed(&dst)?,
        }];
        let prepared =
            crate::LocalBackend.prepare_retirement(uri(&src)?, uri(&dst)?, nodes, context()).await;
        if stage == "initial" {
            assert!(prepared.is_err(), "same-size content mismatch must refuse retirement");
            assert_eq!(fs::read(&src)?, b"original", "failed verification changed source");
            continue;
        }
        let result = claim(prepared?, b".hics-retained-test".to_vec(), &context(), |step| {
            if matches!(step, ClaimStage::BeforeRename) {
                match stage {
                    "source" => fs::write(&src, b"modified")?,
                    "target" => fs::write(&dst, b"modified")?,
                    _ => {},
                }
            }
            Ok(())
        })?;
        if stage == "verified" {
            assert_eq!(
                result.disposition,
                RetirementDisposition::RetainedVerified,
                "matching copy"
            );
            hics_fm_test_fs::assert_absent!(src, "verified original name should be vacant");
            let payload = dir.path().join(".hics-retained-test/payload");
            assert_eq!(observed(&payload)?, identity, "original inode must remain recoverable");
            assert_eq!(fs::read(&payload)?, b"original", "payload must preserve data");
        } else {
            assert_eq!(
                result.disposition,
                RetirementDisposition::RestoredChanged,
                "race on {stage}"
            );
            assert_eq!(observed(&src)?, identity, "race on {stage} must restore original inode");
            assert_eq!(
                fs::read(&src)?,
                if stage == "source" { b"modified" } else { b"original" },
                "race on {stage}"
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn destination_parent_swap_after_claim_restores_the_original() -> TestResult {
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("source");
    let parent = dir.path().join("destination");
    let displaced = dir.path().join("displaced");
    fs::create_dir(&parent)?;
    let target = parent.join("file");
    fs::write(&src, b"selected")?;
    fs::copy(&src, &target)?;
    let nodes = vec![RetirementNode {
        relative: Vec::new(),
        kind: EntryKind::File,
        source: observed(&src)?,
        target: observed(&target)?,
    }];
    let prepared =
        crate::LocalBackend.prepare_retirement(uri(&src)?, uri(&target)?, nodes, context()).await?;
    let result = claim(prepared, b".hics-retained-test".to_vec(), &context(), |step| {
        if matches!(step, ClaimStage::AfterRename) {
            fs::rename(&parent, &displaced)?;
            fs::create_dir(&parent)?;
            fs::write(&target, b"unrelated")?;
        }
        Ok(())
    })?;
    assert_eq!(
        result.disposition,
        RetirementDisposition::RestoredChanged,
        "destination no longer visible"
    );
    assert_eq!(fs::read(src)?, b"selected", "original must return to the selected name");
    assert_eq!(fs::read(target)?, b"unrelated", "replacement must remain untouched");
    assert_eq!(fs::read(displaced.join("file"))?, b"selected", "displaced copy must survive");
    Ok(())
}

#[tokio::test]
async fn recreated_source_name_requires_review_even_after_matching_readback() -> TestResult {
    let f = Fixture::new()?;
    let result = claim(f.prepare().await?, b".hics-retained-test".to_vec(), &context(), |stage| {
        if matches!(stage, ClaimStage::AfterRename) {
            symlink("missing-foreign-target", &f.source)?;
        }
        Ok(())
    })?;
    assert_eq!(
        result.disposition,
        RetirementDisposition::RetainedChanged,
        "an occupied source name must prevent clean verification: {result:?}"
    );
    assert_eq!(
        fs::read_link(&f.source)?,
        Path::new("missing-foreign-target"),
        "foreign link at {:?}",
        f.source
    );
    assert_eq!(
        fs::read(f._root.path().join(".hics-retained-test/payload/file"))?,
        b"verified bytes",
        "lost original: {result:?}"
    );
    Ok(())
}

#[tokio::test]
async fn relocated_quarantine_cannot_be_reported_as_verified_at_intended_path() -> TestResult {
    let f = Fixture::new()?;
    let private = f._root.path().join(".hics-retained-test");
    let moved = f._root.path().join("moved");
    let result = claim(f.prepare().await?, b".hics-retained-test".to_vec(), &context(), |stage| {
        if matches!(stage, ClaimStage::AfterRename) {
            fs::rename(&private, &moved)?;
            fs::create_dir(&private)?;
            fs::write(private.join("payload"), b"foreign")?;
        }
        Ok(())
    })?;
    assert_eq!(
        result.disposition,
        RetirementDisposition::RetainedChanged,
        "relocated recovery directory must not pass verification: {result:?}"
    );
    assert_eq!(
        result.payload,
        Some(uri(&moved.join("payload"))?),
        "must identify moved payload: {result:?}"
    );
    assert_eq!(
        fs::read(private.join("payload"))?,
        b"foreign",
        "foreign replacement in {private:?}"
    );
    assert_eq!(
        fs::read(moved.join("payload/file"))?,
        b"verified bytes",
        "lost original in {moved:?}"
    );
    Ok(())
}

#[tokio::test]
async fn verified_retained_payload_is_purged_only_after_anchor_check() -> TestResult {
    let f = Fixture::new()?;
    let claim = claim(f.prepare().await?, b".hics-retained-test".to_vec(), &context(), |_| Ok(()))?;
    let anchor = claim.anchor.ok_or("retained anchor missing")?;
    let payload = claim.payload.clone().ok_or("confirmed retained payload missing")?;
    let result = crate::LocalBackend
        .purge_retained_source(uri(&f.source)?, payload, anchor, context())
        .await?;
    assert!(
        matches!(result, RetainedSourcePurge::Purged { .. }),
        "verified retained payload was not purged: {result:?}"
    );
    hics_fm_test_fs::assert_absent!(f._root.path().join(".hics-retained-test/payload"));
    assert_eq!(fs::read(f.target.join("file"))?, b"verified bytes");
    hics_fm_test_fs::assert_absent!(f.source);
    Ok(())
}

#[tokio::test]
async fn purge_refuses_a_replaced_payload_and_keeps_the_replacement() -> TestResult {
    let f = Fixture::new()?;
    let claim = claim(f.prepare().await?, b".hics-retained-test".to_vec(), &context(), |_| Ok(()))?;
    let anchor = claim.anchor.ok_or("retained anchor missing")?;
    let payload = claim.payload.clone().ok_or("confirmed retained payload missing")?;
    let payload_path = f._root.path().join(".hics-retained-test/payload");
    fs::rename(&payload_path, f._root.path().join("saved-payload"))?;
    fs::create_dir(&payload_path)?;
    fs::write(payload_path.join("foreign"), b"must survive")?;
    let result = crate::LocalBackend
        .purge_retained_source(uri(&f.source)?, payload, anchor, context())
        .await;
    assert!(result.is_err(), "purge accepted a replaced payload: {result:?}");
    assert_eq!(fs::read(payload_path.join("foreign"))?, b"must survive");
    assert_eq!(fs::read(f._root.path().join("saved-payload/file"))?, b"verified bytes");
    Ok(())
}
