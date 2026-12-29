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

// Cross the 256-member window with a short tail. Unpadded names make sorting
// by filename instead of using central-directory order observable.
const SMALL_COUNT: usize = 259;
type Test = Result<(), Box<dyn std::error::Error>>;
type Names = std::collections::BTreeSet<std::ffi::OsString>;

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
    let mut options = ExtractionOptions::default();
    options.preserve_suid = true;
    let plan = Archive::open(address)?.plan(options, &ctx)?;
    plan.write(&File::open(output.path())?, &ctx, |_| Ok(()))?;
    let preserved = fs::metadata(output.path().join("suid"))?.mode() & 0o7777;
    assert_eq!(preserved & 0o4000, 0o4000, "SUID was not preserved: {preserved:o}");
    Ok(())
}

fn small_zip(
    dir: &std::path::Path,
    corrupt: Option<usize>,
) -> Result<Archive, Box<dyn std::error::Error>> {
    let stage = dir.join("stage");
    fs::create_dir(&stage)?;
    fs::set_permissions(&stage, fs::Permissions::from_mode(0o700))?;
    let path = dir.join("small.zip");
    let mut writer = ZipWriter::new(File::create(&path)?);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for i in 0..SMALL_COUNT {
        writer.start_file(format!("entry{i}"), options)?;
        writer.write_all(&u16::try_from(i)?.to_le_bytes().repeat(2048))?;
    }
    drop(writer.finish()?);
    if let Some(i) = corrupt {
        // Locate the payload independently of the extractor and leave both headers intact.
        use std::os::unix::fs::FileExt;
        let mut reader = zip::ZipArchive::new(File::open(&path)?)?;
        let offset = reader.by_index(i)?.data_start().ok_or("missing ZIP data offset")?;
        File::options().write(true).open(&path)?.write_all_at(&[0xff], offset)?;
    }
    Ok(Archive::open(Address::parse(&format!("archive://{}!/", path.display()), 2)?)?)
}

fn visible_names(dir: &std::path::Path) -> std::io::Result<Names> {
    fs::read_dir(dir)?.map(|entry| entry.map(|e| e.file_name())).collect()
}

#[test]
fn small_zip_progress_is_in_order_and_never_precedes_or_batches_publication() -> Test {
    let dir = tempfile::tempdir()?;
    let stage = dir.path().join("stage");
    let ctx = OpContext::new(DirGeneration(1));
    let plan = small_zip(dir.path(), None)?.plan(ExtractionOptions::default(), &ctx)?;
    let mut expected = Names::new();
    plan.write(&File::open(&stage)?, &ctx, |step| {
        let i = expected.len();
        let name = format!("entry{i}");
        assert_eq!(step.path(), name.as_bytes(), "progress order at {i}");
        let data = fs::read(stage.join(&name))?;
        assert_eq!(data.len(), 4096, "incomplete entry {i}");
        let marker = u16::try_from(i).map_err(std::io::Error::other)?.to_le_bytes();
        assert!(data.as_chunks::<2>().0.iter().all(|pair| *pair == marker), "wrong bytes at {i}");
        expected.insert(name.into());
        assert_eq!(visible_names(&stage)?, expected, "publication ahead of progress at {i}");
        Ok(())
    })?;
    assert_eq!(expected.len(), SMALL_COUNT, "missing progress for short final window");
    assert_eq!(visible_names(&stage)?, expected, "unexpected final stage contents");
    Ok(())
}

#[test]
fn small_zip_interruptions_stop_before_the_next_link() -> Test {
    use hics_fm_backend_archive::Error;
    for (after, fault) in [(1, "cancel"), (255, "collision"), (256, "callback"), (257, "replace")] {
        let dir = tempfile::tempdir()?;
        let stage = dir.path().join("stage");
        let ctx = OpContext::new(DirGeneration(1));
        let plan = small_zip(dir.path(), None)?.plan(ExtractionOptions::default(), &ctx)?;
        let mut expected = Names::new();
        let next = format!("entry{after}");
        let result = plan.write(&File::open(&stage)?, &ctx, |step| {
            let name = format!("entry{}", expected.len());
            assert_eq!(step.path(), name.as_bytes(), "wrong progress before {fault}");
            expected.insert(name.into());
            if expected.len() == after {
                match fault {
                    "cancel" => ctx.cancellation.cancel(),
                    "collision" => File::create_new(stage.join(&next))?.write_all(b"sentinel")?,
                    "callback" => return Err(std::io::Error::other("stop progress")),
                    _ => {
                        let input = dir.path().join("small.zip");
                        let moved = dir.path().join("previous.zip");
                        fs::rename(&input, &moved)?;
                        fs::write(input, b"replacement")?;
                        // Invalidate the pinned file even on a coarse timestamp filesystem.
                        File::options().append(true).open(moved)?.write_all(b"!")?;
                    },
                }
            }
            Ok(())
        });
        assert_eq!(expected.len(), after, "unexpected progress for {fault}: {result:?}");
        let error = result.err().ok_or("interruption was ignored")?;
        let cause = match &error {
            Error::Member { index, source } => {
                assert_eq!(*index, after + 1, "wrong failed member for {fault}");
                source.as_ref()
            },
            other => other,
        };
        match fault {
            "cancel" => assert!(
                matches!(cause, Error::Vfs(hics_fm_vfs::VfsError::Cancelled)),
                "wrong cancellation: {error}"
            ),
            "collision" => {
                assert!(
                    matches!(cause, Error::System(rustix::io::Errno::EXIST)),
                    "wrong collision: {error}"
                );
                assert_eq!(fs::read(stage.join(&next))?, b"sentinel", "existing file replaced");
                expected.insert(next.into());
            },
            "callback" => assert_eq!(cause.to_string(), "stop progress", "lost callback failure"),
            _ => assert_eq!(cause.to_string(), "archive changed; reopen it", "wrong archive error"),
        }
        assert_eq!(visible_names(&stage)?, expected, "unreported publication after {fault}");
    }
    Ok(())
}

#[test]
fn small_zip_crc_error_is_indexed_and_only_reporting_mode_continues() -> Test {
    use hics_fm_backend_archive::Error;
    const BAD: usize = 32;
    for aggregate in [false, true] {
        let dir = tempfile::tempdir()?;
        let stage = dir.path().join("stage");
        let ctx = OpContext::new(DirGeneration(1));
        let plan = small_zip(dir.path(), Some(BAD))?.plan(ExtractionOptions::default(), &ctx)?;
        let root = File::open(&stage)?;
        let mut events = Vec::new();
        let mut record = |step: &hics_fm_backend_archive::Step, ok| {
            events.push((step.path().to_vec(), ok));
            Ok(())
        };
        let result = if aggregate {
            plan.write_report(&root, &ctx, record)
        } else {
            plan.write(&root, &ctx, |step| record(step, true))
        };
        assert!(
            matches!(&result, Err(Error::Member { index, source }) if *index == BAD+1 && matches!(source.as_ref(), Error::Invalid("ZIP entry size or CRC mismatch"))),
            "expected CRC failure for damaged member, aggregate={aggregate}: {result:?}"
        );
        let count = if aggregate { SMALL_COUNT } else { BAD };
        let expected =
            (0..count).map(|i| (format!("entry{i}").into_bytes(), i != BAD)).collect::<Vec<_>>();
        assert_eq!(events, expected, "wrong CRC progress, aggregate={aggregate}");
        let names =
            (0..count).filter(|&i| i != BAD).map(|i| format!("entry{i}").into()).collect::<Names>();
        assert_eq!(visible_names(&stage)?, names, "wrong CRC publication, aggregate={aggregate}");
    }
    Ok(())
}
