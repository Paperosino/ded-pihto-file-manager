//! Disposable ext4 fixture for scripts/test-removal-guest.sh.
use hics_fm_backend_local::{LocalBackend, remove_checked};
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{Follow, OpContext, StatSync, VfsBackend, VfsError};
use std::{fs, io, path::Path, process::Command};

fn command(program: &str, args: &[&str]) -> io::Result<()> {
    if !Command::new(program).args(args).status()?.success() {
        return Err(io::Error::other(format!("{program} {args:?} failed")));
    }
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let case = std::env::args().nth(1).ok_or("fixture case required")?;
    if !Path::new("/removal-guest").is_file() {
        return Err("guest only".into());
    }
    let root = tempfile::tempdir_in("/mnt")?;
    std::env::set_current_dir(root.path())?;
    let source = root.path().join("source");
    let target = root.path().join("target");
    fs::write(&source, b"keep")?;
    match case.as_str() {
        "immutable" => command("chattr", &["+i", "source"])?,
        "busy" => command("mount", &["--bind", "source", "source"])?,
        "readonly" => command("mount", &["-o", "remount,ro", "/dev/vdb", "/mnt"])?,
        "access" => command("chmod", &["0555", "."])?,
        _ => return Err("unknown fixture".into()),
    }
    let uri = Uri::from_absolute_bytes(source.as_os_str().as_encoded_bytes())?;
    let context = || OpContext::new(DirGeneration(1));
    let expected = LocalBackend
        .stat(&uri, Follow::NoFollow, StatSync::Refresh, context())
        .await?
        .local_identity
        .ok_or("missing statx identity")?;
    let Err(error) = remove_checked(&uri, expected) else {
        return Err("fixture must refuse removal".into());
    };
    let actual = match &error {
        VfsError::Immutable { .. } => "immutable",
        VfsError::PermissionDenied { .. } => "access",
        VfsError::Io { source, .. } if source.raw_os_error() == Some(libc::EROFS) => "readonly",
        VfsError::Io { source, .. } if source.raw_os_error() == Some(libc::EBUSY) => "busy",
        _ => "unexpected",
    };
    assert_eq!(actual, case, "removal error {error:?}");
    if case == "busy" {
        let dest = Uri::from_absolute_bytes(target.as_os_str().as_encoded_bytes())?;
        let moved = LocalBackend.move_entry(&uri, &dest, context()).await;
        assert!(
            matches!(&moved,Err(VfsError::Io{source,..}) if source.raw_os_error()==Some(libc::EBUSY)),
            "expected busy move, got {moved:?}"
        );
        assert!(!target.try_exists()?);
    }
    assert_eq!(fs::read(&source)?, b"keep", "{case} lost source bytes");
    println!("PASS guest {case} retained source");
    // Guest disk is discarded, including the mountpoint and the immutable file.
    let _path = root.into_path();
    Ok(())
}
