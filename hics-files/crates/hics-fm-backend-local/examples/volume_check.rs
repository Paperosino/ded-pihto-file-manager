//! Exercise the real namespace from scripts/test-volume-table.sh.
use hics_fm_vfs::mounts::{cached_plan, invalidate};
use std::{path::Path, process::Command, time::Instant};
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    hics_fm_backend_local::install_mount_reader();
    let initial = cached_plan()?;
    let root = initial.at(Path::new("/")).ok_or("missing root")?;
    if std::env::args().nth(1).as_deref() == Some("bind") {
        let src = Path::new("source").canonicalize()?;
        let dst = Path::new("target space").canonicalize()?;
        let run = |cmd: &str, args: &[&Path]| -> std::io::Result<()> {
            if !Command::new(cmd).args(args).status()?.success() {
                return Err(std::io::Error::other("mount command failed"));
            }
            Ok(())
        };
        let bind = || run("mount", &[Path::new("--bind"), &src, &dst]);
        let remove = || run("umount", &[&dst]);
        bind()?;
        let plan = cached_plan()?;
        let a = plan.at(&src).ok_or("source")?;
        let b = plan.at(&dst).ok_or("target")?;
        assert_eq!(a.key.device, b.key.device);
        assert_ne!(a.key, b.key);
        assert_eq!(b.point, dst);
        remove()?;
        let after = cached_plan()?;
        assert_eq!(after.at(&dst).ok_or("underlying")?.key, a.key);
        bind()?;
        let second = cached_plan()?;
        let c = second.at(&dst).ok_or("remount")?;
        assert_ne!(b.key.unique, c.key.unique);
        assert_eq!(b.id, c.id);
        remove()?;
        println!("PASS bind remount");
    } else if std::env::args().nth(1).as_deref() == Some("burst") {
        let start = Instant::now();
        for _ in 0..100 {
            invalidate();
        }
        cached_plan()?;
        if start.elapsed().as_millis() < 100 {
            return Err("no debounce".into());
        }
        println!("PASS burst");
    } else {
        for _ in 0..10000 {
            let plan = cached_plan()?;
            assert_eq!(plan.at(Path::new("/")).ok_or("missing")?.key, root.key);
        }
        let proc = initial.at(Path::new("/proc/self/status")).ok_or("proc")?;
        assert_eq!(proc.key.filesystem, b"proc");
        assert!(hics_fm_vfs::mounts::pseudo(&proc.key.filesystem), "proc was discoverable");
        let uri = hics_fm_core::Uri::parse("file:///proc/self/status")?;
        use hics_fm_vfs::{Follow, OpContext, StatSync, VfsBackend};
        hics_fm_backend_local::LocalBackend
            .stat(
                &uri,
                Follow::NoFollow,
                StatSync::Cached,
                OpContext::new(hics_fm_core::DirGeneration(1)),
            )
            .await?;
        use std::os::unix::ffi::OsStrExt;
        assert!(
            std::fs::read(std::ffi::OsStr::from_bytes(uri.local_bytes()))?.starts_with(b"Name:"),
            "direct proc path unavailable"
        );
        println!("PASS stable 10000");
    }
    Ok(())
}
