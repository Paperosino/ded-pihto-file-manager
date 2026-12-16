//! Disk-backed T4 runner, compiled separately and used only in the disposable guest.
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
};

fn base() -> io::Result<PathBuf> {
    let dir = PathBuf::from(
        env::var_os("HICS_TEST_IMG_DIR").unwrap_or_else(|| "/var/tmp/hics-fs".into()),
    );
    if !Path::new("/hics-loop-guest").is_file()
        || !dir.starts_with("/var/tmp")
        || dir.canonicalize()? != dir
    {
        return Err(io::Error::other("requires private guest image directory"));
    }
    Ok(dir)
}

fn run(cmd: &mut Command) -> io::Result<()> {
    let status = cmd.status()?;
    if status.success() { Ok(()) } else { Err(io::Error::other(format!("{cmd:?}: {status}"))) }
}

fn filesystems() -> Vec<&'static str> {
    let mut list = vec!["ext4", "btrfs", "xfs"];
    if Path::new("/f2fs-ready").exists() {
        list.push("f2fs");
    }
    list
}

struct FsFixture {
    image: PathBuf,
    mount: PathBuf,
    mounted: bool,
    owns_mount: bool,
}
impl FsFixture {
    fn new(kind: &str) -> io::Result<Self> {
        let dir = base()?;
        let mount = dir.join(format!("mount-{kind}"));
        let image = dir.join(format!("{kind}.img"));
        let file = fs::File::create_new(&image)?;
        let mut fixture = Self { image, mount, mounted: false, owns_mount: false };
        file.set_len(512 << 20)?;
        drop(file);
        fs::create_dir(&fixture.mount)?;
        fixture.owns_mount = true;
        run(Command::new(format!("/usr/bin/mkfs.{kind}"))
            .arg("-q")
            .arg(if kind == "ext4" { "-F" } else { "-f" })
            .arg(&fixture.image))?;
        run(Command::new("/usr/bin/mount")
            .args(["-t", kind, "-o", "loop,nosuid,nodev"])
            .arg(&fixture.image)
            .arg(&fixture.mount))?;
        fixture.mounted = true;
        let table = fs::read_to_string("/proc/mounts")?;
        let expected = format!(" {} {kind} ", fixture.mount.display());
        if !table.lines().any(|line| line.starts_with("/dev/loop") && line.contains(&expected)) {
            return Err(io::Error::other(format!("wrong mount: expected {expected} in {table}")));
        }
        Ok(fixture)
    }
}
impl Drop for FsFixture {
    fn drop(&mut self) {
        if self.mounted {
            if let Err(error) = run(Command::new("/usr/bin/umount").arg(&self.mount)) {
                eprintln!("retained mounted image {:?}: {error}", self.image);
                return;
            }
        }
        let cleanup = if self.owns_mount { fs::remove_dir(&self.mount) } else { Ok(()) };
        for result in [cleanup, fs::remove_file(&self.image)] {
            if let Err(error) = result {
                eprintln!("fixture cleanup: {error}");
            }
        }
    }
}

fn clean() -> io::Result<()> {
    let dir = base()?;
    let leaks = fs::read_dir(&dir)?.collect::<io::Result<Vec<_>>>()?;
    assert!(leaks.is_empty(), "fixture left paths in {dir:?}: {leaks:?}");
    let mounts = fs::read_to_string("/proc/mounts")?;
    assert!(!mounts.contains("/dev/loop"), "loop mount survived: {mounts}");
    let devices = Command::new("/usr/bin/losetup").arg("-a").output()?;
    assert!(
        devices.status.success() && devices.stdout.is_empty(),
        "expected no attached loops: {devices:?}"
    );
    Ok(())
}

#[test]
#[ignore = "requires root"]
fn fs_fixture_leaks_nothing() -> io::Result<()> {
    clean()?;
    for kind in filesystems() {
        let result = std::panic::catch_unwind(|| {
            let _fixture = FsFixture::new(kind).unwrap();
            std::panic::panic_any("intentional fixture unwind");
        });
        assert_eq!(
            result.err().and_then(|e| e.downcast::<&str>().ok()).map(|e| *e),
            Some("intentional fixture unwind"),
            "fixture creation failed for {kind}"
        );
        clean()?;
    }
    Ok(())
}

#[test]
#[ignore = "requires root"]
fn copy_matrix() -> io::Result<()> {
    for kind in filesystems() {
        clean()?;
        for (binary, name) in [
            (
                "hardlinks",
                "raw_link_shares_inode_and_refuses_every_existing_target_without_following_source_links",
            ),
            ("copy", "exact_raw_names_metadata_and_strict_publication"),
            ("copy", "existing_regular_and_dangling_symlink_are_preserved"),
            ("copy", "sparse_and_all_hole_files_do_not_materialize_holes"),
            ("copy", "clone_policy_tracks_real_filesystem_support_and_byte_fallback"),
            ("copy", "concurrent_publications_have_one_complete_winner"),
            ("metadata", "binary_empty_and_raw_name_attributes_survive_with_private_mode"),
            ("metadata", "access_acl_mask_and_attributes_are_preserved_through_libacl"),
            ("metadata", "acl_and_xattr_preservation_are_independent_options"),
        ] {
            let fixture = FsFixture::new(kind)?;
            let output = Command::new(format!("/usr/bin/{binary}"))
                .env("TMPDIR", &fixture.mount)
                .args(["--exact", name, "--nocapture"])
                .output()?;
            let report = format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(
                output.status.success()
                    && report.contains("test result: ok. 1 passed;")
                    && !report.contains("SKIP"),
                "{kind}/{name}: expected one success, got {report}"
            );
            drop(fixture);
            clean()?;
            println!("PASS {kind}/{name}");
        }
    }
    Ok(())
}
