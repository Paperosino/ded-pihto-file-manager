//! Interrupt the real Edit::Add transaction, including buffered ZIP writes.
use super::{Edit, OpContext, Result, apply, guarded, protection};
use crate::Error;
use hics_fm_core::DirGeneration;
use hics_fm_vfs::VfsError;
use std::{
    cell::Cell,
    fs::{self, File},
    io::{self, Read},
    os::unix::fs::MetadataExt,
    path::Path,
};

// Both formats write the staging descriptor on the thread running apply.
// None disables the hook. Zero arms it for one payload write on this thread.
thread_local! {
    static STOP: Cell<Option<u64>> = const { Cell::new(None) };
}

pub(super) fn after_write(file: &File, ctx: &OpContext) -> io::Result<()> {
    if STOP.get() == Some(0) {
        let bytes = file.metadata()?.len();
        // Beyond both the tiny original TAR and the new local header.
        if bytes >= 64 * 1024 {
            STOP.set(Some(bytes));
            ctx.cancellation.cancel();
        }
    }
    Ok(())
}

fn verify_members(zip: bool, target: &Path, payload: &[u8]) -> Result<()> {
    let file = File::open(target)?;
    let mut added = Vec::new();
    let mut old = Vec::new();
    if zip {
        let mut archive = zip::ZipArchive::new(file)?;
        assert_eq!(archive.len(), 2, "ZIP retry should contain exactly two members");
        archive.by_name("old")?.read_to_end(&mut old)?;
        archive.by_name("new")?.read_to_end(&mut added)?;
    } else {
        let mut archive = tar::Archive::new(file);
        let mut entries = archive.entries()?;
        for (name, data) in [(b"old", &mut old), (b"new", &mut added)] {
            let mut entry = entries.next().ok_or("missing TAR member")??;
            assert_eq!(entry.path_bytes().as_ref(), name, "wrong TAR member in {target:?}");
            entry.read_to_end(data)?;
        }
        assert!(entries.next().transpose()?.is_none(), "unexpected extra TAR member in {target:?}");
    }
    assert_eq!(old, b"original", "retry lost original member of {target:?}");
    assert!(added == payload, "retry published incorrect payload in {target:?}");
    Ok(())
}

fn exercise(name: &str) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let target = dir.path().join(name);
    let part = dir.path().join(format!("{name}.part"));
    let old = dir.path().join("old");
    let new = dir.path().join("new");
    let context = || OpContext::new(DirGeneration(1));
    let early = context();
    early.cancellation.cancel();
    assert!(
        matches!(apply(&target, Edit::Add(&new), &early), Err(Error::Vfs(VfsError::Cancelled))),
        "{name} tried to open a missing archive before checking cancellation"
    );
    fs::write(&old, b"original")?;
    apply(&target, Edit::Create(std::slice::from_ref(&old)), &context())?;
    let original = fs::read(&target)?;
    let inode = fs::metadata(&target)?.ino();
    // Deterministic incompressible blocks force the ZIP buffer to drain before EOF.
    let mut state = 0x1234_5678_u32;
    let mut payload = Vec::with_capacity(crate::DEFAULT_CHUNK * 4);
    for _ in 0..crate::DEFAULT_CHUNK {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        payload.extend_from_slice(&state.to_le_bytes());
    }
    fs::write(&new, &payload)?;
    let unchanged = |phase: &str| -> Result<()> {
        assert_eq!(fs::metadata(&target)?.ino(), inode, "{name} replaced inode at {phase}");
        assert_eq!(fs::read(&target)?, original, "{name} changed bytes at {phase}");
        assert!(
            matches!(fs::symlink_metadata(&part), Err(e) if e.kind() == io::ErrorKind::NotFound),
            "{name} left staging entry at {phase}"
        );
        Ok(())
    };
    assert!(
        matches!(apply(&target, Edit::Add(&new), &early), Err(Error::Vfs(VfsError::Cancelled))),
        "{name} did not reject a pre-cancelled addition"
    );
    unchanged("entry")?;

    let writing = context();
    STOP.set(Some(0));
    let result = apply(&target, Edit::Add(&new), &writing);
    let staged = STOP.take().ok_or("missing write observation")?;
    assert!(
        staged > 0 && staged < payload.len() as u64 && writing.cancellation.is_cancelled(),
        "{name} did not cancel during payload write, staged {staged} bytes"
    );
    assert!(
        matches!(&result, Err(Error::Io(e) | Error::Zip(zip::result::ZipError::Io(e)))
            if matches!(e.get_ref().and_then(|cause| cause.downcast_ref::<VfsError>()),
                Some(VfsError::Cancelled))),
        "{name} failed to stop at the next I/O boundary, got {result:?}"
    );
    unchanged("write")?;

    let late = context();
    let mut checks = 0;
    let result = guarded(&target, Edit::Add(&new), &late, None, None, |file, uri| {
        protection(file, uri)?;
        checks += 1;
        if checks == 2 {
            verify_members(name.ends_with(".zip"), &part, &payload)?;
            late.cancellation.cancel();
        }
        Ok(())
    });
    assert_eq!(checks, 2, "{name} never reached final protection check");
    assert!(
        matches!(&result, Err(Error::Vfs(VfsError::Cancelled))),
        "{name} did not stop before rename, got {result:?}"
    );
    unchanged("before rename")?;
    apply(&target, Edit::Add(&new), &context())?;
    verify_members(name.ends_with(".zip"), &target, &payload)
}

#[test]
fn zip_add_cancel_preserves_original_and_retries() -> Result<()> {
    exercise("test.zip")
}

#[test]
fn tar_add_cancel_preserves_original_and_retries() -> Result<()> {
    exercise("test.tar")
}
