//! REQ-OPS-941. Use an isolated backend data root, a real journal and a synthetic
//! startup clock. Neither the system clock nor the caller's XDG environment changes.
use hics_fm_backend_local::{LocalBackend, trash};
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_ops::{JournalError, Limits, Mutation, OperationEngine, OperationError, StageError};
use hics_fm_test_fs::{assert_absent, supervisor::isolated_case};
use hics_fm_vfs::{Follow, OpContext, StatSync, VfsBackend};
use std::{
    ffi::OsStr,
    fs,
    io::{ErrorKind, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, PermissionsExt, symlink},
    },
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};
const PAYLOAD: &[u8] = b"unpublished member\0\xff";
const LATER: Duration = Duration::from_secs(25 * 3600);

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn fixture(name: &str) -> Test<Option<tempfile::TempDir>> {
    let dir = std::env::temp_dir();
    let base = if rustix::fs::statfs(&dir)?.f_type == libc::TMPFS_MAGIC {
        Path::new("/var/tmp")
    } else {
        &dir
    };
    assert_ne!(rustix::fs::statfs(base)?.f_type, libc::TMPFS_MAGIC);
    let root = tempfile::tempdir_in(base)?;
    if isolated_case(name, Duration::from_secs(15), root.path())? {
        return Ok(None);
    }
    let data = root.path().join("data");
    fs::create_dir(&data)?;
    trash::install_data_home(data)?;
    Ok(Some(root))
}

fn uri(path: &Path) -> Test<Uri> {
    Ok(Uri::from_absolute_bytes(path.as_os_str().as_bytes())?)
}

fn ctx() -> OpContext {
    OpContext::new(DirGeneration(1))
}

async fn startup(path: &Path, now: SystemTime) -> Result<usize, OperationError> {
    OperationEngine::open_for_startup_cleanup(
        path,
        Arc::new(LocalBackend),
        Limits::default(),
        now,
        ctx(),
    )
    .await
}

async fn startup_with_offer(
    path: &Path,
    now: SystemTime,
) -> Test<(usize, Option<hics_fm_ops::UndoState>)> {
    Ok(OperationEngine::startup_cleanup_and_undo(
        path,
        Arc::new(LocalBackend),
        Limits::default(),
        now,
        ctx(),
    )
    .await?)
}

#[tokio::test]
async fn startup_reuses_idle_journal_for_create_undo() -> Test {
    let root = tempfile::tempdir()?;
    let dir = root.path();
    let journal = dir.join("state/undo.jsonl");
    let now = SystemTime::now();
    assert_eq!(startup_with_offer(&journal, now).await?, (0, None), "absent journal");
    assert_absent!(journal);
    let engine = OperationEngine::open(&journal, Arc::new(LocalBackend), Limits::default()).await?;
    let expected_parent = LocalBackend
        .stat(&uri(dir)?, Follow::NoFollow, StatSync::Refresh, ctx())
        .await?
        .local_identity
        .ok_or("missing parent identity")?;
    engine
        .execute(
            Mutation::MkdirChecked {
                target: uri(&dir.join("created"))?,
                mode: 0o700,
                expected_parent,
            },
            ctx(),
        )
        .await?;
    let expected = engine.undo_state().await?;
    assert_eq!(expected.kind, Some(hics_fm_ops::UndoKind::CreateFolder), "fixture lacks Undo");
    drop(engine);
    let before = fs::read(&journal)?;
    let result = startup_with_offer(&journal, now).await?;
    assert_eq!(result, (0, Some(expected)), "startup lost the committed folder receipt");
    assert_eq!(fs::read(&journal)?, before, "idle startup changed journal bytes");
    assert_eq!(hics_fm_ops::Journal::undo_state(&journal)?, expected, "reopen after startup");
    Ok(())
}

async fn stage(engine: &OperationEngine, target: &Path, publish: bool) -> Test<PathBuf> {
    let mut created = None;
    let result = engine
        .stage_extraction(
            uri(target)?,
            ctx(),
            |op, stage| {
                let path = PathBuf::from(OsStr::from_bytes(stage.local_bytes()));
                let token = op.0.0;
                assert_eq!(
                    path,
                    target.with_file_name(format!(".hics-extract-{token:032x}.partial"))
                );
                created = Some(path);
                Ok(())
            },
            move |root, _, _, _| {
                use rustix::fs::{Mode, OFlags, openat};
                let fd = openat(
                    root,
                    "member",
                    OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY,
                    Mode::RUSR | Mode::WUSR,
                )?;
                fs::File::from(fd).write_all(PAYLOAD)?;
                if publish { Ok(()) } else { Err(StageError::Invalid("simulated decoder failure")) }
            },
        )
        .await;
    if publish {
        result?;
    } else {
        assert!(
            matches!(result, Err(StageError::Invalid("simulated decoder failure"))),
            "wrong failure: {result:?}"
        );
        assert_absent!(target);
    }
    created.ok_or_else(|| "staging callback did not run".into())
}

#[tokio::test]
async fn startup_orphans_respect_age_lock_and_preserve_payload() -> Test {
    let Some(root) = fixture("startup_orphans_respect_age_lock_and_preserve_payload")? else {
        return Ok(());
    };
    let dir = root.path();
    let journal = dir.join("state/undo.jsonl");
    assert_eq!(startup(&journal, SystemTime::now()).await?, 0);
    assert_absent!(journal);
    let engine = OperationEngine::open(&journal, Arc::new(LocalBackend), Limits::default()).await?;
    let old = stage(&engine, &dir.join("result"), false).await?;
    let now = SystemTime::now();
    let later = now + LATER;
    let before = fs::read(&journal)?;
    assert!(
        matches!(startup(&journal, later).await, Err(OperationError::Journal(JournalError::Io(e))) if e.kind() == ErrorKind::WouldBlock),
        "live journal must prevent cleanup"
    );
    drop(engine);
    assert_eq!(startup(&journal, now + Duration::from_secs(23 * 3600)).await?, 0);
    // Check exactly 24h against the filesystem, independent of the operation clock.
    let metadata = fs::symlink_metadata(&old)?;
    let changed = SystemTime::UNIX_EPOCH
        + Duration::new(u64::try_from(metadata.ctime())?, u32::try_from(metadata.ctime_nsec())?);
    let latest = changed.max(metadata.created()?).max(metadata.modified()?);
    assert_eq!(startup(&journal, latest + Duration::from_secs(86400)).await?, 0);
    assert_eq!(fs::read(&journal)?, before);
    assert_eq!(fs::read(old.join("member"))?, PAYLOAD);
    let torn = dir.join("state/torn.jsonl");
    fs::copy(&journal, &torn)?;
    fs::OpenOptions::new().append(true).open(&torn)?.write_all(b"{")?;
    assert!(
        matches!(startup(&torn, later).await, Err(OperationError::RecoveryRequired)),
        "incomplete journal must not authorize cleanup"
    );
    assert_eq!(fs::read(old.join("member"))?, PAYLOAD);
    let (cleaned, offer) = startup_with_offer(&journal, later).await?;
    assert_eq!(cleaned, 1, "expired stage was not moved to trash");
    assert_eq!(offer, Some(hics_fm_ops::Journal::undo_state(&journal)?), "stale pre-cleanup Undo");
    assert_absent!(old);
    let location = trash::TrashLocation { root: dir.join("data/Trash"), mount_scoped: false };
    let (entries, issues) = trash::list(&location)?;
    assert!(issues.is_empty(), "trash issues: {issues:?}");
    let [entry] = entries.as_slice() else {
        return Err("expected exactly one recoverable stage".into());
    };
    assert_eq!(entry.original, old);
    assert_eq!(fs::read(entry.object_path.join("member"))?, PAYLOAD);
    trash::restore(entry, &old)?;
    let after = fs::read(&journal)?;
    assert_eq!(startup(&journal, later).await?, 0);
    assert_eq!(fs::read(&journal)?, after);
    assert_eq!(fs::read(old.join("member"))?, PAYLOAD);
    Ok(())
}

#[tokio::test]
async fn startup_orphans_reject_substitutions_and_published_stages() -> Test {
    let Some(root) = fixture("startup_orphans_reject_substitutions_and_published_stages")? else {
        return Ok(());
    };
    let dir = root.path();
    let journal = dir.join("state/undo.jsonl");
    let engine = OperationEngine::open(&journal, Arc::new(LocalBackend), Limits::default()).await?;
    let published = dir.join("published");
    let returned = stage(&engine, &published, true).await?;
    fs::rename(&published, &returned)?;
    let swapped = stage(&engine, &dir.join("swapped"), false).await?;
    let original = dir.join("original");
    fs::rename(&swapped, &original)?;
    fs::create_dir(&swapped)?;
    fs::set_permissions(&swapped, fs::Permissions::from_mode(0o700))?;
    fs::write(swapped.join("member"), b"foreign")?;
    let linked = stage(&engine, &dir.join("linked"), false).await?;
    let moved = dir.join("moved");
    fs::rename(&linked, &moved)?;
    symlink(&moved, &linked)?;
    let fake = dir.join(".hics-extract-0123456789abcdef0123456789abcdef.partial");
    let expected_parent = LocalBackend
        .stat(&uri(dir)?, Follow::NoFollow, StatSync::Refresh, ctx())
        .await?
        .local_identity
        .ok_or("missing parent identity")?;
    engine
        .execute(
            Mutation::MkdirChecked { target: uri(&fake)?, mode: 0o700, expected_parent },
            ctx(),
        )
        .await?;
    fs::write(fake.join("member"), b"ordinary mkdir")?;
    drop(engine);
    let before = fs::read(&journal)?;
    assert_eq!(startup(&journal, SystemTime::now() + LATER).await?, 0);
    assert_eq!(fs::read(&journal)?, before);
    assert_eq!(fs::read(returned.join("member"))?, PAYLOAD);
    assert_eq!(fs::read(original.join("member"))?, PAYLOAD);
    assert_eq!(fs::read(swapped.join("member"))?, b"foreign");
    assert_eq!(fs::read_link(linked)?, moved);
    assert_eq!(fs::read(moved.join("member"))?, PAYLOAD);
    assert_eq!(fs::read(fake.join("member"))?, b"ordinary mkdir");
    Ok(())
}
