//! Exercise metadata on real Linux objects, outside the pure core suite.
use hics_fm_core::*;
use std::io::{Seek, SeekFrom, Write};
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
/// A real hard link in a directory is counted once, which a naive sum gets wrong.
#[test]
fn a_real_hard_link_pair_counts_once() -> Result<(), std::io::Error> {
    let root = tempfile::tempdir()?;
    let original = root.path().join("original");
    std::fs::write(&original, vec![7u8; 8192])?;
    std::fs::hard_link(&original, root.path().join("copy"))?;
    let mut tally = SizeTally::default();
    for name in ["original", "copy"] {
        let meta = std::fs::metadata(root.path().join(name))?;
        tally.add(Some((meta.dev(), meta.ino())), meta.blocks() * 512, meta.size());
    }
    let single = std::fs::metadata(&original)?;
    assert_eq!(tally.allocated(), single.blocks() * 512, "two names, one file on disk");
    assert_eq!(tally.duplicates(), 1);
    Ok(())
}
/// The allocation, not the logical size, is what a folder occupies — a sparse file
/// demonstrates the difference.
#[test]
fn allocated_and_logical_are_tracked_separately() -> Result<(), std::io::Error> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("hole");
    let mut file = std::fs::File::create(&path)?;
    file.seek(SeekFrom::Start(4 * 1024 * 1024))?;
    file.write_all(b"x")?;
    file.sync_all()?;
    drop(file);
    let stat = std::fs::metadata(&path)?;
    let usage = DiskUsage::from_blocks(stat.size(), stat.blocks());
    let mut tally = SizeTally::default();
    tally.add(Some((1, 1)), usage.allocated, usage.logical);
    assert!(tally.logical() > tally.allocated(), "a hole is logical but not allocated");
    Ok(())
}
/// The badge reflects a real hard link on disk.
#[test]
fn a_real_hard_link_raises_the_count() -> Result<(), std::io::Error> {
    let root = tempfile::tempdir()?;
    let original = root.path().join("original");
    std::fs::write(&original, b"payload")?;
    let before = std::fs::metadata(&original)?.nlink();
    assert!(!has_other_links(u32::try_from(before).ok(), false), "one name, no badge");
    std::fs::hard_link(&original, root.path().join("second"))?;
    let after = u32::try_from(std::fs::metadata(&original)?.nlink()).unwrap_or(0);
    assert_eq!(after, 2, "a hard link raises nlink to two");
    assert!(has_other_links(Some(after), false), "two names, badged");
    Ok(())
}
/// Files do not add links, so a link-count estimate cannot be presented as a total.
/// Filesystems without the subdirectory link-count convention provide no estimate.
#[test]
fn files_do_not_change_the_link_count() -> Result<(), std::io::Error> {
    let root = tempfile::tempdir()?;
    let empty = std::fs::metadata(root.path())?.nlink();
    for name in ["a", "b", "c"] {
        std::fs::write(root.path().join(name), b"x")?;
    }
    assert_eq!(
        std::fs::metadata(root.path())?.nlink(),
        empty,
        "adding files must not change a directory's link count"
    );
    std::fs::create_dir(root.path().join("sub"))?;
    let with_subdirectory = std::fs::metadata(root.path())?.nlink();
    let nlink = u32::try_from(with_subdirectory).map_err(std::io::Error::other)?;
    if empty >= 2 {
        assert_eq!(with_subdirectory, empty + 1, "a subdirectory adds a parent link");
    } else {
        assert_eq!(with_subdirectory, empty, "this filesystem does not count parent links");
        assert_eq!(EntryCount::from_nlink(nlink), None);
    }
    let counted = std::fs::read_dir(root.path())?.collect::<Result<Vec<_>, _>>()?.len() as u64;
    assert_eq!(counted, 4, "the exact count includes three files and one subdirectory");
    assert_eq!(
        EntryCount::best(Some(counted), Some(nlink)),
        Some(EntryCount::Exact(4)),
        "the counted total wins on either filesystem"
    );
    Ok(())
}
/// A real device node reports a major:minor pair, and an ordinary file does not — read
/// from the filesystem rather than assumed from a number in the test.
#[test]
fn a_real_device_node_has_a_pair() -> Result<(), std::io::Error> {
    // /dev/null always exists and is a character device; if it is absent this test
    // says so rather than passing silently.
    let metadata = match std::fs::metadata("/dev/null") {
        Ok(metadata) => metadata,
        Err(error) => {
            hics_fm_core::test_support::skipped(
                "a_real_device_node_has_a_pair",
                &format!("no /dev/null ({error})"),
            );
            return Ok(());
        },
    };
    if !metadata.file_type().is_char_device() {
        hics_fm_core::test_support::skipped(
            "a_real_device_node_has_a_pair",
            "/dev/null is not a character device here",
        );
        return Ok(());
    }
    let rdev = metadata.rdev();
    let major = ((rdev >> 8) & 0xfff) as u32;
    let minor = (rdev & 0xff) as u32;
    let text = device_number(EntryType::Special, (major, minor));
    assert!(text.is_some(), "a device node must report its pair");
    assert_eq!(text.unwrap_or_default(), format!("{major}:{minor}"));

    let root = tempfile::tempdir()?;
    let plain = root.path().join("f");
    std::fs::write(&plain, b"x")?;
    let file_meta = std::fs::metadata(&plain)?;
    assert!(
        device_number(EntryType::File, (major, minor)).is_none(),
        "an ordinary file must not gain a device row"
    );
    assert!(file_meta.blksize() >= 512, "the block size is a real value");
    Ok(())
}
/// REQ-META-009/010: modifying a file's *permissions* moves the inode change time but
/// not the modification time. If the two were conflated, a chmod would look like an
/// edit — exactly the confusion the two separate rows exist to prevent.
#[test]
fn a_permission_change_moves_ctime_but_not_mtime() -> Result<(), std::io::Error> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("f");
    std::fs::write(&path, include_bytes!("fixtures/metadata.txt"))?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640))?;
    let fixed = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
    std::fs::File::open(&path)?.set_modified(fixed)?;
    let before = std::fs::metadata(&path)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    let after = std::fs::metadata(&path)?;
    // Coarse timestamp resolution permits equality. The old, fixed mtime must
    // remain distinguishable from the current inode change time even then.
    assert_eq!(before.mode() & 0o777, 0o640);
    assert_eq!(after.mode() & 0o777, 0o600);
    assert!(after.ctime() >= before.ctime(), "ctime regressed after chmod {before:?} -> {after:?}");
    assert_ne!(after.ctime(), after.mtime());
    assert_eq!(after.modified()?, fixed, "chmod must not look like an edit");
    Ok(())
}
/// The rendering is checked against modes the kernel actually reports for files on
/// disk, not only against numbers written in a test: a mode string that disagrees with
/// `ls -l` is wrong however good the reasoning behind it.
#[test]
fn modes_of_real_files_match_their_permission_bits() -> Result<(), std::io::Error> {
    let root = tempfile::tempdir()?;
    let cases: [(&str, u32, &str, &str); 5] = [
        ("plain", 0o644, "rw-r--r--", "0644"),
        ("suid", 0o4755, "rwsr-xr-x", "4755"),
        ("setgid_nox", 0o2644, "rw-r-Sr--", "2644"),
        ("exec", 0o755, "rwxr-xr-x", "0755"),
        ("private", 0o600, "rw-------", "0600"),
    ];
    for (name, mode, expected, expected_octal) in cases {
        let path = root.path().join(name);
        std::fs::write(&path, b"x")?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode))?;
        let actual_mode = std::fs::metadata(&path)?.permissions().mode() & 0o7777;
        assert_eq!(actual_mode, mode, "{name} did not keep its mode");
        assert_eq!(symbolic_mode(actual_mode), expected, "{name}");
        assert_eq!(octal_mode(actual_mode), expected_octal, "{name}");
    }
    // A directory with the sticky bit set, as `/tmp` has.
    let sticky = root.path().join("sticky");
    std::fs::create_dir(&sticky)?;
    std::fs::set_permissions(&sticky, std::fs::Permissions::from_mode(0o1777))?;
    let mode = std::fs::metadata(&sticky)?.permissions().mode() & 0o7777;
    assert_eq!(symbolic_mode(mode), "rwxrwxrwt");
    Ok(())
}
/// An ordinary file is not sparse even though its allocation is rounded up.
#[test]
fn an_ordinary_file_is_not_sparse() -> Result<(), std::io::Error> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("plain.bin");
    std::fs::write(&path, vec![7u8; 64 * 1024])?;
    let stat = std::fs::metadata(&path)?;
    let usage = DiskUsage::from_blocks(stat.size(), stat.blocks());
    assert_eq!(usage.logical, 64 * 1024);
    assert!(!usage.is_sparse(), "{usage:?}");
    assert_eq!(usage.saving(), 0);
    Ok(())
}
/// A sparse file reports far more logical size than it occupies.
#[test]
fn a_sparse_file_is_detected_and_the_saving_is_reported() -> Result<(), std::io::Error> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("sparse.img");
    let mut file = std::fs::File::create(&path)?;
    // Eight megabytes of hole with four bytes of data at the end.
    file.seek(SeekFrom::Start(8 * 1024 * 1024))?;
    file.write_all(b"data")?;
    file.sync_all()?;
    drop(file);
    let stat = std::fs::metadata(&path)?;
    let usage = DiskUsage::from_blocks(stat.size(), stat.blocks());
    assert!(usage.logical >= 8 * 1024 * 1024, "the logical size is the hole plus data");
    assert!(usage.allocated < usage.logical / 4, "a hole occupies almost nothing: {usage:?}");
    assert!(usage.is_sparse(), "{usage:?}");
    assert!(usage.saving() > 0, "logical hole did not yield positive savings: {usage:?}");
    Ok(())
}
