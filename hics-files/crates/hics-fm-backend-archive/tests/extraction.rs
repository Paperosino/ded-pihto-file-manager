//! Exercise substitution and cancellation between deterministic extraction steps.
use hics_fm_backend_archive::{Address, Archive, ExtractionOptions};
use hics_fm_core::DirGeneration;
use hics_fm_vfs::OpContext;
use std::{
    fs::{self, File},
    io::Write,
    os::unix::fs::{MetadataExt, PermissionsExt, symlink},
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

#[test]
fn legacy_zip_preflight_checks_all_members_before_publication() -> Test {
    use std::process::{Command, Stdio};
    let root = tempfile::tempdir()?;
    let dir = root.path();
    let data = b"abcdef".repeat(12);
    fs::write(dir.join("small"), b"xyz")?;
    fs::write(dir.join("second"), &data)?;
    let mut make = Command::new("7z")
        .current_dir(dir)
        .args(["a", "-tzip", "-mem=ZipCrypto", "-p", "input.zip", "small", "second"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()?;
    make.stdin.take().ok_or("stdin")?.write_all(b"example\nexample\n")?;
    assert!(make.wait()?.success(), "7z failed to create the legacy fixture");
    let input = dir.join("input.zip");
    let open = || Archive::open(Address::parse(&format!("archive://{}!/", input.display()), 2)?);
    let ctx = OpContext::new(DirGeneration(1));
    assert!(open()?.legacy_password_required(), "missing ZipCrypto challenge");
    assert!(
        open()?.plan(ExtractionOptions::default(), &ctx).is_err(),
        "passwordless plan accepted encrypted members"
    );
    let verify =
        |password: &[u8]| open()?.plan_with_password(ExtractionOptions::default(), &ctx, password);
    assert!(verify(b"wrong").is_err(), "wrong password accepted");
    let output = tempfile::tempdir_in(dir)?;
    fs::set_permissions(output.path(), fs::Permissions::from_mode(0o700))?;
    verify(b"example")?.write(&File::open(output.path())?, &ctx, |_| Ok(()))?;
    assert_eq!(fs::read(output.path().join("small"))?, b"xyz");
    assert_eq!(fs::read(output.path().join("second"))?, data);
    let mut bytes = fs::read(&input)?;
    let central = bytes.windows(4).position(|x| x == b"PK\x01\x02").ok_or("central directory")?;
    bytes[central - 1] ^= 1;
    fs::write(&input, bytes)?;
    assert!(verify(b"example").is_err(), "damaged final member accepted");
    Ok(())
}

#[test]
fn archive_extraction_strips_suid_by_default_and_preserves_when_requested() -> Test {
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("input.tar");
    let mut builder = tar::Builder::new(File::create(&input)?);
    let mut header = tar::Header::new_gnu();
    header.set_path("suid")?;
    header.set_size(3);
    header.set_mode(0o4755);
    header.set_cksum();
    builder.append(&header, b"abc".as_slice())?;
    builder.finish()?;
    let ctx = OpContext::new(DirGeneration(1));
    let address = Address::parse(&format!("archive://{}!/", input.display()), 2)?;
    let output = tempfile::tempdir_in(dir.path())?;
    fs::set_permissions(output.path(), fs::Permissions::from_mode(0o700))?;
    let plan = Archive::open(address.clone())?.plan(ExtractionOptions::default(), &ctx)?;
    plan.write(&File::open(output.path())?, &ctx, |_| Ok(()))?;
    let default_mode = fs::metadata(output.path().join("suid"))?.mode() & 0o7777;
    assert_eq!(default_mode & 0o6000, 0, "default extraction kept SUID/SGID: {default_mode:o}");
    let output = tempfile::tempdir_in(dir.path())?;
    fs::set_permissions(output.path(), fs::Permissions::from_mode(0o700))?;
    let options = ExtractionOptions { preserve_suid: true, ..ExtractionOptions::default() };
    let plan = Archive::open(address)?.plan(options, &ctx)?;
    plan.write(&File::open(output.path())?, &ctx, |_| Ok(()))?;
    let preserved = fs::metadata(output.path().join("suid"))?.mode() & 0o7777;
    assert_eq!(preserved & 0o4000, 0o4000, "SUID was not preserved: {preserved:o}");
    Ok(())
}
