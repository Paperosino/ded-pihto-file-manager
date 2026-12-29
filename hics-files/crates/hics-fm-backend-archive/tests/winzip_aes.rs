//! Independent 7-Zip and Rust fixtures for the encrypted extraction preflight.
use hics_fm_backend_archive::{Address, Archive, ExtractionOptions};
use hics_fm_core::DirGeneration;
use hics_fm_vfs::OpContext;
use std::{
    fs::{self, File},
    io::Write,
    os::unix::fs::PermissionsExt,
    process::{Command, Stdio},
};
use zip::{AesMode, CompressionMethod, ZipWriter, write::SimpleFileOptions};
type Test = Result<(), Box<dyn std::error::Error>>;

#[test]
fn aes_ae1_ae2_verify_all_strengths_crc_and_empty_tag() -> Test {
    for mode in [AesMode::Aes128, AesMode::Aes192, AesMode::Aes256] {
        let root = tempfile::tempdir()?;
        let input = root.path().join("input.zip");
        let mut writer = ZipWriter::new(File::create(&input)?);
        let options = SimpleFileOptions::default().with_aes_encryption(mode, "example");
        writer.start_file("large", options.compression_method(CompressionMethod::Deflated))?;
        let data = b"abc".repeat(256);
        writer.write_all(&data)?;
        writer.start_file("empty", options.compression_method(CompressionMethod::Stored))?;
        writer.finish()?;
        let open =
            || Archive::open(Address::parse(&format!("archive://{}!/", input.display()), 2)?);
        let ctx = OpContext::new(DirGeneration(1));
        assert!(open()?.aes_password_required(), "AES not recognised");
        assert!(!open()?.legacy_password_required(), "AES flagged as ZipCrypto");
        assert!(open()?.plan(ExtractionOptions::default(), &ctx).is_err(), "password bypass");
        let verify = |pw: &[u8]| open()?.plan_with_password(ExtractionOptions::default(), &ctx, pw);
        assert!(verify(b"wrong").is_err(), "bad password accepted");
        let out = tempfile::tempdir_in(root.path())?;
        fs::set_permissions(out.path(), fs::Permissions::from_mode(0o700))?;
        verify(b"example")?.write(&File::open(out.path())?, &ctx, |_| Ok(()))?;
        assert_eq!(fs::read(out.path().join("large"))?, data);
        assert_eq!(fs::metadata(out.path().join("empty"))?.len(), 0);
        let bytes = fs::read(&input)?;
        for version in [1, 2] {
            assert!(
                bytes.windows(8).any(|x| x == [1, 0x99, 7, 0, version, 0, b'A', b'E']),
                "missing AES version"
            );
        }
        let central = bytes.windows(4).position(|x| x == b"PK\x01\x02").ok_or("directory")?;
        let field = bytes.windows(4).position(|x| x == [1, 0x99, 7, 0]).ok_or("AES")?;
        // An empty member has CRC zero under both versions. Change only the
        // central AE-2 version to AE-1 and require agreement with the local header.
        let mut mismatch = bytes.clone();
        let version = mismatch
            .windows(8)
            .rposition(|x| x == [1, 0x99, 7, 0, 2, 0, b'A', b'E'])
            .filter(|&offset| offset >= central)
            .ok_or("missing central AE-2 field")?;
        mismatch[version + 4] = 1;
        fs::write(&input, mismatch)?;
        assert!(verify(b"example").is_err(), "inconsistent AES versions accepted");
        for index in [central - 1, central + 16, field + 8, field + 4, field + 6] {
            let mut bad = bytes.clone();
            bad[index] ^= 1;
            if index == central + 16 {
                bad[14] ^= 1; // Both headers agree on the wrong AE-1 CRC.
            }
            fs::write(&input, bad)?;
            assert!(verify(b"example").is_err(), "corruption accepted at {index}");
        }
    }
    Ok(())
}

#[test]
fn aes_external_7z_rejects_bad_final_tag_before_publication() -> Test {
    let root = tempfile::tempdir()?;
    let dir = root.path();
    let data = b"abcdef".repeat(100);
    fs::write(dir.join("small"), b"xyz")?;
    fs::write(dir.join("second"), &data)?;
    let mut make = Command::new("7z")
        .current_dir(dir)
        .args(["a", "-tzip", "-mem=AES256", "-p", "input.zip", "small", "second"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()?;
    make.stdin.take().ok_or("stdin")?.write_all(b"example\nexample\n")?;
    assert!(make.wait()?.success(), "7z failed to create the AES fixture");
    let input = dir.join("input.zip");
    let ctx = OpContext::new(DirGeneration(1));
    let verify = || {
        Archive::open(Address::parse(&format!("archive://{}!/", input.display()), 2)?)?
            .plan_with_password(ExtractionOptions::default(), &ctx, b"example")
    };
    let output = tempfile::tempdir_in(dir)?;
    fs::set_permissions(output.path(), fs::Permissions::from_mode(0o700))?;
    verify()?.write(&File::open(output.path())?, &ctx, |_| Ok(()))?;
    assert_eq!(fs::read(output.path().join("small"))?, b"xyz");
    assert_eq!(fs::read(output.path().join("second"))?, data);
    let mut bytes = fs::read(&input)?;
    let central = bytes.windows(4).position(|x| x == b"PK\x01\x02").ok_or("central directory")?;
    bytes[central - 1] ^= 1;
    fs::write(&input, bytes)?;
    assert!(verify().is_err(), "damaged final member accepted");
    Ok(())
}
