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
    if case == "chmod" {
        use std::os::unix::fs::MetadataExt;
        let path = "/mnt/foreign-mode";
        let initial = fs::metadata(path)?;
        assert_eq!(initial.uid(), 0, "fixture must belong to root");
        let ctx = OpContext::new(DirGeneration(1));
        let uri = Uri::from_absolute_bytes(path.as_bytes())?;
        let result = LocalBackend.set_mode(&uri, 0o600, false, ctx).await;
        assert!(
            matches!(result, Err(VfsError::PermissionDenied { .. })),
            "foreign chmod must report non-owner: {result:?}"
        );
        assert_eq!(fs::metadata(path)?.mode(), initial.mode(), "foreign file mode changed");
        println!("PASS guest chmod foreign owner");
        return Ok(());
    }
    let root = tempfile::tempdir_in("/mnt")?;
    std::env::set_current_dir(root.path())?;
    let source = root.path().join("source");
    let target = root.path().join("target");
    fs::write(&source, b"keep")?;
    if matches!(case.as_str(), "shared" | "private") {
        use hics_fm_backend_local::trash;
        trash::install_data_home(trash::environment_data_home().ok_or("missing guest data home")?)?;
        let expected = if case == "shared" { "/mnt/.Trash/1000" } else { "/mnt/.Trash-1000" };
        let facts = trash::mount_facts(&source).ok_or("missing mount")?;
        assert_eq!(facts.flags & libc::ST_RDONLY, 0, "writable ext4 misclassified {facts:?}");
        let receipt = trash::trash(&source)?;
        assert!(receipt.info.starts_with(expected), "expected {expected}, got {receipt:?}");
        let body = fs::read_to_string(&receipt.info)?;
        let relative = source.strip_prefix("/mnt")?;
        assert_eq!(
            body.lines().nth(1),
            Some(format!("Path={}", relative.display()).as_str()),
            "mount-relative trash path"
        );
        let location = trash::discover_all()
            .into_iter()
            .find(|item| item.root == Path::new(expected))
            .ok_or("missing mount trash")?;
        let (entries, errors) = trash::list(&location)?;
        assert!(errors.is_empty(), "{errors:?}");
        let item = entries.first().ok_or("missing object")?;
        assert_eq!(item.original, source, "mount resolution");
        trash::restore(item, &source)?;
        assert_eq!(fs::read(&source)?, b"keep", "mount restore");
        println!("PASS guest {case} retained source after trash roundtrip");
        return Ok(());
    }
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
    let Err(error) = remove_checked(&uri, expected, &context()) else {
        return Err("fixture must refuse removal".into());
    };
    let actual = match &error {
        VfsError::Immutable { .. } => "immutable",
        VfsError::PermissionDenied { .. } => "access",
        VfsError::ReadOnly { uri: location, source }
            if location == &uri && source.raw_os_error() == Some(libc::EROFS) =>
        {
            "readonly"
        },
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
        hics_fm_test_fs::assert_absent!(target, "busy source must not publish {target:?}");
    }
    assert_eq!(fs::read(&source)?, b"keep", "{case} lost source bytes");
    println!("PASS guest {case} retained source");
    // Guest disk is discarded, including the mountpoint and the immutable file.
    let _path = root.into_path();
    Ok(())
}
