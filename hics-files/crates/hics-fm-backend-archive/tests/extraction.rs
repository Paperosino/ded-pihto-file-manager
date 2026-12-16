//! Exercise substitution and cancellation between deterministic extraction steps.
use hics_fm_backend_archive::{Address, Archive, ExtractionOptions};
use hics_fm_core::DirGeneration;
use hics_fm_vfs::OpContext;
use std::{
    fs::{self, File},
    io::Write,
    os::unix::fs::{PermissionsExt, symlink},
};
use zip::{ZipWriter, write::SimpleFileOptions};
type Test = Result<(), Box<dyn std::error::Error>>;

#[test]
fn replacing_a_created_directory_never_redirects_the_next_write() -> Test {
    for replacement in ["symlink", "directory", "leaf", "cancel"] {
        let dir = tempfile::tempdir()?;
        let output = tempfile::tempdir_in(dir.path())?;
        fs::set_permissions(output.path(), fs::Permissions::from_mode(0o700))?;
        let mut injected = false;
        let input = dir.path().join("input.zip");
        let victim = dir.path().join("outside");
        fs::write(&victim, b"original")?;
        let mut writer = ZipWriter::new(File::create(&input)?);
        writer.start_file("sub/outside", SimpleFileOptions::default())?;
        writer.write_all(b"member")?;
        writer.finish()?;
        let ctx = OpContext::new(DirGeneration(1));
        let address = Address::parse(&format!("archive://{}!/", input.display()), 2)?;
        let plan = Archive::open(address)?.plan(ExtractionOptions::default(), &ctx)?;
        let sub = output.path().join("sub");
        let result = plan.write(&File::open(output.path())?, &ctx, |step| {
            if step.directory() {
                injected = true;
                match replacement {
                    "leaf" => symlink(&victim, sub.join("outside"))?,
                    "cancel" => ctx.cancellation.cancel(),
                    other => {
                        fs::rename(&sub, output.path().join("old"))?;
                        if other == "symlink" {
                            symlink(dir.path(), &sub)?;
                        } else {
                            fs::create_dir(&sub)?;
                        }
                    },
                }
            }
            Ok(())
        });
        assert!(injected, "did not reach injection point for {replacement}: {result:?}");
        assert!(result.is_err(), "expected refusal after {replacement}, got {result:?}");
        assert_eq!(fs::read(&victim)?, b"original", "external file after {replacement}");
        if replacement == "directory" || replacement == "cancel" {
            assert_eq!(
                sub.join("outside").symlink_metadata().map(|m| m.file_type()).map_err(|e| e.kind()),
                Err(std::io::ErrorKind::NotFound),
                "unexpected entry or lookup failure after {replacement} in {sub:?}"
            );
        }
        if replacement == "leaf" {
            assert!(sub.join("outside").is_symlink(), "existing leaf link replaced");
        }
    }
    Ok(())
}
