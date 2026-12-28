//! Guest-only NFS exercises launched by scripts/test-mounted-network.sh.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{CopyFileOptions, OpContext, VfsBackend, VfsError, mounts::MountPlan};
use std::time::{Duration, Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if !std::fs::read_to_string("/proc/cmdline")?.split_whitespace().any(|s| s == "init=/init") {
        return Err("requires isolated mount guest".into());
    }
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    if std::env::args().nth(1).as_deref() == Some("--ordinary-copy") {
        if !std::path::Path::new("/nfs-squash").is_file()
            || rustix::process::getuid().as_raw() != 65534
            || rustix::process::getgid().as_raw() != 65534
        {
            return Err("unprivileged squash guest required".into());
        }
        return runtime.block_on(ordinary_copy());
    }
    if std::fs::read_link("/proc/1/exe")? != std::path::Path::new("/usr/bin/bash") {
        return Err("requires isolated mount guest".into());
    }
    if std::path::Path::new("/nfs-budget").is_file() {
        return runtime.block_on(benchmark());
    }
    if std::path::Path::new("/nfs-squash").is_file() {
        return runtime.block_on(root_squash());
    }
    let result = runtime.block_on(async {
        let mounts = MountPlan::load().await;
        let src = Uri::parse("file:///mnt/probe")?;
        let dst = Uri::parse("file:///run/hics-frozen-copy")?;
        let input = Uri::parse("file:///export/probe")?;
        let output = Uri::parse("file:///mnt/hics-frozen-copy")?;
        let parent = OpContext::new(DirGeneration(1));
        let cancelled = parent.child();
        let copy = |source: &Uri, target: &Uri, ctx: &OpContext| {
            let child = mounts.copy_context(source, target, ctx);
            assert!(child.deadline.is_some());
            LocalBackend.copy_file(source, target, CopyFileOptions::private_data(), child)
        };
        let started = Instant::now();
        let cancel = async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            cancelled.cancellation.cancel();
        };
        let abort = async {
            assert!(matches!(copy(&src, &dst, &cancelled).await, Err(VfsError::Cancelled)));
            assert!(started.elapsed() < Duration::from_secs(2));
            println!("PASS: frozen NFS copy cancelled {:?}", started.elapsed());
        };
        let (read, write, (), ()) =
            tokio::join!(copy(&src, &dst, &parent), copy(&input, &output, &parent), cancel, abort);
        assert!(matches!(read, Err(VfsError::Timeout)), "{read:?}");
        assert!(matches!(write, Err(VfsError::Timeout)), "{write:?}");
        assert!((30..32).contains(&started.elapsed().as_secs()));
        assert!(parent.check().is_ok());
        println!("PASS: frozen NFS copy both directions {:?}", started.elapsed());
        Ok::<_, Box<dyn std::error::Error>>(())
    });
    runtime.shutdown_background();
    result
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

async fn ordinary_copy() -> Result<(), Box<dyn std::error::Error>> {
    let mounts = MountPlan::load().await;
    let input = Uri::parse("file:///export/root-probe")?;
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
        let VfsError::Published { source: cause, .. } = &failure else {
            return Err(failure.into());
        };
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
