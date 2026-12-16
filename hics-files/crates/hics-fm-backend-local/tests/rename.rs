//! Real filesystem contract for atomic no-clobber rename.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{OpContext, RenameFlags, VfsBackend, VfsError};
use std::{
    fs,
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, symlink},
    },
    time::Instant,
};
fn uri(path: &std::path::Path) -> Result<Uri, hics_fm_core::UriError> {
    Uri::from_absolute_bytes(path.as_os_str().as_bytes())
}
fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}

#[tokio::test]
async fn preserves_raw_name_inode_contents_and_symlink_object()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let source = directory.path().join("-old name");
    let target = directory.path().join(std::ffi::OsStr::from_bytes(b"new \xff name"));
    fs::write(&source, b"unchanged contents")?;
    let inode = fs::metadata(&source)?.ino();
    LocalBackend.rename(&uri(&source)?, &uri(&target)?, RenameFlags::NoReplace, context()).await?;
    hics_fm_test_fs::assert_absent!(source, "rename must remove the old name");
    assert_eq!(fs::metadata(&target)?.ino(), inode);
    assert_eq!(fs::read(&target)?, b"unchanged contents");
    let link = directory.path().join("dangling");
    let moved_link = directory.path().join("moved-link");
    symlink("missing-target", &link)?;
    LocalBackend
        .rename(&uri(&link)?, &uri(&moved_link)?, RenameFlags::NoReplace, context())
        .await?;
    assert!(
        fs::symlink_metadata(&link).is_err(),
        "the moved symlink must not stay under its old name"
    );
    assert_eq!(fs::read_link(&moved_link)?, std::path::Path::new("missing-target"));
    let folder = directory.path().join("folder");
    fs::create_dir(&folder)?;
    fs::write(folder.join("child"), b"child")?;
    let moved = directory.path().join("folder-renamed");
    LocalBackend.rename(&uri(&folder)?, &uri(&moved)?, RenameFlags::NoReplace, context()).await?;
    assert_eq!(fs::read(moved.join("child"))?, b"child");
    Ok(())
}

#[tokio::test]
async fn all_existing_destination_kinds_are_preserved() -> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let source = directory.path().join("source");
    fs::write(&source, b"source")?;
    let file = directory.path().join("file");
    fs::write(&file, b"destination")?;
    let folder = directory.path().join("directory");
    fs::create_dir(&folder)?;
    let link = directory.path().join("symlink");
    symlink("missing", &link)?;
    let hardlink = directory.path().join("hardlink");
    fs::hard_link(&source, &hardlink)?;
    for target in [&file, &folder, &link, &hardlink, &source] {
        let result = LocalBackend
            .rename(&uri(&source)?, &uri(target)?, RenameFlags::NoReplace, context())
            .await;
        assert!(
            matches!(result, Err(VfsError::Io { ref source, .. }) if source.kind() == std::io::ErrorKind::AlreadyExists),
            "NoReplace onto an existing destination must fail AlreadyExists: {result:?}"
        );
        assert_eq!(fs::read(&source)?, b"source", "the source must survive every refusal");
    }
    assert_eq!(fs::read(&file)?, b"destination");
    assert!(folder.is_dir(), "an existing destination directory must not be replaced");
    assert_eq!(fs::read_link(&link)?, std::path::Path::new("missing"));
    assert_eq!(fs::read(&hardlink)?, b"source");
    Ok(())
}

#[tokio::test]
async fn concurrent_destinations_have_exactly_one_winner() -> Result<(), Box<dyn std::error::Error>>
{
    let directory = tempfile::tempdir()?;
    let a = directory.path().join("a");
    let b = directory.path().join("b");
    let to = directory.path().join("destination");
    fs::write(&a, b"a")?;
    fs::write(&b, b"b")?;
    let (a_uri, b_uri, to_uri) = (uri(&a)?, uri(&b)?, uri(&to)?);
    let (first, second) = tokio::join!(
        LocalBackend.rename(&a_uri, &to_uri, RenameFlags::NoReplace, context()),
        LocalBackend.rename(&b_uri, &to_uri, RenameFlags::NoReplace, context()),
    );
    assert_ne!(first.is_ok(), second.is_ok(), "exactly one of two racing renames may win");
    let (loser, contents) = if first.is_ok() {
        assert_eq!(fs::read(&to)?, b"a");
        hics_fm_test_fs::assert_absent!(a, "the winner's source name must be gone");
        (second, fs::read(&b)?)
    } else {
        assert_eq!(fs::read(&to)?, b"b");
        hics_fm_test_fs::assert_absent!(b, "the winner's source name must be gone");
        (first, fs::read(&a)?)
    };
    assert!(
        matches!(loser, Err(VfsError::Io { ref source, .. }) if source.kind() == std::io::ErrorKind::AlreadyExists),
        "the loser must fail with AlreadyExists: {loser:?}"
    );
    assert!(contents == b"a" || contents == b"b", "the loser keeps its own contents: {contents:?}");
    Ok(())
}

#[tokio::test]
async fn invalid_cancelled_expired_and_missing_sources_do_not_mutate()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let source = directory.path().join("source");
    let target = directory.path().join("target");
    fs::write(&source, b"preserved")?;
    for suffix in ["/", "/.", "/.."] {
        let invalid =
            Uri::from_absolute_bytes(format!("{}{suffix}", directory.path().display()).as_bytes())?;
        assert!(
            matches!(
                LocalBackend
                    .rename(&uri(&source)?, &invalid, RenameFlags::NoReplace, context())
                    .await,
                Err(VfsError::InvalidInput(_))
            ),
            "a destination ending in {suffix} is not a name and must be InvalidInput"
        );
        assert!(
            matches!(
                LocalBackend
                    .rename(&invalid, &uri(&target)?, RenameFlags::NoReplace, context())
                    .await,
                Err(VfsError::InvalidInput(_))
            ),
            "a source ending in {suffix} must be InvalidInput, not a syscall"
        );
    }
    let cancelled = context();
    cancelled.cancellation.cancel();
    assert!(
        matches!(
            LocalBackend
                .rename(&uri(&source)?, &uri(&target)?, RenameFlags::NoReplace, cancelled)
                .await,
            Err(VfsError::Cancelled)
        ),
        "a pre-cancelled rename must not reach the syscall"
    );
    let mut expired = context();
    expired.deadline = Some(Instant::now());
    assert!(
        matches!(
            LocalBackend
                .rename(&uri(&source)?, &uri(&target)?, RenameFlags::NoReplace, expired)
                .await,
            Err(VfsError::Timeout)
        ),
        "an expired deadline must report Timeout before renaming"
    );
    let missing = uri(&directory.path().join("missing"))?;
    assert!(
        matches!(LocalBackend.rename(&missing, &uri(&target)?, RenameFlags::NoReplace, context()).await, Err(VfsError::NotFound { uri }) if uri == missing),
        "a missing source must be reported as NotFound with its own URI"
    );
    assert_eq!(fs::read(&source)?, b"preserved");
    hics_fm_test_fs::assert_absent!(target, "no refused rename may create the destination");
    Ok(())
}

#[tokio::test]
async fn distinct_parent_descriptors_support_same_filesystem_move_without_clobber()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let left = directory.path().join("left");
    let right = directory.path().join("right");
    fs::create_dir(&left)?;
    fs::create_dir(&right)?;
    let source = left.join("source");
    let target = right.join("target");
    fs::write(&source, b"move across directories")?;
    let before = fs::metadata(&source)?;
    LocalBackend.rename(&uri(&source)?, &uri(&target)?, RenameFlags::NoReplace, context()).await?;
    let after = fs::metadata(&target)?;
    assert_eq!((before.dev(), before.ino()), (after.dev(), after.ino()));
    hics_fm_test_fs::assert_absent!(source, "the moved name must be gone from the left directory");
    assert_eq!(fs::read(&target)?, b"move across directories");
    fs::write(&source, b"second source")?;
    let result = LocalBackend
        .rename(&uri(&source)?, &uri(&target)?, RenameFlags::NoReplace, context())
        .await;
    assert!(
        matches!(result, Err(VfsError::Io { ref source, .. }) if source.kind() == std::io::ErrorKind::AlreadyExists),
        "an occupied destination must refuse the second move: {result:?}"
    );
    assert_eq!(fs::read(&source)?, b"second source");
    assert_eq!(fs::read(&target)?, b"move across directories");
    Ok(())
}

#[tokio::test]
async fn guarded_rename_refuses_distinct_source_then_accepts_strengthened_observation()
-> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_vfs::{Follow, StatSync};
    let temp = tempfile::tempdir()?;
    let source = temp.path().join("source");
    let saved = temp.path().join("saved");
    let target = temp.path().join("target");
    fs::write(&source, b"original")?;
    let observed = LocalBackend
        .stat(&uri(&source)?, Follow::NoFollow, StatSync::Refresh, context())
        .await?
        .local_identity
        .ok_or("missing identity")?;
    fs::rename(&source, &saved)?;
    fs::write(&source, b"replacement")?;
    let result = LocalBackend
        .rename(
            &uri(&source)?,
            &uri(&target)?,
            RenameFlags::NoReplaceChecked { expected_source: observed },
            context(),
        )
        .await;
    assert!(
        matches!(result, Err(VfsError::SourceChanged { .. })),
        "a source replaced after observation must fail SourceChanged: {result:?}"
    );
    assert_eq!(fs::read(&source)?, b"replacement");
    assert_eq!(fs::read(&saved)?, b"original");
    hics_fm_test_fs::assert_absent!(target, "a refused checked rename must not create the target");
    let actual = LocalBackend
        .stat(&uri(&source)?, Follow::NoFollow, StatSync::Refresh, context())
        .await?
        .local_identity
        .ok_or("missing identity")?;
    assert_ne!(observed.inode, actual.inode);
    let weak = hics_fm_vfs::LocalIdentity { birth: None, mount_id: None, ..actual };
    LocalBackend
        .rename(
            &uri(&source)?,
            &uri(&target)?,
            RenameFlags::NoReplaceChecked { expected_source: weak },
            context(),
        )
        .await?;
    assert_eq!(fs::read(&target)?, b"replacement");
    hics_fm_test_fs::assert_absent!(
        source,
        "the successful checked rename removes the source name"
    );
    assert_eq!(fs::read(&saved)?, b"original");
    Ok(())
}
#[tokio::test]
async fn guarded_symlink_checks_link_object_without_following_its_target()
-> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_vfs::{Follow, StatSync};
    let temp = tempfile::tempdir()?;
    let outside = temp.path().join("outside");
    let link = temp.path().join("link");
    let target = temp.path().join("moved-link");
    fs::write(&outside, b"outside data")?;
    symlink(&outside, &link)?;
    let original = LocalBackend
        .stat(&uri(&outside)?, Follow::NoFollow, StatSync::Refresh, context())
        .await?
        .local_identity
        .ok_or("missing identity")?;
    assert!(
        matches!(
            LocalBackend
                .rename(
                    &uri(&link)?,
                    &uri(&target)?,
                    RenameFlags::NoReplaceChecked { expected_source: original },
                    context()
                )
                .await,
            Err(VfsError::SourceChanged { .. })
        ),
        "the identity of the referent must not authorise moving the link"
    );
    assert!(fs::symlink_metadata(&link)?.is_symlink(), "the refused link must stay in place");
    hics_fm_test_fs::assert_absent!(target, "a refused checked rename must not create the target");
    let observed = LocalBackend
        .stat(&uri(&link)?, Follow::NoFollow, StatSync::Refresh, context())
        .await?
        .local_identity
        .ok_or("missing identity")?;
    LocalBackend
        .rename(
            &uri(&link)?,
            &uri(&target)?,
            RenameFlags::NoReplaceChecked { expected_source: observed },
            context(),
        )
        .await?;
    assert!(
        fs::symlink_metadata(&target)?.is_symlink(),
        "the moved object stays a symlink, unresolved"
    );
    assert_eq!(fs::read_link(&target)?, outside);
    assert_eq!(fs::read(&outside)?, b"outside data");
    Ok(())
}

#[tokio::test]
async fn captured_destination_parent_replacement_is_rejected_before_rename()
-> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_vfs::{Follow, StatSync};
    let directory = tempfile::tempdir()?;
    let source = directory.path().join("source");
    let destination = directory.path().join("destination");
    let old = directory.path().join("old-destination");
    fs::write(&source, b"source")?;
    fs::create_dir(&destination)?;
    let destination_uri = uri(&destination)?;
    let identity = LocalBackend
        .stat(&destination_uri, Follow::NoFollow, StatSync::Refresh, context())
        .await?
        .local_identity
        .ok_or("missing directory identity")?;
    fs::rename(&destination, &old)?;
    fs::create_dir(&destination)?;
    let mut request = context();
    request.destination_guard = Some((destination_uri, identity));
    let result = LocalBackend
        .rename(&uri(&source)?, &uri(&destination.join("source"))?, RenameFlags::NoReplace, request)
        .await;
    assert!(
        matches!(result, Err(VfsError::DestinationChanged { .. })),
        "a replaced destination parent must fail DestinationChanged: {result:?}"
    );
    assert_eq!(fs::read(&source)?, b"source", "the source must survive the refusal");
    hics_fm_test_fs::assert_absent!(
        destination.join("source"),
        "nothing may be written into the replacement parent"
    );
    hics_fm_test_fs::assert_absent!(
        old.join("source"),
        "nothing may be written into the old parent"
    );
    Ok(())
}

#[tokio::test]
async fn canonical_equivalence_never_rewrites_a_destination()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("original");
    let composed = dir.path().join("ёж.txt");
    let decomposed = dir.path().join("е\u{308}ж.txt");
    fs::write(&source, b"changed name")?;
    fs::write(&composed, b"existing")?;
    let inode = source.metadata()?.ino();
    LocalBackend
        .rename(&uri(&source)?, &uri(&decomposed)?, RenameFlags::NoReplace, context())
        .await?;
    assert_eq!(decomposed.metadata()?.ino(), inode);
    assert_eq!(fs::read(&composed)?, b"existing");
    assert_eq!(fs::read(&decomposed)?, b"changed name");
    let names = fs::read_dir(dir.path())?
        .map(|entry| entry.map(|e| e.file_name()))
        .collect::<Result<std::collections::BTreeSet<_>, _>>()?;
    assert_eq!(
        names,
        [
            composed.file_name().ok_or("NFC")?.to_owned(),
            decomposed.file_name().ok_or("NFD")?.to_owned()
        ]
        .into()
    );
    Ok(())
}
