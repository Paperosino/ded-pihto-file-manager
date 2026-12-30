//! Guest-only NFS exercises launched by scripts/test-mounted-network.sh.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{CopyFileOptions, OpContext, VfsBackend, VfsError, mounts::MountPlan};
use std::time::{Duration, Instant};

fn main() -> std::process::ExitCode {
    if let Some(status) = hics_fm_backend_local::mounted_read_process() {
        return status;
    }
    std::process::Termination::report(run())
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    if !std::fs::read_to_string("/proc/cmdline")?.split_whitespace().any(|s| s == "init=/init") {
        return Err("requires isolated mount guest".into());
    }
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let op = std::env::args().nth(1);
    if matches!(
        op.as_deref(),
        Some("--ordinary-copy" | "--frozen-stat" | "--freeze-cleanup" | "--freeze-close")
    ) {
        if !std::path::Path::new("/nfs-squash").is_file()
            || rustix::process::getuid().as_raw() != 65534
            || rustix::process::getgid().as_raw() != 65534
        {
            return Err("unprivileged squash guest required".into());
        }
        if op.as_deref() == Some("--frozen-stat") {
            return runtime.block_on(frozen_stat());
        }
        if matches!(op.as_deref(), Some("--freeze-cleanup" | "--freeze-close")) {
            return runtime.block_on(async {
                let mounts = MountPlan::load().await;
                interrupted_stage(&mounts, &Uri::parse("file:///export/probe")?, op.as_deref())
                    .await
            });
        }
        return runtime.block_on(ordinary_copy());
    }
    if std::fs::read_link("/proc/1/exe")? != std::path::Path::new("/usr/bin/bash") {
        return Err("requires isolated mount guest".into());
    }
    if op.as_deref() == Some("--mixed-live") {
        return runtime.block_on(mixed_window(false));
    }
    if std::path::Path::new("/nfs-budget").is_file() {
        return runtime.block_on(benchmark());
    }
    if std::path::Path::new("/nfs-squash").is_file() {
        if op.as_deref() == Some("--acl") {
            return runtime.block_on(acl_denial());
        }
        return runtime.block_on(root_squash());
    }
    let result = runtime.block_on(async {
        let mounts = MountPlan::load().await;
        let src = Uri::parse("file:///mnt/probe")?;
        let dst = Uri::parse("file:///run/hics-frozen-copy")?;
        let input = Uri::parse("file:///export/probe")?;
        let output = Uri::parse("file:///mnt/hics-frozen-copy")?;
        let parent = OpContext::new(DirGeneration(1));
        mixed_window(true).await?;
        let cancelled = parent.child();
        let copy = async |direction: &str, source: &Uri, target: &Uri, ctx: &OpContext| {
            let begin = Instant::now();
            let child = mounts.copy_context(source, target, ctx);
            let budget = Duration::from_secs(30);
            let issued = Instant::now();
            assert!(
                child.deadline.is_some_and(|end| end >= begin + budget && end <= issued + budget),
                "{direction} did not receive its own 30 s NFS deadline"
            );
            let result = LocalBackend
                .copy_file(source, target, CopyFileOptions::private_data(), child)
                .await;
            let elapsed = begin.elapsed();
            println!(
                "NFS frozen {direction}: deadline=30s elapsed={elapsed:?} error={:?}",
                result.as_ref().err()
            );
            (result, elapsed)
        };
        let started = Instant::now();
        let cancel = async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            cancelled.cancellation.cancel();
        };
        let abort = async {
            assert!(matches!(
                copy("cancel", &src, &dst, &cancelled).await.0,
                Err(VfsError::Cancelled)
            ));
            assert!(started.elapsed() < Duration::from_secs(2));
            println!("PASS: frozen NFS copy cancelled {:?}", started.elapsed());
        };
        // A hard mount can block a plain syscall for the full operation
        // deadline. Measure that bound separately from the shorter stat and
        // free-space budgets in LocalBackend. This runs only inside the VM.
        let hard = mounts.copy_context(&src, &dst, &parent);
        let deadline = hard.deadline;
        let full_budget = mounts.preflight(&src, &hard, |child| async move {
            assert_eq!(child.deadline, deadline, "preflight extended the copy deadline");
            tokio::task::spawn_blocking(|| std::fs::metadata("/mnt/probe"))
                .await
                .map_err(|_| VfsError::Cancelled)?
                .map(|_| ())
                .map_err(|_| VfsError::Cancelled)
        });
        let ((read, read_time), (write, write_time), (), (), blocked) = tokio::join!(
            copy("read", &src, &dst, &parent),
            copy("write", &input, &output, &parent),
            cancel,
            abort,
            full_budget
        );
        let total = started.elapsed();
        assert!(matches!(read, Err(VfsError::Timeout)), "{read:?}");
        assert!(matches!(write, Err(VfsError::Timeout)), "{write:?}");
        assert!((4..6).contains(&read_time.as_secs()), "source stat: {read_time:?}");
        assert!((10..12).contains(&write_time.as_secs()), "destination: {write_time:?}");
        assert!(matches!(blocked, Err(VfsError::Timeout)), "hard preflight: {blocked:?}");
        assert!(
            matches!(hard.blocking_copy_step(), Err(VfsError::Timeout)),
            "expired copy could publish"
        );
        assert!(
            (30..32).contains(&total.as_secs()),
            "read={read_time:?} write={write_time:?} total={total:?}"
        );
        assert!(parent.check().is_ok());
        println!("PASS: frozen NFS copy both directions {:?}", started.elapsed());
        Ok::<_, Box<dyn std::error::Error>>(())
    });
    runtime.shutdown_background();
    result
}

// Exercise admission before the ordinary NFS timeout checks. An otherwise
// eligible local first item must not leave a published prefix.
async fn mixed_window(frozen: bool) -> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_backend_local::batch_directory;
    use hics_fm_vfs::CopyProgress;
    use std::{fs, sync::Arc};

    let dir = if frozen { "/run/window-frozen" } else { "/run/window-live" };
    fs::create_dir(dir)?;
    let parent = Uri::from_absolute_bytes(dir.as_bytes())?;
    let mut ctx = OpContext::new(DirGeneration(1));
    let fd = batch_directory(parent.clone(), ctx.child()).await.ok_or("local admission")?;
    ctx.batch_directory = Some((parent, fd));
    let a = format!("{dir}/a");
    let b = format!("{dir}/b");
    let pairs = [
        (Uri::parse("file:///export/local-first")?, Uri::from_absolute_bytes(a.as_bytes())?),
        (Uri::parse("file:///mnt/remote-second")?, Uri::from_absolute_bytes(b.as_bytes())?),
    ];
    let prefix = tokio::time::timeout(
        Duration::from_secs(2),
        LocalBackend.copy_private_window(&pairs, ctx.child()),
    )
    .await??;
    assert!(prefix.is_empty(), "unexpected mixed prefix: {prefix:?}");
    assert_eq!(fs::read_dir(dir)?.count(), 0);
    if frozen {
        println!("PASS: frozen NFS mixed window declined before publication");
        return Ok(());
    }
    let mounts = MountPlan::load().await;
    ctx.batch_directory = None;
    let progress = Arc::new(CopyProgress::default());
    ctx.copy_progress = Some(progress.clone());
    for ((src, dst), bytes) in pairs.iter().zip([5, 6]) {
        let child = mounts.copy_context(src, dst, &ctx);
        let receipt =
            LocalBackend.copy_file(src, dst, CopyFileOptions::private_data(), child).await?;
        assert_eq!(receipt.logical_bytes, bytes);
        assert_eq!(progress.snapshot().logical_bytes, bytes);
    }
    assert_eq!(progress.snapshot().attempt, 2);
    assert_eq!(fs::read(a)?, b"first");
    assert_eq!(fs::read(b)?, b"second");
    println!("PASS: live NFS mixed window declined with per-file progress");
    Ok(())
}

async fn acl_denial() -> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_vfs::{AclEntry, AclKind, Follow, StatSync};
    use std::os::unix::fs::MetadataExt;
    let uri = Uri::from_absolute_bytes(b"/acl/root-probe")?;
    let ctx = || OpContext::new(DirGeneration(1));
    let stat = LocalBackend.stat(&uri, Follow::NoFollow, StatSync::Refresh, ctx()).await?;
    let identity = stat.local_identity.ok_or("missing ACL identity")?;
    let before = hics_fm_backend_local::inspect_file(uri.clone(), identity, ctx()).await?;
    let previous = before.acl_access.ok_or("missing POSIX ACL support on NFSv3")?;
    let changed = vec![
        AclEntry { tag: 1, id: None, permissions: 7 },
        AclEntry { tag: 4, id: None, permissions: 5 },
        AclEntry { tag: 32, id: None, permissions: 5 },
    ];
    let result = LocalBackend
        .set_acl_checked(&uri, identity, AclKind::Access, previous, changed, ctx())
        .await;
    assert!(
        matches!(&result, Err(VfsError::NfsMetadataDenied {uri: target, source})
        if target == &uri && matches!(source.raw_os_error(), Some(libc::EPERM | libc::EACCES))),
        "{result:?}"
    );
    let server = std::fs::metadata("/export/root-probe")?;
    assert_eq!((server.uid(), server.mode() & 0o7777), (0, 0o644));
    println!("PASS: NFS ACL server refusal and unchanged mode");
    Ok(())
}

/// REQ-META-127. The client and the server share a guest, so the direct
/// ext4 view is an independent oracle for identities, bytes and xattrs.
async fn root_squash() -> Result<(), Box<dyn std::error::Error>> {
    use rustix::fs::{XattrFlags, fgetxattr, fsetxattr};
    use std::{
        fs,
        os::unix::{
            fs::{MetadataExt, PermissionsExt},
            process::CommandExt,
        },
    };
    let payload = b"root-owned source";
    let key = "user.hics-test";
    // Create as guest root: mkfs -d imports the host builder's uid.
    let original = "/export/root-probe";
    fs::write(original, payload)?;
    fs::set_permissions(original, fs::Permissions::from_mode(0o644))?;
    let server = fs::File::open(original)?;
    assert_eq!(server.metadata()?.uid(), 0);
    fsetxattr(&server, key, b"before", XattrFlags::empty())?;
    let client = fs::File::open("/mnt/root-probe")?;
    let mut buffer = [0; 32];
    let size = fgetxattr(&client, key, buffer.as_mut_slice())?;
    assert_eq!(&buffer[..size], b"before");
    let denial = fsetxattr(&client, key, b"after", XattrFlags::empty());
    assert!(
        matches!(denial, Err(rustix::io::Errno::PERM | rustix::io::Errno::ACCESS)),
        "{denial:?}"
    );
    let size = fgetxattr(&server, key, buffer.as_mut_slice())?;
    assert_eq!(&buffer[..size], b"before");

    fs::create_dir_all("/export/size-tree/sub/deep")?;
    fs::write("/export/size-tree/sub/deep/.file", b"1234567")?;
    fs::hard_link("/export/size-tree/sub/deep/.file", "/export/size-tree/other")?;
    std::os::unix::fs::symlink("../../rows", "/export/size-tree/sub/outside")?;
    let directory = std::path::Path::new("/export/rows");
    fs::create_dir(directory)?;
    for index in 1..=130 {
        fs::write(directory.join(index.to_string()), vec![b'x'; index])?;
    }
    std::os::unix::fs::symlink("1", directory.join("valid"))?;
    std::os::unix::fs::symlink("missing", directory.join("broken"))?;
    let output = std::path::Path::new("/export/mkdir-probe");
    fs::write(output.join("occupied"), b"keep")?;
    std::os::unix::fs::symlink("missing-file", output.join("dangling"))?;
    let original_inode = fs::metadata(output.join("occupied"))?.ino();
    // Root proves the server-side refusal above. The real copy helper
    // refuses uid 0, so exercise its normal desktop path in a fresh process.
    let status = std::process::Command::new("/usr/bin/nfs-copy")
        .arg("--ordinary-copy")
        .uid(65534)
        .gid(65534)
        .status()?;
    if !status.success() {
        return Err(format!("unprivileged NFS client failed: {status}").into());
    }
    let file = fs::symlink_metadata(output.join("empty"))?;
    assert!(file.is_file() && file.len() == 0 && file.uid() == 65534, "unexpected server file");
    assert_eq!(fs::read(output.join("occupied"))?, b"keep");
    assert_eq!(fs::metadata(output.join("occupied"))?.ino(), original_inode);
    assert_eq!(fs::read_link(output.join("dangling"))?, std::path::Path::new("missing-file"));
    assert!(!output.join("missing-file").try_exists()?, "dangling link followed");
    println!("PASS: NFS empty file identity, exclusive create and symlink preserved");
    for leaf in ["created", "plain"] {
        let created = fs::metadata(std::path::Path::new("/export/mkdir-probe").join(leaf))?;
        assert!(created.is_dir() && created.uid() == 65534, "missing server mkdir {leaf}");
    }
    let mounts = MountPlan::load().await;
    let copy = "/export/squash/copied";
    let metadata = fs::metadata(copy)?;
    assert_eq!((metadata.uid(), metadata.gid()), (65534, 65534));
    assert_eq!(fs::read(copy)?, payload);
    assert_eq!(fs::read(original)?, payload);
    assert_eq!(fs::read_dir("/export/squash")?.count(), 1);
    strict_directory_copy(&mounts).await?;
    println!("PASS: NFS root_squash owner_denied nfs_server_denied uid/gid=65534 xattr={denial:?}");
    Ok(())
}

async fn mounted_entries() -> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_vfs::{EntryKind, ListOptions};
    let dir = Uri::parse("file:///mnt/rows")?;
    let mut options = ListOptions::default();
    options.stat_all = true;
    options.persistent_identity = true;
    let mut stream = LocalBackend.list(&dir, options, OpContext::new(DirGeneration(24)))?;
    let mut names = std::collections::BTreeSet::new();
    let mut complete = false;
    while let Some(batch) = stream.next().await {
        let batch = batch?;
        assert!(!complete, "data after EOF");
        complete = batch.complete;
        for row in batch.entries {
            let name = std::str::from_utf8(row.name.as_bytes())?;
            assert!(names.insert(name.to_owned()), "duplicate name {name}");
            assert!(row.local_identity.is_some(), "missing identity for {name}");
            if matches!(name, "valid" | "broken") {
                assert_eq!(row.kind, EntryKind::Symlink, "unexpected type for {name}");
                assert_eq!(row.broken_link, name == "broken", "wrong target status for {name}");
            } else {
                let expected = name.parse::<u64>()?;
                assert!((1..=130).contains(&expected), "unexpected file {name}");
                assert_eq!(row.kind, EntryKind::File);
                assert_eq!(row.size, Some(expected), "wrong size for {name}");
            }
        }
    }
    assert!(complete, "missing EOF");
    assert_eq!(names.len(), 132, "NFS batch lost entries");
    println!("PASS: NFS listing 130 sizes, 132 identities and both symlink states");
    Ok(())
}

async fn frozen_close() -> Result<(), Box<dyn std::error::Error>> {
    use tokio::time::{sleep, timeout};
    let mut listing = LocalBackend.list(
        &Uri::parse("file:///etc")?,
        hics_fm_vfs::ListOptions::default(),
        OpContext::new(DirGeneration(18)),
    )?;
    let batch =
        timeout(Duration::from_secs(1), listing.next()).await?.ok_or("no local batch")??;
    assert!(!batch.entries.is_empty());
    assert_eq!(probe_children(None)?, 1, "NFS worker not observed");
    timeout(Duration::from_secs(30), async {
        while probe_children(None)? != 0 || !std::path::Path::new("/run/nfs-resumed").is_file() {
            sleep(Duration::from_millis(25)).await;
        }
        Ok::<_, std::io::Error>(())
    })
    .await
    .map_err(|_| "NFS close not reaped after resume")??;
    println!("PASS: NFSv4 interrupted close, local listing and reap after resume");
    Ok(())
}

async fn frozen_cleanup() -> Result<(), Box<dyn std::error::Error>> {
    use tokio::time::{sleep, timeout};
    let op = Some(b"--hics-mounted-reclaim".as_slice());
    timeout(Duration::from_secs(3), async {
        while probe_children(op)? != 1 {
            sleep(Duration::from_millis(10)).await;
        }
        Ok::<_, std::io::Error>(())
    })
    .await
    .map_err(|_| {
        format!(
            "missing cleanup process, children={:?}, copy={:?}",
            probe_children(None),
            probe_children(Some(b"--hics-mounted-copy"))
        )
    })??;
    let start = Instant::now();
    let mut listing = LocalBackend.list(
        &Uri::parse("file:///etc")?,
        hics_fm_vfs::ListOptions::default(),
        OpContext::new(DirGeneration(17)),
    )?;
    let batch = timeout(Duration::from_secs(1), listing.next())
        .await
        .map_err(|_| "local listing blocked")?
        .ok_or("no local listing")??;
    assert!(!batch.entries.is_empty());
    assert_eq!(probe_children(op)?, 1, "reaper did not overlap local listing");
    timeout(Duration::from_secs(4), async {
        while probe_children(None)? != 0 {
            sleep(Duration::from_millis(20)).await;
        }
        Ok::<_, std::io::Error>(())
    })
    .await
    .map_err(|_| "timeout waiting for cleanup exit")??;
    assert!(start.elapsed() >= Duration::from_secs(1), "cleanup did not stall");
    assert!(!std::path::Path::new("/export/check-cleanup/interrupted").try_exists()?);
    println!("PASS: NFS frozen cleanup, concurrent local listing and bounded reap");
    Ok(())
}

async fn interrupted_stage(
    mounts: &MountPlan,
    input: &Uri,
    freeze: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    use std::{fs, future::poll_fn, sync::Arc, task::Poll};
    let cleanup = freeze == Some("--freeze-cleanup");
    let base = if cleanup { "/acl/check-cleanup" } else { "/mnt/squash" };
    let target = Uri::parse(&format!("file://{base}/interrupted"))?;
    let mut context = mounts.copy_context(input, &target, &OpContext::new(DirGeneration(1)));
    let progress = Arc::new(hics_fm_vfs::CopyProgress::default());
    context.copy_progress = Some(progress.clone());
    let mut copy =
        Box::pin(LocalBackend.copy_file(input, &target, CopyFileOptions::private_data(), context));
    // Stop polling once the worker has created data, before granting publication.
    poll_fn(|cx| {
        if let Poll::Ready(result) = copy.as_mut().poll(cx) {
            return Poll::Ready(Err(format!("copy finished before interruption: {result:?}")));
        }
        if progress.snapshot().total_bytes.is_some() { Poll::Ready(Ok(())) } else { Poll::Pending }
    })
    .await?;
    let stages = || -> std::io::Result<Vec<_>> {
        fs::read_dir(base)?.map(|e| e.map(|e| e.path())).collect()
    };
    let before = stages()?;
    let stage = before
        .iter()
        .find(|p| p.file_name().is_some_and(|n| n.as_encoded_bytes().starts_with(b".hics-copy-")))
        .ok_or("missing private stage")?;
    assert!(stage.join("data").is_file());
    if let Some(mode) = freeze {
        fs::write(format!("/var/tmp/dpfm/nfs/scratch/{mode}"), b"ready")?;
        tokio::time::timeout(Duration::from_secs(6), async {
            while !std::path::Path::new("/run/nfs-offline").is_file() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await?;
        drop(copy);
        return if cleanup { frozen_cleanup().await } else { frozen_close().await };
    }
    drop(copy);
    let start = Instant::now();
    while stage.try_exists()? {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "NFS stage leaked: {:?}",
            fs::read_dir(stage)?.collect::<Vec<_>>()
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(!std::path::Path::new("/mnt/squash/interrupted").try_exists()?);
    println!("PASS: NFS interrupted worker stage removed without publication");
    Ok(())
}

async fn ordinary_copy() -> Result<(), Box<dyn std::error::Error>> {
    mounted_entries().await?;
    let tree = Uri::parse("file:///mnt/size-tree/")?;
    let tally = tokio::time::timeout(
        Duration::from_secs(5),
        LocalBackend.directory_size(&tree, OpContext::new(DirGeneration(25))),
    )
    .await??;
    assert_eq!((tally.entries(), tally.duplicates(), tally.skipped), (5, 1, 0));
    let expected = 7
        + std::fs::metadata("/mnt/size-tree/sub")?.len()
        + std::fs::metadata("/mnt/size-tree/sub/deep")?.len()
        + std::fs::symlink_metadata("/mnt/size-tree/sub/outside")?.len();
    assert_eq!(tally.logical(), expected);
    println!("PASS: NFS pinned tree size, hidden file, hardlink and external symlink");
    mounted_mkdir().await?;
    let mounts = MountPlan::load().await;
    let input = Uri::parse("file:///export/root-probe")?;
    interrupted_stage(&mounts, &input, None).await?;
    let target = Uri::parse("file:///mnt/squash/copied")?;
    let context = mounts.copy_context(&input, &target, &OpContext::new(DirGeneration(1)));
    assert!(context.deadline.is_some());
    let mut options = CopyFileOptions::private_data();
    options.preserve_owner = true;
    options.allow_metadata_warnings = true;
    let receipt = LocalBackend.copy_file(&input, &target, options, context).await?;
    assert!(receipt.warnings.owner_denied && receipt.warnings.nfs_server_denied, "{receipt:?}");
    println!("PASS: NFS unprivileged copy owner denial");
    Ok(())
}

// A newly staged NFS file belongs to the squashed uid and can still accept
// user.* writes. Use the directory finalizer against an existing root-owned
// directory instead, with exactly one source attribute per attempt.
async fn strict_directory_copy(mounts: &MountPlan) -> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_vfs::{DirectoryMetadataOptions, Follow, StatSync};
    use rustix::fs::{XattrFlags, fgetxattr, fsetxattr};
    use std::{fs, os::unix::fs::PermissionsExt};
    let destination = "/export/protected-directory";
    fs::create_dir(destination)?;
    fs::set_permissions(destination, fs::Permissions::from_mode(0o755))?;
    let server = fs::File::open(destination)?;
    let to = Uri::parse("file:///mnt/protected-directory")?;
    for key in ["user.hics-test", "user.xdg.tags", "user.hics.comment"] {
        let path = format!("/export/source-{key}");
        fs::create_dir(&path)?;
        let from = Uri::from_absolute_bytes(path.as_bytes())?;
        let source = fs::File::open(path)?;
        fsetxattr(&source, key, b"after", XattrFlags::CREATE)?;
        fsetxattr(&server, key, b"before", XattrFlags::CREATE)?;
        let ctx = mounts.copy_context(&from, &to, &OpContext::new(DirGeneration(1)));
        let input =
            LocalBackend.stat(&from, Follow::NoFollow, StatSync::Refresh, ctx.child()).await?;
        let target =
            LocalBackend.stat(&to, Follow::NoFollow, StatSync::Refresh, ctx.child()).await?;
        let mut policy = CopyFileOptions::private_data();
        policy.preserve_xattrs = true;
        policy.allow_metadata_warnings = false;
        let options = DirectoryMetadataOptions::from_source(
            &input,
            target.local_identity.ok_or("no directory identity")?,
            policy,
        )?;
        let failure = LocalBackend
            .set_directory_metadata(&from, &to, options, ctx)
            .await
            .err()
            .ok_or("squashed write accepted")?;
        let VfsError::Published { uri, source: cause } = &failure else {
            return Err(failure.into());
        };
        assert_eq!(uri, &to);
        assert!(failure.to_string().contains("vfs.nfs_metadata_denied "), "{failure}");
        assert!(
            matches!(cause.get_ref().and_then(|e| e.downcast_ref::<VfsError>()),
            Some(VfsError::NfsMetadataDenied {uri,source}) if uri==&to && matches!(source.raw_os_error(),Some(libc::EPERM | libc::EACCES))),
            "{failure}"
        );
        let mut buffer = [0; 32];
        let size = fgetxattr(&server, key, buffer.as_mut_slice())?;
        assert_eq!(&buffer[..size], b"before");
        let size = fgetxattr(&source, key, buffer.as_mut_slice())?;
        assert_eq!(&buffer[..size], b"after");
        println!("PASS: strict NFS directory copy {key} {failure}");
    }
    Ok(())
}

async fn benchmark() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::Read;
    let mounts = MountPlan::load().await;
    let dir = Uri::parse("file:///mnt/budget")?;
    let source = Uri::parse("file:///mnt/budget/large.bin")?;
    let local = Uri::parse("file:///run/received.bin")?;
    let target = Uri::parse("file:///mnt/budget/sent.bin")?;
    let ctx = OpContext::new(DirGeneration(1));
    let started = Instant::now();
    let mut stream = LocalBackend.list(&dir, hics_fm_vfs::ListOptions::default(), ctx.child())?;
    let mut total = 0;
    let mut done = false;
    while let Some(page) = stream.next().await {
        let page = page?;
        total += page.entries.len();
        done |= page.complete;
    }
    stream.close().await?;
    assert!(done && total == 1000);
    let list = started.elapsed();
    println!("NFS list {list:?}");
    let started = Instant::now();
    let mut block = vec![0; 65536];
    tokio::task::spawn_blocking(move || {
        std::fs::File::open("/mnt/budget/large.bin")?.read_exact(&mut block)
    })
    .await??;
    let first = started.elapsed();
    println!("NFS first {first:?}");
    let mut options = CopyFileOptions::private_data();
    options.strict_durability = true;
    let started = Instant::now();
    let download = LocalBackend
        .copy_file(&source, &local, options, mounts.copy_context(&source, &local, &ctx))
        .await?;
    let read = 100. / started.elapsed().as_secs_f64();
    println!("NFS read {read:.2} MB/s");
    let started = Instant::now();
    let upload = LocalBackend
        .copy_file(&local, &target, options, mounts.copy_context(&local, &target, &ctx))
        .await?;
    let write = 100. / started.elapsed().as_secs_f64();
    println!("NFS transfer methods download={:?} upload={:?}", download.method, upload.method);
    let different = Uri::parse("file:///export/probe")?;
    let conflict = LocalBackend
        .copy_file(&different, &target, options, mounts.copy_context(&different, &target, &ctx))
        .await;
    assert!(
        matches!(&conflict,Err(VfsError::Io{source,..}) if source.kind()==std::io::ErrorKind::AlreadyExists),
        "{conflict:?}"
    );
    tokio::task::spawn_blocking(|| -> std::io::Result<()> {
        assert_eq!(std::fs::read_dir("/export/budget")?.count(), 1001);
        let mut original = std::fs::File::open("/export/budget/large.bin")?;
        let mut sent = std::fs::File::open("/export/budget/sent.bin")?;
        assert_eq!(original.metadata()?.len(), 100_000_000);
        assert_eq!(sent.metadata()?.len(), 100_000_000);
        let mut a = vec![0; 100_000];
        let mut b = vec![0; 100_000];
        for _ in 0..1000 {
            original.read_exact(&mut a)?;
            sent.read_exact(&mut b)?;
            assert!(a == b);
        }
        Ok(())
    })
    .await??;
    println!(
        "PASS: NFS benchmark list={list:?} first_block={first:?} read_MBps={read:.2} write_MBps={write:.2}"
    );
    if std::path::Path::new("/enforce-budget").exists() {
        assert!(
            list <= Duration::from_millis(300)
                && first <= Duration::from_millis(100)
                && read >= 100.
                && write >= 90.,
            "NFS §10.1 target missed"
        );
    }
    Ok(())
}

// Test the real routing and reaper, including workers spawned off the main task.
fn probe_children(operation: Option<&[u8]>) -> std::io::Result<usize> {
    let mut count = 0;
    for task in std::fs::read_dir("/proc/self/task")? {
        let path = task?.path().join("children");
        let pids = match std::fs::read_to_string(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            result => result?,
        };
        for pid in pids.split_whitespace() {
            if operation.is_none()
                || std::fs::read(format!("/proc/{pid}/cmdline"))?.split(|c| *c == 0).nth(1)
                    == operation
            {
                count += 1;
            }
        }
    }
    Ok(count)
}

async fn frozen_stat() -> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_vfs::{Follow, StatSync, stat_batch};
    use std::{num::NonZeroUsize, sync::Arc};
    use tokio::time::{sleep, timeout};
    let alias = "/var/tmp/dpfm/nfs/scratch/remote-link";
    std::os::unix::fs::symlink("/mnt", alias)?;
    let link = Uri::parse(&format!("file://{alias}"))?;
    let snapshot = LocalBackend
        .stat(&link, Follow::NoFollow, StatSync::Refresh, OpContext::new(DirGeneration(10)))
        .await?;
    assert_eq!(snapshot.kind, hics_fm_vfs::EntryKind::Symlink);
    let links = (0..8)
        .map(|i| {
            let path = format!("{alias}-{i}");
            std::os::unix::fs::symlink(format!("/mnt/unseen-{i}"), &path)?;
            Ok::<_, Box<dyn std::error::Error>>(Uri::parse(&format!("file://{path}"))?)
        })
        .collect::<Result<Vec<_>, _>>()?;
    for (targets, follow) in [
        (links, Follow::Follow),
        (
            (0..8)
                .map(|i| Uri::from_absolute_bytes(format!("/etc/../mnt/unseen-{i}").as_bytes()))
                .collect::<Result<Vec<_>, _>>()?,
            Follow::NoFollow,
        ),
        (
            (0..8)
                .map(|i| Uri::parse(&format!("file://{alias}/unseen-{i}")))
                .collect::<Result<Vec<_>, _>>()?,
            Follow::NoFollow,
        ),
        (
            (0..8)
                .map(|i| Uri::parse(&format!("file:///mnt/unseen-{i}")))
                .collect::<Result<Vec<_>, _>>()?,
            Follow::NoFollow,
        ),
    ] {
        let cx = OpContext::new(DirGeneration(11));
        let batch = stat_batch(
            Arc::new(LocalBackend),
            targets,
            follow,
            StatSync::Refresh,
            cx.clone(),
            NonZeroUsize::new(8).ok_or("invalid batch width")?,
        );
        tokio::pin!(batch);
        let admitted = async {
            loop {
                let count = probe_children(Some(b"--hics-mounted-stat"))?;
                if count > 4 {
                    return Err(std::io::Error::other("exceeded mounted worker cap"));
                }
                if count == 4 {
                    return Ok::<_, std::io::Error>(());
                }
                sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::select! {
            result = &mut batch => return Err(format!("batch completed before saturation: {result:?}").into()),
            result = timeout(Duration::from_secs(2), admitted) => result??,
        }
        let local = Uri::parse("file:///etc/exports")?;
        let snapshot = timeout(
            Duration::from_secs(1),
            LocalBackend.stat(
                &local,
                Follow::NoFollow,
                StatSync::Refresh,
                OpContext::new(DirGeneration(12)),
            ),
        )
        .await??;
        assert_eq!(snapshot.size, Some(std::fs::metadata("/etc/exports")?.len()));
        assert_eq!(
            probe_children(Some(b"--hics-mounted-stat"))?,
            4,
            "local stat ran after remote workers exited"
        );
        cx.cancellation.cancel();
        let result = timeout(Duration::from_secs(1), &mut batch).await?;
        assert!(matches!(result, Err(VfsError::Cancelled)), "wrong batch outcome: {result:?}");
        timeout(Duration::from_secs(3), async {
            while probe_children(None)? != 0 {
                sleep(Duration::from_millis(10)).await;
            }
            Ok::<_, std::io::Error>(())
        })
        .await??;
    }
    println!("PASS: NFS stat saturation, independent local metadata, cancellation and reap");
    frozen_listing(alias).await?;
    println!("PASS: NFS listing open, local directory, cancellation, deadline and reap");
    Ok(())
}

async fn frozen_listing(alias: &str) -> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_vfs::ListOptions;
    use tokio::time::{sleep, timeout};
    let local = Uri::parse("file:///etc")?;
    let op = Some(b"--hics-mounted-list-open".as_slice());
    for (path, expire) in [("/mnt".to_owned(), false), (alias.to_owned(), true)] {
        let uri = Uri::parse(&format!("file://{path}/unseen-folder"))?;
        let mut cx = OpContext::new(DirGeneration(14));
        if expire {
            cx.deadline = Some(Instant::now() + Duration::from_secs(3));
        }
        let mut listing = LocalBackend.list(&uri, ListOptions::default(), cx.child())?;
        timeout(Duration::from_secs(2), async {
            while probe_children(op)? != 1 {
                sleep(Duration::from_millis(10)).await;
            }
            Ok::<_, std::io::Error>(())
        })
        .await??;
        let mut home =
            LocalBackend.list(&local, ListOptions::default(), OpContext::new(DirGeneration(15)))?;
        let batch =
            timeout(Duration::from_secs(1), home.next()).await?.ok_or("no local batch")??;
        assert!(!batch.entries.is_empty(), "expected entries in /etc during remote stall");
        assert_eq!(probe_children(op)?, 1, "local directory was listed after stall ended");
        if !expire {
            cx.cancellation.cancel();
        }
        let result =
            timeout(Duration::from_secs(if expire { 4 } else { 1 }), listing.next()).await?;
        assert!(
            matches!(
                (expire, result),
                (true, Some(Err(VfsError::Timeout))) | (false, Some(Err(VfsError::Cancelled)))
            ),
            "unexpected stalled listing outcome"
        );
        timeout(Duration::from_secs(3), async {
            while probe_children(None)? != 0 {
                sleep(Duration::from_millis(10)).await;
            }
            Ok::<_, std::io::Error>(())
        })
        .await??;
    }
    Ok(())
}

async fn mounted_mkdir() -> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_vfs::{Follow, StatSync};
    let cx = || OpContext::new(DirGeneration(24));
    let parent = Uri::parse("file:///mnt/mkdir-probe")?;
    let expected = LocalBackend
        .stat(&parent, Follow::NoFollow, StatSync::Refresh, cx())
        .await?
        .local_identity
        .ok_or("no parent identity")?;
    let target = Uri::parse("file:///mnt/mkdir-probe/created")?;
    let mut wrong = expected;
    wrong.inode ^= 1;
    assert!(
        matches!(
            LocalBackend.mkdir_checked(&target, 0o700, wrong, cx()).await,
            Err(VfsError::DestinationChanged { .. })
        ),
        "wrong parent accepted"
    );
    let id = LocalBackend.mkdir_checked(&target, 0o700, expected, cx()).await?;
    let actual = LocalBackend.stat(&target, Follow::NoFollow, StatSync::Refresh, cx()).await?;
    assert_eq!(actual.local_identity, Some(id), "server identity changed");
    assert!(
        matches!(LocalBackend.mkdir(&target,0o700,cx()).await,
        Err(VfsError::Io{source,..}) if source.kind()==std::io::ErrorKind::AlreadyExists),
        "existing folder replaced"
    );
    LocalBackend.mkdir(&Uri::parse("file:///mnt/mkdir-probe/plain")?, 0o700, cx()).await?;
    let file = Uri::parse("file:///mnt/mkdir-probe/empty")?;
    assert!(
        matches!(
            LocalBackend.create_file_checked(&file, 0o600, wrong, cx()).await,
            Err(VfsError::DestinationChanged { .. })
        ),
        "wrong parent accepted for empty file"
    );
    let id = LocalBackend.create_file_checked(&file, 0o600, expected, cx()).await?;
    let observed = LocalBackend.stat(&file, Follow::NoFollow, StatSync::Refresh, cx()).await?;
    assert_eq!(observed.local_identity, Some(id));
    assert_eq!(observed.size, Some(0));
    for name in ["empty", "occupied", "dangling"] {
        let path = Uri::parse(&format!("file:///mnt/mkdir-probe/{name}"))?;
        assert!(
            matches!(LocalBackend.create_file_checked(&path,0o600,expected,cx()).await,
            Err(VfsError::Io{source,..}) if source.kind()==std::io::ErrorKind::AlreadyExists),
            "no-clobber failed for {name}"
        );
    }
    println!("PASS: NFS mkdir checked parent, durable identity, collision and plain create");
    Ok(())
}
