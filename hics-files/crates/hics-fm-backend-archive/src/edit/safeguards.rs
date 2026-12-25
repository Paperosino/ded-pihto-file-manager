//! safeguards module for edit.
use super::*;
use hics_fm_core::DirGeneration;
use hics_fm_vfs::VfsError;
use std::fs as disk;

#[test]
fn guarded_publication() -> Result<()> {
    for name in ["example.zip", "example.tar"] {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let target = root.join(name);
        let input = root.join("input");
        disk::write(&input, b"payload")?;
        let ctx = OpContext::new(DirGeneration(1));
        apply(&target, Edit::Create(std::slice::from_ref(&input)), &ctx)?;
        let added = root.join("extra");
        disk::write(&added, b"new")?;
        let action = || {
            if name.ends_with(".zip") { Edit::Rename("input", "new") } else { Edit::Add(&added) }
        };
        let original = disk::read(&target)?;
        let inode = disk::metadata(&target)?.ino();
        for (flag, code) in [
            (libc::STATX_ATTR_IMMUTABLE, "vfs.immutable"),
            (libc::STATX_ATTR_APPEND, "vfs.append_only"),
        ] {
            for fail in 1..=2 {
                let mut count = 0;
                let err = guarded(&target, action(), &ctx, None, |file, uri| {
                    protection(file, uri)?;
                    count += 1;
                    assert_eq!(file.metadata()?.ino(), inode, "wrong protected object");
                    assert_eq!(
                        disk::read_dir(root)?.collect::<io::Result<Vec<_>>>()?.len(),
                        count + 2,
                        "unexpected staging phase"
                    );
                    let flag = u64::try_from(flag)?;
                    hics_fm_vfs::check_mutation_flags(
                        flag,
                        if count == fail { flag } else { 0 },
                        uri,
                    )?;
                    Ok(())
                })
                .err()
                .ok_or("published protected archive")?;
                assert_eq!(
                    err.downcast_ref::<VfsError>().map(VfsError::code),
                    Some(code),
                    "wrong refusal: {err}"
                );
                assert_eq!(count, fail, "wrong phase");
                assert_eq!(disk::metadata(&target)?.ino(), inode, "changed inode");
                assert_eq!(disk::read(&target)?, original, "changed bytes");
                assert_eq!(
                    disk::read_dir(root)?.collect::<io::Result<Vec<_>>>()?.len(),
                    3,
                    "part leaked"
                );
            }
        }
        apply(&target, action(), &ctx)?;
        assert_ne!(disk::read(&target)?, original, "unprotected edit ignored");
    }
    Ok(())
}

#[test]
fn resolution_budget() {
    use rustix::io::Errno;
    for (errno, limit) in [(Errno::AGAIN, 4), (Errno::ACCESS, 1)] {
        let mut calls = 0;
        let result = retry(|| {
            calls += 1;
            Err::<(), _>(errno)
        });
        assert_eq!(result, Err(errno), "lost errno");
        assert_eq!(calls, limit, "wrong retry budget");
    }
}

#[test]
fn confined_create() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let dest = root.join("real");
    disk::create_dir(&dest)?;
    let link = root.join("link");
    std::os::unix::fs::symlink(&dest, &link)?;
    let ctx = OpContext::new(DirGeneration(1));
    let input = root.join("input");
    disk::write(&input, b"source")?;
    let create = |p: &Path| apply(p, Edit::Create(std::slice::from_ref(&input)), &ctx);
    assert!(create(&link.join("x.zip")).is_err(), "followed linked parent");
    let file = dest.join("x.zip");
    disk::OpenOptions::new().create_new(true).write(true).open(&file)?.write_all(b"winner")?;
    assert!(create(&file).is_err(), "overwrote competitor");
    assert_eq!(disk::read(file)?, b"winner", "competitor lost");
    assert_eq!(disk::read_dir(dest)?.collect::<io::Result<Vec<_>>>()?.len(), 1, "leaked staging");
    Ok(())
}
