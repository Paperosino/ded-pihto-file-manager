//! Test only in the private mount namespace of qa/mounted-mkdir/run.sh.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_ops::{Journal, Limits, Mutation, OperationEngine, OperationError};
use hics_fm_vfs::{CopyPause, Follow, OpContext, PauseStatus, StatSync, VfsBackend, VfsError};
use std::{
    os::unix::ffi::OsStrExt,
    process::ExitCode,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::time::{sleep, timeout};

fn main() -> ExitCode {
    if let Some(code) = hics_fm_backend_local::mounted_read_with_fields(Some(tree_size::fields)) {
        return code;
    }
    std::process::Termination::report(run())
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(exercise())
}

#[path = "mounted_mkdir/direct.rs"]
mod direct;
#[path = "mounted_mkdir/tree_size.rs"]
mod tree_size;

async fn exercise() -> Result<(), Box<dyn std::error::Error>> {
    links(true).await?;
    activation().await?;
    receipt().await?;
    transfer().await?;
    direct::exercise().await?;
    tree_size::exercise().await?;
    for op in ["mode", "acls", "meta"] {
        access(op).await?;
    }
    links(false).await?;
    verify(false).await?;
    verify(true).await?;
    verify_rename().await?;
    verify_remove(false).await?;
    verify_remove(true).await?;
    directories(false).await?;
    directories(true).await
}

async fn verify(file: bool) -> Result<(), Box<dyn std::error::Error>> {
    let (prefix, operation, kind) =
        if file { ("file-", "create-file", "file") } else { ("", "mkdir", "directory") };
    let base = std::path::PathBuf::from(std::env::args_os().nth(1).ok_or("missing fixture")?);
    if !base.is_absolute() {
        return Err("absolute fixture required".into());
    }
    let mount = base.join("mount");
    let parent = Uri::from_absolute_bytes(mount.as_os_str().as_bytes())?;
    if hics_fm_vfs::mounts::listing_kind(&parent).await
        != Some(hics_fm_vfs::mounts::MountedKind::Fuse)
    {
        return Err("requires private FUSE fixture".into());
    }
    let cx = || OpContext::new(DirGeneration(1));
    let expected = LocalBackend
        .stat(&parent, Follow::NoFollow, StatSync::Refresh, cx())
        .await?
        .local_identity
        .ok_or("no mount identity")?;
    let target = |name: &str| Uri::from_absolute_bytes(mount.join(name).as_os_str().as_bytes());
    let pause = Arc::new(CopyPause::default());
    pause.request(true);
    let mut before = cx();
    before.copy_pause = Some(pause.clone());
    let before_name = format!("{prefix}before");
    let path = target(&before_name)?;
    let mut pending = if file {
        LocalBackend.create_file_checked(&path, 0o600, expected, before.child())
    } else {
        LocalBackend.mkdir_checked(&path, 0o700, expected, before.child())
    };
    timeout(Duration::from_secs(3), async {
        while pause.status() != PauseStatus::Paused {
            tokio::select! {
                result=&mut pending=>return Err(format!("early {operation} {result:?}")),
                ()=sleep(Duration::from_millis(10))=>{}
            }
        }
        Ok::<_, String>(())
    })
    .await??;
    before.cancellation.cancel();
    assert!(matches!(pending.await, Err(VfsError::Cancelled)), "pause cancellation not honoured");
    assert!(
        !base.join("backing").join(before_name).try_exists()?,
        "cancelled {operation} published"
    );
    println!("PASS {operation} cancelled after parent check before authorisation");
    for name in ["success", "sync-error", "cancel", "timeout"]
        .into_iter()
        .chain(file.then_some("parent-sync"))
    {
        let leaf = format!("{prefix}{name}");
        let journal = base.join(&leaf).join("undo.jsonl");
        let engine =
            OperationEngine::open(journal.clone(), Arc::new(LocalBackend), Limits::default())
                .await?;
        let mut context = cx();
        if name == "timeout" {
            context.deadline = Some(Instant::now() + Duration::from_secs(2));
        }
        let mut request = Box::pin(engine.execute(
            if file {
                Mutation::CreateFileChecked {
                    target: target(&leaf)?,
                    mode: 0o600,
                    expected_parent: expected,
                }
            } else {
                Mutation::MkdirChecked {
                    target: target(&leaf)?,
                    mode: 0o700,
                    expected_parent: expected,
                }
            },
            context.child(),
        ));
        let backing = base.join("backing").join(&leaf);
        let delayed = matches!(name, "cancel" | "timeout");
        if delayed {
            timeout(Duration::from_secs(2), async {
                while !backing.try_exists().map_err(|e| e.to_string())? {
                    tokio::select! {
                        result=&mut request=>return Err(format!("early {name}: {result:?}")),
                        ()=sleep(Duration::from_millis(10))=>{}
                    }
                }
                Ok::<_, String>(())
            })
            .await??;
            if name == "cancel" {
                context.cancellation.cancel();
            }
        }
        let result = timeout(Duration::from_secs(4), request).await?;
        if delayed {
            std::fs::write(base.join("backing").join(format!("release-{leaf}")), b"ok")?;
        }
        timeout(Duration::from_secs(2), async {
            while children()? {
                sleep(Duration::from_millis(10)).await;
            }
            Ok::<_, std::io::Error>(())
        })
        .await??;
        if name == "parent-sync" {
            assert!(
                base.join("backing/parent-sync-refused").is_file(),
                "missing ordered sync calls"
            );
        }
        let metadata = backing.symlink_metadata()?;
        if file {
            assert!(metadata.is_file(), "wrong backing type for {leaf}");
            assert_eq!(metadata.len(), 0, "unexpected bytes for {leaf}");
        } else {
            assert!(metadata.is_dir(), "missing backing directory {leaf}");
        }
        if name == "success" {
            result?;
        } else {
            assert!(
                matches!(result, Err(OperationError::Uncertain { .. })),
                "unexpected {name}: {result:?}"
            );
        }
        drop(engine);
        let history = Journal::open(&journal, Limits::default())?;
        let rows = std::fs::read_to_string(&journal)?;
        let first: hics_fm_ops::Event =
            serde_json::from_str(rows.lines().next().ok_or("missing begin")?)?;
        let expected_state = if name == "success" {
            hics_fm_ops::State::Committed
        } else {
            hics_fm_ops::State::Pending
        };
        assert_eq!(
            history.state(first.op),
            Some(expected_state),
            "wrong terminal state for {name}"
        );
        assert_eq!(
            history.unresolved().count(),
            usize::from(name != "success"),
            "wrong journal outcome {name}"
        );
        println!("PASS {operation} {name} backing {kind} and reopened journal");
    }
    Ok(())
}

fn children() -> std::io::Result<bool> {
    for task in std::fs::read_dir("/proc/self/task")? {
        match std::fs::read_to_string(task?.path().join("children")) {
            Ok(pids) if !pids.trim().is_empty() => return Ok(true),
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {},
        }
    }
    Ok(false)
}

async fn verify_rename() -> Result<(), Box<dyn std::error::Error>> {
    let base = std::path::PathBuf::from(std::env::args_os().nth(1).ok_or("missing fixture")?);
    if !base.is_absolute() {
        return Err("absolute fixture required".into());
    }
    let mount = base.join("mount");
    let parent = Uri::from_absolute_bytes(mount.as_os_str().as_bytes())?;
    if hics_fm_vfs::mounts::listing_kind(&parent).await
        != Some(hics_fm_vfs::mounts::MountedKind::Fuse)
    {
        return Err("requires private FUSE fixture".into());
    }
    let cx = || OpContext::new(DirGeneration(1));
    let expected = LocalBackend
        .stat(&parent, Follow::NoFollow, StatSync::Refresh, cx())
        .await?
        .local_identity
        .ok_or("no mount identity")?;
    let target = |name: &str| Uri::from_absolute_bytes(mount.join(name).as_os_str().as_bytes());

    for name in ["before", "swap", "occupied", "success", "cancel", "timeout"] {
        let leaf = format!("dst-{name}");
        let source_name = format!("src-{name}");
        let original = base.join("backing").join(&source_name);
        let backing = base.join("backing").join(&leaf);
        std::fs::write(&original, b"original")?;
        let src = target(&source_name)?;
        let dst = target(&leaf)?;
        let id = LocalBackend
            .stat(&src, Follow::NoFollow, StatSync::Refresh, cx())
            .await?
            .local_identity
            .ok_or("no source identity")?;
        let mut context = cx();
        context.rename_source_guard = Some((parent.clone(), expected));
        context.destination_guard = Some((parent.clone(), expected));
        if name == "occupied" {
            std::fs::write(&backing, b"keep")?;
            let result =
                LocalBackend.rename(&src, &dst, hics_fm_vfs::RenameFlags::NoReplace, context).await;
            assert!(
                matches!(result,Err(VfsError::Io{source,..}) if source.kind()==std::io::ErrorKind::AlreadyExists)
            );
            assert_eq!(std::fs::read(&backing)?, b"keep");
            assert_eq!(std::fs::read(&original)?, b"original");
            println!("PASS rename occupied preserved both files");
            continue;
        }
        if matches!(name, "before" | "swap") {
            let pause = Arc::new(CopyPause::default());
            pause.request(true);
            context.copy_pause = Some(pause.clone());
            let mut pending = LocalBackend.rename(
                &src,
                &dst,
                hics_fm_vfs::RenameFlags::NoReplaceChecked { expected_source: id },
                context.child(),
            );
            timeout(Duration::from_secs(3), async {
                while pause.status() != PauseStatus::Paused {
                    tokio::select! {
                        result=&mut pending=>return Err(format!("early rename {result:?}")),
                        ()=sleep(Duration::from_millis(10))=>{}
                    }
                }
                Ok::<_, String>(())
            })
            .await??;

            if name == "before" {
                context.cancellation.cancel();
                assert!(matches!(pending.await, Err(VfsError::Cancelled)));
                assert_eq!(std::fs::read(&original)?, b"original");
            } else {
                let saved = base.join("backing/saved");
                std::fs::rename(&original, &saved)?;
                std::fs::write(&original, b"replacement")?;
                pause.request(false);
                let result = pending.await;
                assert!(matches!(result, Err(VfsError::SourceChanged { .. })), "swap {result:?}");
                assert_eq!(std::fs::read(saved)?, b"original");
                assert_eq!(std::fs::read(&original)?, b"replacement");
            }
            assert!(!backing.try_exists()?);
            println!("PASS rename {name} no publication");
            continue;
        }
        let mutation = Mutation::Rename { source: src, target: dst, expected_source: Some(id) };
        journal_check(&base, &leaf, name, context, mutation).await?;
        assert!(!original.try_exists()?);
        assert_eq!(std::fs::read(&backing)?, b"original");
        println!("PASS rename {name} backing bytes and reopened journal");
    }
    Ok(())
}

async fn journal_check(
    base: &std::path::Path,
    leaf: &str,
    name: &str,
    mut context: OpContext,
    mutation: Mutation,
) -> Result<(), Box<dyn std::error::Error>> {
    let removing = matches!(
        &mutation,
        Mutation::Trash { .. }
            | Mutation::DeletePermanent { .. }
            | Mutation::RemoveEmptyDirectory { .. }
    );
    let backing = base.join("backing").join(leaf);
    let journal = base.join(leaf).join("undo.jsonl");
    let engine =
        OperationEngine::open(journal.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    if name == "timeout" {
        context.deadline = Some(Instant::now() + Duration::from_secs(2));
    }
    let mut request = Box::pin(engine.execute(mutation, context.child()));
    let delayed = matches!(name, "cancel" | "timeout");
    if delayed {
        timeout(Duration::from_secs(2), async {
            // A dangling link is already published. Only ENOENT proves absence.
            let present = || match backing.symlink_metadata() {
                Ok(_) => Ok(true),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
                Err(e) => Err(e.to_string()),
            };
            while present()? == removing {
                tokio::select! {
                    result=&mut request=>return Err(format!("early {name}: {result:?}")),
                    ()=sleep(Duration::from_millis(10))=>{}
                }
            }
            Ok::<_, String>(())
        })
        .await??;
        if name == "cancel" {
            context.cancellation.cancel();
        }
    }
    let result = timeout(Duration::from_secs(4), request).await?;
    if delayed {
        std::fs::write(base.join("backing").join(format!("release-{leaf}")), b"ok")?;
    }
    timeout(Duration::from_secs(2), async {
        while children()? {
            sleep(Duration::from_millis(10)).await;
        }
        Ok::<_, std::io::Error>(())
    })
    .await??;

    if name == "success" {
        result?;
    } else {
        assert!(
            matches!(result, Err(OperationError::Uncertain { .. })),
            "unexpected {name}: {result:?}"
        );
    }
    drop(engine);
    let history = Journal::open(&journal, Limits::default())?;
    let rows = std::fs::read_to_string(&journal)?;
    let first: hics_fm_ops::Event =
        serde_json::from_str(rows.lines().next().ok_or("missing begin")?)?;
    let expected_state =
        if name == "success" { hics_fm_ops::State::Committed } else { hics_fm_ops::State::Pending };
    assert_eq!(history.state(first.op), Some(expected_state), "wrong terminal state for {name}");
    assert_eq!(
        history.unresolved().count(),
        usize::from(name != "success"),
        "wrong journal outcome {name}"
    );

    Ok(())
}

async fn verify_remove(directory: bool) -> Result<(), Box<dyn std::error::Error>> {
    let base = std::path::PathBuf::from(std::env::args_os().nth(1).ok_or("missing fixture")?);
    if !base.is_absolute() {
        return Err("absolute fixture required".into());
    }
    let mount = base.join("mount");
    let parent = Uri::from_absolute_bytes(mount.as_os_str().as_bytes())?;
    if hics_fm_vfs::mounts::listing_kind(&parent).await
        != Some(hics_fm_vfs::mounts::MountedKind::Fuse)
    {
        return Err("requires private FUSE fixture".into());
    }
    let cx = || OpContext::new(DirGeneration(1));
    let expected = LocalBackend
        .stat(&parent, Follow::NoFollow, StatSync::Refresh, cx())
        .await?
        .local_identity
        .ok_or("no mount identity")?;
    let target = |name: &str| Uri::from_absolute_bytes(mount.join(name).as_os_str().as_bytes());

    let (prefix, operation) = if directory { ("dir", "rmdir") } else { ("del", "unlink") };
    for name in ["before", "swap", "late", "success", "cancel", "timeout"] {
        let leaf = format!("{prefix}-{name}");
        let backing = base.join("backing").join(&leaf);
        let create = || {
            if directory { std::fs::create_dir(&backing) } else { std::fs::write(&backing, b"") }
        };
        create()?;
        let src = target(&leaf)?;
        let id = LocalBackend
            .stat(&src, Follow::NoFollow, StatSync::Refresh, cx())
            .await?
            .local_identity
            .ok_or("no victim identity")?;
        let mut context = cx();
        context.creation_parent = Some(expected);
        if matches!(name, "before" | "swap" | "late") {
            let pause = Arc::new(CopyPause::default());
            pause.request(true);
            context.copy_pause = Some(pause.clone());
            let mut pending = if directory {
                LocalBackend.rmdir_checked(&src, id, context.child())
            } else {
                LocalBackend.unlink_checked(&src, id, context.child())
            };
            timeout(Duration::from_secs(3), async {
                while pause.status() != PauseStatus::Paused {
                    tokio::select! {
                        result=&mut pending=>return Err(format!("early {operation} {result:?}")),
                        ()=sleep(Duration::from_millis(10))=>{}
                    }
                }
                Ok::<_, String>(())
            })
            .await??;

            use std::os::unix::fs::MetadataExt;
            let old = backing.metadata()?.ino();
            if name == "before" {
                context.cancellation.cancel();
                assert!(matches!(pending.await, Err(VfsError::Cancelled)));
                assert_eq!(backing.metadata()?.ino(), old);
            } else if name == "swap" {
                let saved = base.join(format!("saved-{prefix}"));
                std::fs::rename(&backing, &saved)?;
                create()?;
                let replacement = backing.metadata()?.ino();
                pause.request(false);
                assert!(matches!(pending.await, Err(VfsError::SourceChanged { .. })));
                assert_eq!(saved.metadata()?.ino(), old);
                assert_eq!(backing.metadata()?.ino(), replacement);
            } else {
                let path = if directory { backing.join("child") } else { backing.clone() };
                std::fs::write(&path, b"late data")?;
                pause.request(false);
                let result = pending.await;
                if directory {
                    assert!(
                        matches!(result,Err(VfsError::Io{source,..}) if source.kind()==std::io::ErrorKind::DirectoryNotEmpty)
                    );
                } else {
                    assert!(matches!(result, Err(VfsError::SourceChanged { .. })));
                }
                assert_eq!(std::fs::read(path)?, b"late data");
            }
            println!("PASS {operation} {name} protected");
            continue;
        }
        let mutation = if directory {
            Mutation::RemoveEmptyDirectory { source: src, expected: id }
        } else {
            Mutation::DeletePermanent { source: src, expected: id }
        };
        journal_check(&base, &leaf, name, context, mutation).await?;
        assert!(!backing.try_exists()?);
        println!("PASS {operation} {name} absent and reopened journal");
    }
    Ok(())
}

async fn directories(tree: bool) -> Result<(), Box<dyn std::error::Error>> {
    let base = std::path::PathBuf::from(std::env::args_os().nth(1).ok_or("missing fixture")?);
    let backing = base.join("backing");
    let mount = base.join("mount");
    let parent = Uri::from_absolute_bytes(mount.as_os_str().as_bytes())?;
    let cx = || OpContext::new(DirGeneration(1));
    let root = LocalBackend
        .stat(&parent, Follow::NoFollow, StatSync::Refresh, cx())
        .await?
        .local_identity
        .ok_or("no mount identity")?;
    let mut other = root;
    other.inode = u64::MAX;
    other.device_major = u32::MAX;
    let op = if tree { "tree" } else { "sync" };
    for name in ["ok", "swap", "cancel", "timeout"] {
        let leaf = format!("{op}-{name}");
        let path = backing.join(&leaf);
        std::fs::create_dir(&path)?;
        let uri = Uri::from_absolute_bytes(mount.join(&leaf).as_os_str().as_bytes())?;
        let id = LocalBackend
            .stat(&uri, Follow::NoFollow, StatSync::Refresh, cx())
            .await?
            .local_identity
            .ok_or("no directory identity")?;
        let armed = backing.join("armed");
        if tree {
            std::fs::write(&armed, b"armed")?;
        }
        let marker = backing.join(format!("entered-{leaf}"));
        let mut context = cx();
        if name == "timeout" {
            context.deadline = Some(Instant::now() + Duration::from_secs(2));
        }
        let mut work = if tree {
            LocalBackend.check_tree_destination(&uri, id, vec![other], context.child())
        } else {
            LocalBackend.sync_directory(&uri, id, context.child())
        };
        if name != "ok" {
            timeout(Duration::from_secs(2), async {
                while !marker.is_file() {
                    tokio::select! {
                        result=&mut work=>return Err(format!("early {leaf}: {result:?}")),
                        ()=sleep(Duration::from_millis(10))=>{}
                    }
                }
                Ok::<_, String>(())
            })
            .await??;
            if name == "cancel" {
                context.cancellation.cancel();
            }
            if name == "swap" {
                std::fs::rename(&path, backing.join(format!("old-{leaf}")))?;
                std::fs::create_dir(&path)?;
                std::fs::write(backing.join(format!("release-{leaf}")), b"continue")?;
            }
        }
        let result = timeout(Duration::from_secs(4), work).await?;
        if matches!(name, "cancel" | "timeout") {
            std::fs::write(backing.join(format!("release-{leaf}")), b"continue")?;
        }
        assert!(marker.is_file(), "wrong worker for {leaf}");
        match name {
            "ok" => result?,
            "swap" => assert!(
                matches!(result, Err(VfsError::DestinationChanged { .. })),
                "{leaf} {result:?}"
            ),
            "cancel" => assert!(matches!(result, Err(VfsError::Cancelled)), "{leaf} {result:?}"),
            _ => assert!(matches!(result, Err(VfsError::Timeout)), "{leaf} {result:?}"),
        }
        if name == "ok" {
            let wrong = if tree {
                LocalBackend.check_tree_destination(&uri, root, vec![other], cx()).await
            } else {
                LocalBackend.sync_directory(&uri, root, cx()).await
            };
            assert!(
                matches!(wrong, Err(VfsError::DestinationChanged { .. })),
                "wrong identity {wrong:?}"
            );
            if tree {
                let mut sources = vec![other; 1_000_000];
                for (id, inode) in sources.iter_mut().zip(1_u64..) {
                    id.inode = inode;
                }
                *sources.last_mut().ok_or("empty sources")? = root;
                let forbidden = LocalBackend.check_tree_destination(&uri, id, sources, cx()).await;
                assert!(
                    matches!(forbidden, Err(VfsError::DestinationInsideSource { .. })),
                    "missed ancestor {forbidden:?}"
                );
                println!("PASS tree million last forbidden ancestor");
            }
        }
        timeout(Duration::from_secs(2), async {
            while children()? {
                sleep(Duration::from_millis(10)).await;
            }
            Ok::<_, std::io::Error>(())
        })
        .await??;
        if tree {
            std::fs::remove_file(armed)?;
        }
        println!("PASS directory {op} {name} worker and result");
    }
    Ok(())
}

async fn links(hard: bool) -> Result<(), Box<dyn std::error::Error>> {
    let base = std::path::PathBuf::from(std::env::args_os().nth(1).ok_or("missing fixture")?);
    if !base.is_absolute() {
        return Err("absolute fixture required".into());
    }
    let mount = base.join("mount");
    let parent = Uri::from_absolute_bytes(mount.as_os_str().as_bytes())?;
    if hics_fm_vfs::mounts::listing_kind(&parent).await
        != Some(hics_fm_vfs::mounts::MountedKind::Fuse)
    {
        return Err("requires private FUSE fixture".into());
    }
    let cx = || OpContext::new(DirGeneration(1));
    let expected = LocalBackend
        .stat(&parent, Follow::NoFollow, StatSync::Refresh, cx())
        .await?
        .local_identity
        .ok_or("no mount identity")?;
    let target = |name: &str| Uri::from_absolute_bytes(mount.join(name).as_os_str().as_bytes());

    use hics_fm_vfs::SymlinkCopyOptions;
    use std::os::unix::fs::{MetadataExt, symlink};
    let op = if hard { "hard" } else { "soft" };
    let name_src = format!("{op}-source");
    let source = target(&name_src)?;
    let source_path = base.join("backing").join(&name_src);
    let literal = std::ffi::OsStr::from_bytes(b"absent-\xff");
    let create = || {
        if hard {
            std::fs::write(&source_path, b"original")
        } else {
            symlink(literal, &source_path)
        }
    };
    create()?;
    for name in ["before", "swap", "occupied", "success", "sync-error", "cancel", "timeout"] {
        let leaf = format!("{op}-{name}");
        let dst = target(&leaf)?;
        let backing = base.join("backing").join(&leaf);
        let meta = LocalBackend.stat(&source, Follow::NoFollow, StatSync::Refresh, cx()).await?;
        let id = meta.local_identity.ok_or("no source identity")?;
        let mut options = SymlinkCopyOptions::literal(id, expected);
        options.source_ctime = meta.ctime;
        let mut context = cx();
        if matches!(name, "before" | "swap" | "occupied") {
            let pause = Arc::new(CopyPause::default());
            pause.request(true);
            context.copy_pause = Some(pause.clone());
            let mut work = Box::pin(async {
                if hard {
                    LocalBackend
                        .hard_link(&source, &dst, id, expected, context.child())
                        .await
                        .map(|_| ())
                } else {
                    LocalBackend
                        .copy_symlink(&source, &dst, options, context.child())
                        .await
                        .map(|_| ())
                }
            });
            timeout(Duration::from_secs(3), async {
                while pause.status() != PauseStatus::Paused {
                    tokio::select! {
                        result=&mut work=>return Err(format!("early {leaf} {result:?}")),
                        ()=sleep(Duration::from_millis(10))=>{}
                    }
                }
                Ok::<_, String>(())
            })
            .await??;
            if name == "occupied" {
                std::fs::write(&backing, b"competitor")?;
                pause.request(false);
                let result = work.await;
                assert!(
                    matches!(result,Err(VfsError::Io{source,..}) if source.kind()==std::io::ErrorKind::AlreadyExists)
                );
                assert_eq!(std::fs::read(&backing)?, b"competitor");
            } else {
                if name == "before" {
                    context.cancellation.cancel();
                    assert!(matches!(work.await, Err(VfsError::Cancelled)));
                } else {
                    std::fs::rename(&source_path, base.join(format!("old-{op}")))?;
                    create()?;
                    pause.request(false);
                    let result = work.await;
                    assert!(
                        matches!(result, Err(VfsError::SourceChanged { .. })),
                        "{leaf} {result:?}"
                    );
                }
                assert!(
                    matches!(backing.symlink_metadata(),Err(e) if e.kind()==std::io::ErrorKind::NotFound)
                );
            }
            println!("PASS link {op} {name} protected");
            continue;
        }
        let marker = base.join("backing/refuse-link-sync");
        if name == "sync-error" {
            std::fs::write(&marker, b"refuse")?;
        }
        let mutation = if hard {
            Mutation::Hardlink {
                source: source.clone(),
                target: dst,
                expected_source: id,
                expected_parent: expected,
            }
        } else {
            Mutation::CopySymlink { source: source.clone(), target: dst, options }
        };
        journal_check(&base, &leaf, name, context, mutation).await?;
        if name == "sync-error" {
            std::fs::remove_file(marker)?;
        }
        let original = source_path.symlink_metadata()?.ino();
        if hard {
            assert_eq!(original, backing.symlink_metadata()?.ino());
            assert_eq!(std::fs::read(&backing)?, b"original");
        } else {
            assert_ne!(original, backing.symlink_metadata()?.ino());
            assert_eq!(std::fs::read_link(&backing)?.as_os_str(), literal);
        }
        println!("PASS link {op} {name} inode and reopened journal");
    }
    Ok(())
}

async fn access(op: &str) -> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_vfs::{AclEntry, AclKind};
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let base = std::path::PathBuf::from(std::env::args_os().nth(1).ok_or("missing fixture")?);
    let acl = op == "acls";
    let directory = op == "meta";
    let initial = if directory { 0o700 } else { 0o600 };
    let final_mode = if directory { 0o750 } else { 0o640 };
    let src = base.join("backing/meta-source");
    let source = Uri::from_absolute_bytes(base.join("mount/meta-source").as_os_str().as_bytes())?;
    if directory {
        std::fs::create_dir(&src)?;
    }
    let entries = |group| {
        vec![
            AclEntry { tag: 1, id: None, permissions: 6 },
            AclEntry { tag: 4, id: None, permissions: group },
            AclEntry { tag: 32, id: None, permissions: 0 },
        ]
    };
    for case in ["ok", "swap", "stale", "cancel", "readback"] {
        if case == "readback" && op == "mode" {
            continue;
        }
        let leaf = format!("{op}-{case}");
        let backing = base.join("backing").join(&leaf);
        let uri = Uri::from_absolute_bytes(base.join("mount").join(&leaf).as_os_str().as_bytes())?;
        if directory {
            std::fs::create_dir(&backing)?;
            std::fs::set_permissions(&src, std::fs::Permissions::from_mode(final_mode))?;
        } else {
            std::fs::write(&backing, b"original")?;
        }
        let chmod =
            |bits| std::fs::set_permissions(&backing, std::fs::Permissions::from_mode(bits));
        chmod(initial)?;
        let mut cx = OpContext::new(DirGeneration(1));
        let id = LocalBackend
            .stat(&uri, Follow::NoFollow, StatSync::Refresh, cx.child())
            .await?
            .local_identity
            .ok_or("no id")?;
        let policy = if directory {
            let stat =
                LocalBackend.stat(&source, Follow::NoFollow, StatSync::Refresh, cx.child()).await?;
            let mut options = hics_fm_vfs::CopyFileOptions::private_data();
            options.preserve_mode = true;
            options.strict_durability = true;
            Some(hics_fm_vfs::DirectoryMetadataOptions::from_source(&stat, id, options)?)
        } else {
            None
        };
        let pause = Arc::new(CopyPause::default());
        pause.request(true);
        cx.copy_pause = Some(pause.clone());
        let mut work = Box::pin(async {
            if let Some(policy) = policy {
                LocalBackend
                    .set_directory_metadata(&source, &uri, policy, cx.child())
                    .await
                    .map(|r| assert!(id.matches_observation(r.identity), "wrong receipt"))
            } else if acl {
                LocalBackend
                    .set_acl_checked(&uri, id, AclKind::Access, entries(0), entries(4), cx.child())
                    .await
                    .map(|result| assert_eq!(result.entries.as_ref(), entries(4)))
            } else {
                LocalBackend
                    .set_mode_checked(&uri, id, 0o600, 0o640, false, cx.child())
                    .await
                    .map(|_| ())
            }
        });
        timeout(Duration::from_secs(3), async {
            while pause.status() != PauseStatus::Paused {
                tokio::select! {
                    result=&mut work=>return Err(format!("early {leaf} {result:?}")),
                    ()=sleep(Duration::from_millis(10))=>{}
                }
            }
            Ok::<_, String>(())
        })
        .await??;
        let mode = || backing.metadata().map(|m| m.mode() & 0o777);
        assert_eq!(mode()?, initial, "premature {leaf}");
        let old = backing.with_extension("old");
        if case == "swap" {
            std::fs::rename(&backing, &old)?;
            if directory {
                std::fs::create_dir(&backing)?;
            } else {
                std::fs::write(&backing, b"replacement")?;
            }
            chmod(initial)?;
        } else if case == "stale" {
            if directory {
                std::fs::create_dir(src.join("changed"))?;
            } else {
                chmod(0o604)?;
            }
        }
        pause.request(false);
        if case == "cancel" {
            timeout(Duration::from_secs(3),async {
                while mode()?!=final_mode {
                    tokio::select!{
                        result=&mut work=>return Err(format!("unexpected {leaf} {result:?}").into()),
                        ()=sleep(Duration::from_millis(10))=>{}
                    }
                }
                Ok::<_,Box<dyn std::error::Error>>(())
            }).await??;
            cx.cancellation.cancel();
        }
        let result = timeout(Duration::from_secs(3), work).await?;
        if case == "cancel" {
            std::fs::write(base.join("backing").join(format!("release-{leaf}")), b"")?;
            assert!(matches!(result, Err(VfsError::Io { .. })), "{leaf} {result:?}");
        } else if case == "readback" {
            assert!(matches!(result, Err(VfsError::Published { .. })), "{leaf} {result:?}");
        } else if case == "swap" || case == "stale" {
            if directory && case == "swap" {
                assert!(
                    matches!(result, Err(VfsError::DestinationChanged { .. })),
                    "{leaf} {result:?}"
                );
            } else {
                assert!(matches!(result, Err(VfsError::SourceChanged { .. })), "{leaf} {result:?}");
            }
            if case == "swap" {
                assert_eq!(old.metadata()?.mode() & 0o777, initial);
            }
        } else {
            result?;
        }
        assert_eq!(
            mode()?,
            match case {
                "swap" => initial,
                "stale" if directory => initial,
                "stale" => 0o604,
                _ => final_mode,
            },
            "{leaf}"
        );
    }
    println!("PASS mounted {op} edits with approval, swap, stale and late cancellation");
    Ok(())
}

async fn activation() -> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_vfs::{CopyFileOptions, LocalIdentity};
    let base = std::path::PathBuf::from(std::env::args_os().nth(1).ok_or("missing fixture")?);
    let backing = base.join("backing");
    let local = base.join("local-copy");
    let local_uri = Uri::from_absolute_bytes(local.as_os_str().as_bytes())?;
    let cx = || OpContext::new(DirGeneration(1));
    for name in [
        "open-cancel",
        "choose-timeout",
        "pin-cancel",
        "source-timeout",
        "parent-cancel",
        "grant-cancel",
    ] {
        let path = base.join("mount").join(name);
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        let mut context = cx();
        let mut policy = CopyFileOptions::private_data();
        if name == "parent-cancel" {
            std::fs::create_dir(backing.join(name))?;
            policy.expected_target_parent = Some(LocalIdentity {
                device_major: 0,
                device_minor: 0,
                inode: 1,
                mount_id: None,
                birth: None,
            });
        } else {
            std::fs::write(backing.join(name), b"original")?;
        }
        if name == "grant-cancel" {
            let (grant, _) = LocalBackend.pin_document(uri.clone(), cx()).await?;
            context.portal_sources =
                Some(Arc::new(std::collections::HashMap::from([(uri.clone(), grant)])));
            std::fs::write(backing.join("grant-ready"), b"")?;
        }
        let marker = backing.join(format!("entered-{name}"));
        let expires = name.ends_with("timeout");
        context.deadline = Some(Instant::now() + Duration::from_secs(if expires { 2 } else { 6 }));
        let mut work = Box::pin(async {
            match name {
                "open-cancel" => LocalBackend.prepare_open(&uri, context.child()).await.map(|_| ()),
                "choose-timeout" => {
                    LocalBackend.prepare_external_file(&uri, context.child()).await.map(|_| ())
                },
                "pin-cancel" => {
                    LocalBackend.pin_document(uri.clone(), context.child()).await.map(|_| ())
                },
                "parent-cancel" => LocalBackend
                    .copy_file(
                        &local_uri,
                        &uri.join(b"item").map_err(|e| VfsError::InvalidInput(e.to_string()))?,
                        policy,
                        context.child(),
                    )
                    .await
                    .map(|_| ()),
                _ => LocalBackend
                    .copy_file(&uri, &local_uri, policy, context.child())
                    .await
                    .map(|_| ()),
            }
        });
        timeout(Duration::from_secs(3), async {
            while !marker.try_exists()? {
                tokio::select! {
                    result=&mut work=>return Err(format!("early {name} {result:?}").into()),
                    ()=sleep(Duration::from_millis(10))=>{}
                }
            }
            Ok::<_, Box<dyn std::error::Error>>(())
        })
        .await??;
        let home = Uri::from_absolute_bytes(base.as_os_str().as_bytes())?;
        let ready =
            timeout(Duration::from_secs(1), LocalBackend.prepare_open(&home, cx())).await??;
        assert!(
            matches!(ready, hics_fm_backend_local::PreparedOpen::Directory(_)),
            "local folder unavailable"
        );
        if !expires {
            context.cancellation.cancel();
        }
        let result = timeout(Duration::from_secs(if expires { 3 } else { 1 }), work).await;
        std::fs::write(backing.join(format!("release-{name}")), b"")?;
        let result = result?;
        assert!(
            matches!(
                (expires, &result),
                (true, Err(VfsError::Timeout)) | (false, Err(VfsError::Cancelled))
            ),
            "{name} {result:?}"
        );
        assert!(
            !local.try_exists()? && !backing.join("parent-cancel/item").try_exists()?,
            "unexpected publication"
        );
        println!("PASS activation {name} isolated and local folder ready");
    }
    Ok(())
}

async fn transfer() -> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_vfs::{CopyFileOptions, CopyProgress, CopyStage};
    use std::os::unix::fs::MetadataExt;
    let base = std::path::PathBuf::from(std::env::args_os().nth(1).ok_or("missing fixture")?);
    let backing = base.join("backing");
    let uri = |path: &std::path::Path| Uri::from_absolute_bytes(path.as_os_str().as_bytes());
    let fresh = || OpContext::new(DirGeneration(1));
    let bytes = vec![0x47; 524_299];
    let size = u64::try_from(bytes.len())?;
    for case in ["ok", "grant", "pause", "cancel", "timeout", "conflict", "batch", "swap"] {
        let name = format!("copy-{case}");
        std::fs::write(backing.join(&name), &bytes)?;
        let from = uri(&base.join("mount").join(&name))?;
        let parent = base.join(format!("destination-{case}"));
        std::fs::create_dir(&parent)?;
        let path = parent.join("received");
        let to = uri(&path)?;
        let mut cx = fresh();
        let progress = Arc::new(CopyProgress::default());
        cx.copy_progress = Some(progress.clone());
        let pause = Arc::new(CopyPause::default());
        cx.copy_pause = Some(pause.clone());
        let mut options = CopyFileOptions::private_data();
        options.reflink = false;
        options.preserve_sparse = false;
        options.strict_durability = true;
        options.expected_target_parent = LocalBackend
            .stat(&uri(&parent)?, Follow::NoFollow, StatSync::Refresh, fresh())
            .await?
            .local_identity;
        let (pin, id) = LocalBackend.pin_document(from.clone(), fresh()).await?;
        options.expected_source = Some(id);
        if case == "grant" {
            cx.portal_sources =
                Some(Arc::new(std::collections::HashMap::from([(from.clone(), pin)])));
        }
        if case == "batch" {
            let mut batch = fresh();
            batch.batch_directory = Some((uri(&parent)?, Arc::new(std::fs::File::open(&parent)?)));
            let first = parent.join("first");
            let requests = [(uri(&backing.join(&name))?, uri(&first)?), (from.clone(), to.clone())];
            let results = LocalBackend.copy_private_window(&requests, batch.child()).await?;
            assert!(
                results.is_empty() && !first.try_exists()? && !path.try_exists()?,
                "partially executed mixed window"
            );
            cx.batch_directory = batch.batch_directory;
        }
        let marker = backing.join(format!("entered-{name}"));
        let release = backing.join(format!("release-{name}"));
        cx.deadline =
            Some(Instant::now() + Duration::from_secs(if case == "timeout" { 2 } else { 7 }));
        let mut work = LocalBackend.copy_file(&from, &to, options, cx.child());
        if case != "ok" {
            timeout(Duration::from_secs(3), async {
                while !marker.try_exists()? {
                    tokio::select! {
                        result=&mut work=>return Err(format!("early {name} {result:?}").into()),
                        ()=sleep(Duration::from_millis(10))=>{}
                    }
                }
                Ok::<_, Box<dyn std::error::Error>>(())
            })
            .await??;
            assert_eq!(progress.snapshot().total_bytes, Some(size));
            assert!(!path.try_exists()?, "{name} prematurely visible");
            match case {
                "cancel" => cx.cancellation.cancel(),
                "pause" | "swap" => pause.request(true),
                "conflict" => std::fs::write(&path, b"competitor")?,
                _ => {},
            }
            if !matches!(case, "cancel" | "timeout") {
                std::fs::write(&release, b"")?;
            }
            if matches!(case, "pause" | "swap") {
                timeout(Duration::from_secs(2), async {
                    while pause.status() != PauseStatus::Paused {
                        tokio::select! {
                            result=&mut work=>return Err(format!("unpaused {name} {result:?}")),
                            ()=sleep(Duration::from_millis(10))=>{}
                        }
                    }
                    Ok::<_, String>(())
                })
                .await??;
                assert!(!path.try_exists()?, "publication while paused");
                if case == "swap" {
                    std::fs::rename(&parent, base.join("displaced"))?;
                    std::fs::create_dir(&parent)?;
                }
                pause.request(false);
            }
        }
        let outcome =
            timeout(Duration::from_secs(if case == "cancel" { 1 } else { 4 }), work).await;
        if matches!(case, "cancel" | "timeout") {
            std::fs::write(&release, b"")?;
        }
        let result = outcome?;
        assert!(marker.try_exists()?, "missing copy process evidence");
        match case {
            "cancel" | "timeout" => {
                assert!(
                    matches!(
                        (case, &result),
                        ("cancel", Err(VfsError::Cancelled)) | ("timeout", Err(VfsError::Timeout))
                    ),
                    "{name}: {result:?}"
                );
                assert!(!path.try_exists()?, "stopped copy published");
            },
            "swap" => {
                assert!(
                    matches!(result, Err(VfsError::DestinationChanged { .. })),
                    "parent replacement {result:?}"
                );
                assert!(
                    !path.try_exists()? && !base.join("displaced/received").try_exists()?,
                    "published to replaced parent"
                );
            },
            "conflict" => {
                assert!(
                    matches!(result,Err(VfsError::Io{source,..}) if source.kind()==std::io::ErrorKind::AlreadyExists),
                    "lost collision"
                );
                assert_eq!(std::fs::read(&path)?, b"competitor");
            },
            _ => {
                let receipt = result?;
                assert_eq!(receipt.logical_bytes, size);
                assert_eq!(
                    receipt.published_identity.ok_or("no receipt")?.inode,
                    path.metadata()?.ino()
                );
                assert_eq!(std::fs::read(&path)?, bytes);
                let snapshot = progress.snapshot();
                assert_eq!(snapshot.logical_bytes, size);
                assert_eq!(snapshot.data_bytes, Some(size));
                assert_eq!(snapshot.stage, CopyStage::Finalizing);
            },
        }
        println!("PASS mounted transfer {case} worker, progress and publication");
    }
    Ok(())
}

async fn receipt() -> Result<(), Box<dyn std::error::Error>> {
    use std::fs;
    let base = std::path::PathBuf::from(std::env::args_os().nth(1).ok_or("missing fixture")?);
    let backing = base.join("backing");
    let mount = base.join("mount");
    hics_fm_backend_local::trash::install_data_home(&mount)?;
    fs::create_dir_all(backing.join("Trash/info"))?;
    fs::create_dir_all(backing.join("Trash/files"))?;
    let body = b"[Trash Info]\nPath=original%FF\nDeletionDate=2026-03-01T04:05:06\n";
    let sidecar = backing.join("Trash/info/receipt.trashinfo");
    let file = backing.join("Trash/files/receipt");
    fs::write(&sidecar, body)?;
    fs::write(&file, b"retained")?;
    let uri = |path: &std::path::Path| Uri::from_absolute_bytes(path.as_os_str().as_bytes());
    let payload = uri(&mount.join("Trash/files/receipt"))?;
    let original = uri(&mount)?.join(b"original\xff")?;
    let info = uri(&mount.join("Trash/info/receipt.trashinfo"))?;
    let cx = || OpContext::new(DirGeneration(1));
    let identity = LocalBackend
        .stat(&info, Follow::NoFollow, StatSync::Refresh, cx())
        .await?
        .local_identity
        .ok_or("no info identity")?;
    for case in ["receipt-cancel", "receipt-timeout"] {
        let marker = backing.join(format!("entered-{case}"));
        let arm = backing.join(format!("arm-{case}"));
        fs::write(&arm, b"")?;
        let expires = case.ends_with("timeout");
        let mut context = cx();
        context.deadline = Some(Instant::now() + Duration::from_secs(if expires { 2 } else { 6 }));
        let mut lookup =
            LocalBackend.resolve_trashed(&payload, &original, identity, context.child());
        timeout(Duration::from_secs(3), async {
            while !marker.try_exists()? {
                tokio::select! {
                    result=&mut lookup=>return Err(format!("early {case} {result:?}").into()),
                    ()=sleep(Duration::from_millis(10))=>{}
                }
            }
            Ok::<_, Box<dyn std::error::Error>>(())
        })
        .await??;
        let home = uri(&base)?;
        let ready =
            timeout(Duration::from_secs(1), LocalBackend.prepare_open(&home, cx())).await??;
        assert!(matches!(ready, hics_fm_backend_local::PreparedOpen::Directory(_)));
        if !expires {
            context.cancellation.cancel();
        }
        let result = timeout(Duration::from_secs(if expires { 3 } else { 1 }), lookup).await;
        fs::remove_file(arm)?;
        fs::write(backing.join(format!("release-{case}")), b"")?;
        let result = result?;
        assert!(
            matches!(
                (expires, &result),
                (true, Err(VfsError::Timeout)) | (false, Err(VfsError::Cancelled))
            ),
            "{case} {result:?}"
        );
        println!("PASS mounted {case} while local folder ready");
    }
    let entry = LocalBackend.resolve_trashed(&payload, &original, identity, cx()).await?;
    assert_eq!(entry.deletion_date, "2026-03-01T04:05:06");
    assert_eq!(uri(&entry.original)?, original);
    assert_eq!(uri(&entry.info_path)?, info);
    assert_eq!(uri(&entry.object_path)?, payload);
    assert_eq!(entry.info_identity.1, identity.inode);
    let mut stale = identity;
    stale.inode ^= 1;
    for (path, id) in [(&original, stale), (&payload, identity)] {
        assert!(matches!(
            LocalBackend.resolve_trashed(&payload, path, id, cx()).await,
            Err(VfsError::SourceChanged { .. })
        ));
    }
    assert_eq!(fs::read(&file)?, b"retained");
    assert_eq!(fs::read(&sidecar)?, body);
    println!("PASS mounted receipt exact bytes, stale identity and wrong original");
    panel(&base, &entry).await?;
    recycle(&base, entry, body).await?;
    deposit(&base).await
}

async fn recycle(
    base: &std::path::Path,
    mut entry: hics_fm_vfs::TrashEntry,
    body: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    use std::fs;
    let backing = base.join("backing");
    let file = backing.join("Trash/files/receipt");
    let info = backing.join("Trash/info/receipt.trashinfo");
    let restored = backing.join("restored");
    let payload = Uri::from_absolute_bytes(entry.object_path.as_os_str().as_bytes())?;
    let target = Uri::from_absolute_bytes(base.join("mount/restored").as_os_str().as_bytes())?;
    let cx = || OpContext::new(DirGeneration(1));
    let stat = |p: &Uri| LocalBackend.stat(p, Follow::NoFollow, StatSync::Refresh, cx());
    for case in ["restore-cancel", "purge-lost", "purge-ok"] {
        let id = stat(&payload).await?.local_identity.ok_or("no payload id")?;
        let mut stale = id;
        stale.inode ^= 1;
        assert!(
            matches!(
                LocalBackend.purge_trash_checked(entry.clone(), stale, cx()).await,
                Err(VfsError::SourceChanged { .. })
            ),
            "stale purge"
        );
        if case == "purge-ok" {
            let fail = backing.join("fail-info");
            fs::write(&fail, b"")?;
            let partial = LocalBackend.purge_trash_checked(entry.clone(), id, cx()).await;
            assert!(matches!(partial, Err(VfsError::Published { .. })), "info failure {partial:?}");
            assert_eq!(fs::read(&info)?, body);
            assert!(!file.try_exists()?, "published purge retained payload");
            fs::remove_file(fail)?;
            fs::write(&file, b"retained")?;
            let fresh = stat(&payload).await?.local_identity.ok_or("no fresh identity")?;
            LocalBackend.purge_trash_checked(entry, fresh, cx()).await?;
            assert!(!file.try_exists()? && !info.try_exists()?, "purge incomplete");
            println!("PASS mounted purge stale rejection, lost reply and completion");
            break;
        }
        let marker = backing.join(format!("entered-{case}"));
        let arm = backing.join(format!("arm-{case}"));
        fs::write(&arm, b"")?;
        let context = cx();
        let restore = case == "restore-cancel";
        let mut op = if restore {
            LocalBackend.restore_trash_checked(entry.clone(), &target, id, context.child())
        } else {
            LocalBackend.purge_trash_checked(entry.clone(), id, context.child())
        };
        timeout(Duration::from_secs(3), async {
            while !marker.try_exists()? {
                tokio::select! {
                    result = &mut op => return Err(format!("early {case} {result:?}").into()),
                    () = sleep(Duration::from_millis(10)) => {}
                }
            }
            Ok::<_, Box<dyn std::error::Error>>(())
        })
        .await??;
        context.cancellation.cancel();
        let result = timeout(Duration::from_secs(1), op).await;
        fs::remove_file(arm)?;
        fs::write(backing.join(format!("release-{case}")), b"")?;
        let result = result?;
        assert_eq!(fs::read(&info)?, body);
        if restore {
            assert!(matches!(result, Err(VfsError::Cancelled)), "{case} {result:?}");
            assert_eq!(fs::read(&file)?, b"retained");
            let mut guarded = cx();
            let parent = Uri::from_absolute_bytes(base.join("mount").as_os_str().as_bytes())?;
            guarded.destination_guard = Some((parent, id));
            let changed =
                LocalBackend.restore_trash_checked(entry.clone(), &target, id, guarded).await;
            assert!(
                matches!(changed, Err(VfsError::DestinationChanged { .. })),
                "guard {changed:?}"
            );
            fs::write(&restored, b"competitor")?;
            let occupied =
                LocalBackend.restore_trash_checked(entry.clone(), &target, id, cx()).await;
            assert!(matches!(occupied, Err(VfsError::InvalidInput(_))), "occupied {occupied:?}");
            assert_eq!(fs::read(&restored)?, b"competitor");
            fs::remove_file(&restored)?;
            LocalBackend.restore_trash_checked(entry.clone(), &target, id, cx()).await?;
            assert_eq!(fs::read(&restored)?, b"retained");
            assert!(!file.try_exists()? && !info.try_exists()?, "restore incomplete");
            println!("PASS mounted restore cancellation, no-clobber and completion");
            fs::write(&info, body)?;
            let info_uri = Uri::from_absolute_bytes(entry.info_path.as_os_str().as_bytes())?;
            let identity = stat(&info_uri).await?.local_identity.ok_or("no info id")?;
            entry.info_identity.1 = identity.inode;
        } else {
            assert!(
                matches!(&result,Err(VfsError::Io{source,..}) if source.to_string()=="mounted mutation outcome unknown"),
                "{case} {result:?}"
            );
            assert!(!file.try_exists()?, "purge did not start");
            // Do not recreate the backing name while the kernel is still completing
            // the interrupted unlink. Observe absence through FUSE itself first.
            timeout(Duration::from_secs(2), async {
                loop {
                    match stat(&payload).await {
                        Err(VfsError::NotFound { .. }) => return Ok(()),
                        Err(VfsError::Io { source, .. })
                            if source.raw_os_error() == Some(libc::ESTALE) =>
                        {
                            tokio::task::yield_now().await;
                        },
                        other => {
                            return Err(format!("expected absent FUSE payload, got {other:?}"));
                        },
                    }
                }
            })
            .await??;
        }
        fs::write(&file, b"retained")?;
    }
    Ok(())
}

async fn panel(
    base: &std::path::Path,
    entry: &hics_fm_vfs::TrashEntry,
) -> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_backend_local::trash::{panel_entries, panel_size};
    use std::{fs, os::unix::fs::MetadataExt};
    let backing = base.join("backing");
    let cx = || OpContext::new(DirGeneration(1));
    for case in ["panel-list", "panel-size"] {
        let size = case == "panel-size";
        let marker = backing.join(format!("entered-{case}"));
        let arm = backing.join(format!("arm-{case}"));
        fs::write(&arm, b"")?;
        let mut context = cx();
        context.deadline = Some(Instant::now() + Duration::from_secs(if size { 2 } else { 6 }));
        let child = context.child();
        let mut op = std::pin::pin!(async move {
            if size {
                panel_size(true, child).await.map(|_| ())
            } else {
                panel_entries(true, child).await.map(|_| ())
            }
        });
        timeout(Duration::from_secs(3), async {
            while !marker.try_exists()? {
                tokio::select! {
                    result = &mut op => return Err(format!("early {case} {result:?}").into()),
                    () = sleep(Duration::from_millis(10)) => {}
                }
            }
            Ok::<_, Box<dyn std::error::Error>>(())
        })
        .await??;
        let local = Uri::from_absolute_bytes(base.as_os_str().as_bytes())?;
        let ready =
            timeout(Duration::from_secs(1), LocalBackend.prepare_open(&local, cx())).await??;
        assert!(
            matches!(ready, hics_fm_backend_local::PreparedOpen::Directory(_)),
            "local folder unavailable"
        );
        if !size {
            context.cancellation.cancel();
        }
        let result = timeout(Duration::from_secs(if size { 3 } else { 1 }), op).await;
        fs::remove_file(arm)?;
        fs::write(backing.join(format!("release-{case}")), b"")?;
        let result = result?;
        assert!(
            matches!(
                (size, &result),
                (true, Err(VfsError::Timeout)) | (false, Err(VfsError::Cancelled))
            ),
            "{case} {result:?}"
        );
    }
    let view = panel_entries(true, cx()).await?;
    assert_eq!(view.problems, Vec::<String>::new());
    let [row] = view.rows.as_slice() else { return Err("missing panel row".into()) };
    assert_eq!(&row.entry, entry);
    let meta = fs::metadata(backing.join("Trash/files/receipt"))?;
    let device = fs::metadata(base.join("mount"))?.dev();
    assert_eq!(row.payload, Some((device, meta.ino(), meta.ctime(), meta.ctime_nsec())));
    assert_eq!(panel_size(true, cx()).await?, meta.blocks() * 512);
    println!("PASS mounted panel list cancellation, size timeout, local navigation and retry");
    Ok(())
}

async fn deposit(base: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    use std::fs;
    let backing = base.join("backing");
    let mount = base.join("mount");
    let cx = || OpContext::new(DirGeneration(1));
    for case in ["before", "success", "cancel", "timeout"] {
        let leaf = format!("put-{case}");
        let src = backing.join(&leaf);
        let payload = backing.join("Trash/files").join(&leaf);
        let info = backing.join("Trash/info").join(format!("{leaf}.trashinfo"));
        fs::write(&src, b"trash bytes")?;
        let source = Uri::from_absolute_bytes(mount.join(&leaf).as_os_str().as_bytes())?;
        let expected = LocalBackend
            .stat(&source, Follow::NoFollow, StatSync::Refresh, cx())
            .await?
            .local_identity
            .ok_or("no source id")?;
        if case == "before" {
            let mut stale = expected;
            stale.inode ^= 1;
            let result = LocalBackend.trash_checked(&source, stale, cx()).await;
            assert!(matches!(result, Err(VfsError::SourceChanged { .. })), "stale {result:?}");
            let arm = backing.join("arm-put-before");
            fs::write(&arm, b"")?;
            let context = cx();
            let mut op = LocalBackend.trash_checked(&source, expected, context.child());
            timeout(Duration::from_secs(3), async {
                while !backing.join("entered-put-before").try_exists()? {
                    tokio::select! {
                        result = &mut op => return Err(format!("early {case} {result:?}").into()),
                        () = sleep(Duration::from_millis(10)) => {}
                    }
                }
                Ok::<_, Box<dyn std::error::Error>>(())
            })
            .await??;
            context.cancellation.cancel();
            let result = timeout(Duration::from_secs(1), op).await;
            fs::remove_file(arm)?;
            fs::write(backing.join("release-put-before"), b"")?;
            assert!(matches!(result?, Err(VfsError::Cancelled)), "unexpected pre-approval result");
            assert_eq!(fs::read(&src)?, b"trash bytes");
            assert!(
                !payload.try_exists()? && !info.try_exists()?,
                "cancelled deposit left artifacts"
            );
        } else {
            journal_check(base, &leaf, case, cx(), Mutation::Trash { source, expected }).await?;
            assert!(!src.try_exists()?, "published source remains");
            assert_eq!(fs::read(&payload)?, b"trash bytes");
            let description = fs::read_to_string(info)?;
            assert!(
                description.contains(&format!("Path={}\n", mount.join(&leaf).display())),
                "wrong sidecar {description}"
            );
        }
        println!("PASS mounted deposit {case} verified");
    }
    Ok(())
}
