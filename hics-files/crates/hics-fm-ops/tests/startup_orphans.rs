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

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
const PAYLOAD: &[u8] = b"unpublished member\0\xff";
const LATER: Duration = Duration::from_secs(25 * 3600);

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
    assert_eq!(startup(&journal, later).await?, 1);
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
