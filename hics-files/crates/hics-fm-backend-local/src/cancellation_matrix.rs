//! Interrupt real descriptor-relative operations at their syscall and validation boundaries.
use super::{ListStep, list_directory, rename, sys};
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{Follow, ListOptions, LocalIdentity, OpContext, RenameFlags, StatSync, VfsError};
use std::{cell::RefCell, fs, os::unix::fs::symlink, path::Path};
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn uri(path: &Path) -> Test<Uri> {
    Ok(Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())?)
}

fn identity(path: &Path) -> Test<LocalIdentity> {
    sys::stat_at(libc::AT_FDCWD, uri(path)?.local_bytes(), Follow::NoFollow, StatSync::Refresh)?
        .local_identity
        .ok_or_else(|| "fixture has no identity".into())
}

fn released(root: &Path) -> Test {
    for fd in fs::read_dir("/proc/self/fd")? {
        if let Ok(path) = fs::read_link(fd?.path()) {
            assert!(!path.starts_with(root), "request retained a fixture descriptor: {path:?}");
        }
    }
    Ok(())
}

#[test]
fn guarded_directory_move_cancels_before_rename_and_reports_committed_name_afterwards() -> Test {
    use rename::Step::*;
    for step in [
        Admission,
        SourceParent,
        TargetParent,
        NamePolicy,
        SourceGuard,
        TargetGuard,
        SourceStat,
        Ancestry,
        Pinned,
        Descriptor,
        NameChecked,
        Committed,
    ] {
        let root = tempfile::tempdir()?;
        let source = root.path().join("src");
        let parent = root.path().join("other");
        let target = parent.join("dst");
        fs::create_dir(&source)?;
        fs::create_dir(&parent)?;
        fs::write(source.join("payload"), b"keep")?;
        let id = identity(&source)?;
        let mut cx = OpContext::new(DirGeneration(9));
        cx.rename_source_guard = Some((uri(root.path())?, identity(root.path())?));
        cx.destination_guard = Some((uri(&parent)?, identity(&parent)?));
        let result = rename::rename_inner(
            uri(&source)?,
            uri(&target)?,
            RenameFlags::NoReplaceChecked { expected_source: id },
            &cx,
            |at| {
                if at == step {
                    cx.cancellation.cancel();
                }
            },
        );
        assert!(cx.cancellation.is_cancelled(), "missed move stage {step:?}: {result:?}");
        let kept = if step == Committed {
            result?;
            hics_fm_test_fs::assert_absent!(source, "old name remained after commit");
            target
        } else {
            assert!(matches!(result, Err(VfsError::Cancelled)), "move {step:?}: {result:?}");
            hics_fm_test_fs::assert_absent!(target, "premature move at {step:?}");
            source
        };
        assert_eq!(identity(&kept)?, id, "changed inode at {step:?}");
        assert_eq!(fs::read(kept.join("payload"))?, b"keep");
        released(root.path())?;
    }
    Ok(())
}

#[test]
fn guarded_unlink_and_rmdir_honour_cancellation_without_touching_referents() -> Test {
    use sys::removal::Step::*;
    for step in [
        Admission,
        Parent,
        Pinned,
        Descriptor,
        DescriptorIdentity,
        DescriptorFlags,
        DescriptorType,
        Name,
        NameIdentity,
        NameFlags,
        NameType,
        Committed,
    ] {
        for kind in ["file", "link", "directory"] {
            let root = tempfile::tempdir()?;
            let victim = root.path().join("victim");
            let other = root.path().join("keep");
            fs::write(&other, b"outside")?;
            match kind {
                "file" => fs::write(&victim, b"original")?,
                "link" => symlink("keep", &victim)?,
                _ => fs::create_dir(&victim)?,
            }
            let id = identity(&victim)?;
            let cx = OpContext::new(DirGeneration(5));
            let result =
                sys::removal::remove_one(&uri(&victim)?, id, &cx, kind == "directory", |at| {
                    if at == step {
                        cx.cancellation.cancel();
                    }
                });
            assert!(cx.cancellation.is_cancelled(), "missed {kind} stage {step:?}: {result:?}");
            if step == Committed {
                result?;
                hics_fm_test_fs::assert_absent!(victim, "removed name remained after commit");
            } else {
                assert!(
                    matches!(result, Err(VfsError::Cancelled)),
                    "remove {kind} at {step:?}: {result:?}"
                );
                assert_eq!(identity(&victim)?, id, "changed {kind} identity at {step:?}");
                match kind {
                    "file" => assert_eq!(fs::read(&victim)?, b"original"),
                    "link" => assert_eq!(fs::read_link(&victim)?, Path::new("keep")),
                    _ => assert_eq!(fs::read_dir(&victim)?.count(), 0),
                }
            }
            assert_eq!(fs::read(other)?, b"outside");
            released(root.path())?;
        }
    }
    Ok(())
}

#[test]
fn cancelled_listing_never_sends_another_batch_or_false_completion() -> Test {
    use ListStep::*;
    for step in [
        Admission, Pinned, Opened, Volume, Identity, Read, Decoded, Names, Attributes, Link, Batch,
        End,
    ] {
        let root = tempfile::tempdir()?;
        let file = root.path().join("file");
        let link = root.path().join("link");
        fs::write(&file, b"keep")?;
        symlink("file", &link)?;
        let mut options = ListOptions::default();
        options.expected_directory = Some(identity(root.path())?);
        options.batch_max = 1;
        options.stat_all = true;
        let cx = OpContext::new(DirGeneration(3));
        let delivered = RefCell::new(Vec::new());
        let result = list_directory(
            &uri(root.path())?,
            &options,
            &cx,
            &|item| {
                let batch = item?;
                assert!(!cx.cancellation.is_cancelled(), "late batch after {step:?}");
                assert!(!batch.complete, "cancelled listing completed at {step:?}");
                delivered.borrow_mut().extend(batch.entries);
                Ok(())
            },
            None,
            None,
            (sys::read_directory, |at| {
                if at == step {
                    cx.cancellation.cancel();
                }
            }),
        );
        assert!(cx.cancellation.is_cancelled(), "missed listing step {step:?}");
        assert!(matches!(result, Err(VfsError::Cancelled)), "listing {step:?}: {result:?}");
        if step == End {
            assert_eq!(delivered.borrow().len(), 2);
        }
        assert_eq!(fs::read(&file)?, b"keep");
        assert_eq!(fs::read_link(&link)?, Path::new("file"));
        assert_eq!(fs::read_dir(root.path())?.count(), 2);
        released(root.path())?;
    }
    Ok(())
}
