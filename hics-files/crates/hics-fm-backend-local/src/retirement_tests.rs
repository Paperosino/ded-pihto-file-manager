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
    assert!(!f.source.exists());
    let retained = f._root.path().join(".hics-retained-test/payload");
    assert_eq!(fs::read(retained.join("file"))?, b"verified bytes");
    assert_eq!(fs::read(f.target.join("file"))?, b"verified bytes");
    assert!(
        result
            .payload
            .as_ref()
            .ok_or("confirmed payload missing")?
            .as_str()
            .ends_with("/.hics-retained-test/payload")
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
    assert!(!f._root.path().join(".hics-retained-test/payload").exists());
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
    assert!(!f.target.join("new-data").exists());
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
    assert!(fs::symlink_metadata(f.source.join("file"))?.file_type().is_symlink());
    Ok(())
}
#[tokio::test]
async fn preverification_refuses_content_mismatch_and_unplanned_entries_without_mutations()
-> TestResult {
    let f = Fixture::new()?;
    fs::write(f.source.join("file"), b"different data")?;
    assert!(f.prepare().await.is_err());
    assert!(f.source.exists());
    fs::write(f.source.join("file"), b"verified bytes")?;
    fs::write(f.source.join("new"), b"never copied")?;
    assert!(f.prepare().await.is_err());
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
    assert!(matches!(
        claim(prepared, b".hics-retained-test".to_vec(), &ctx, |_| Ok(())),
        Err(VfsError::Cancelled)
    ));
    assert!(f.source.exists());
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
        matches!(error, Err(VfsError::InvalidInput(message)) if message.contains("injected barrier failure"))
    );
    assert_eq!(fs::read(f.source.join("file"))?, b"verified bytes");
    assert!(!f._root.path().join(".hics-retained-test/payload").exists());
    Ok(())
}
