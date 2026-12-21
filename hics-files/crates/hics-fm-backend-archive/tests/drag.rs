//! Exercise the real aggregate limit with a sparse TAR and an expired active lease.
use hics_fm_backend_archive::{Address, drag};
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::OpContext;
use std::{
    fs::{self, File},
    io::Write,
    os::unix::ffi::OsStrExt,
    time::{Duration, SystemTime},
};

type Test = Result<(), Box<dyn std::error::Error>>;

#[test]
fn aggregate_overflow_rolls_back_first_member() -> Test {
    let base = tempfile::tempdir()?;
    let path = base.path().join("limit.tar");
    let cache = base.path().join("cache");
    let mut file = File::create(&path)?;
    for (name, size) in [("small", 1), ("huge", 2_u64 << 30)] {
        let mut header = tar::Header::new_gnu();
        header.set_path(name)?;
        header.set_size(size);
        header.set_mode(0o644);
        header.set_cksum();
        file.write_all(header.as_bytes())?;
        if size == 1 {
            file.write_all(&[1; 512])?;
        }
    }
    file.set_len((2_u64 << 30) + 2560)?;
    drop(file);
    let root = Address::container_root(&Uri::from_absolute_bytes(path.as_os_str().as_bytes())?)?;
    let members = ["small", "huge"].iter().map(|name| format!("{}{name}", root.as_str())).collect();
    let err = drag::prepare(&cache, members, &OpContext::new(DirGeneration(1)))
        .err()
        .ok_or("accepted oversized offer")?;
    assert_eq!(err.to_string(), "archive drag exceeds 2 GiB");
    assert_eq!(cache.read_dir()?.count(), 0);
    Ok(())
}

#[test]
fn expired_live_session_survives_sweep_and_orphan_does_not() -> Test {
    let base = tempfile::tempdir()?;
    let path = base.path().join("fixture.zip");
    let cache = base.path().join("cache");
    let mut zip = zip::ZipWriter::new(File::create(&path)?);
    zip.start_file("entry", zip::write::SimpleFileOptions::default())?;
    zip.write_all(b"member")?;
    zip.finish()?;
    let root = Address::container_root(&Uri::from_absolute_bytes(path.as_os_str().as_bytes())?)?;
    let offer = drag::prepare(
        &cache,
        vec![format!("{}entry", root.as_str())],
        &OpContext::new(DirGeneration(1)),
    )?;
    assert_eq!(offer.urls().len(), 1);
    let live = cache.read_dir()?.next().ok_or("missing offer")??.path();
    let stale = cache.join("offer-0000000000000000");
    let fresh = cache.join("offer-1111111111111111");
    let link = cache.join("offer-2222222222222222");
    fs::create_dir(&stale)?;
    fs::create_dir(&fresh)?;
    std::os::unix::fs::symlink(base.path(), &link)?;
    for dir in [&stale, &live] {
        File::open(dir)?.set_modified(SystemTime::now() - Duration::from_secs(3700))?;
    }
    drag::sweep(&cache)?;
    assert_eq!(
        stale.symlink_metadata().err().map(|e| e.kind()),
        Some(std::io::ErrorKind::NotFound)
    );
    assert!(fresh.symlink_metadata()?.is_dir(), "fresh export must remain a directory");
    assert!(link.symlink_metadata()?.is_symlink(), "sweep must preserve symbolic links");
    assert_eq!(fs::read(live.join("entry"))?, b"member");
    drop(offer);
    assert_eq!(live.symlink_metadata().err().map(|e| e.kind()), Some(std::io::ErrorKind::NotFound));
    Ok(())
}
