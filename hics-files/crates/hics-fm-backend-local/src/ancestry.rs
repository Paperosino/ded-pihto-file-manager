//! Bounded descriptor-relative destination ancestry observation; never a namespace lease.
use hics_fm_core::Uri;
use hics_fm_vfs::{EntryKind, Follow, LocalIdentity, OpContext, StatSync, VfsError};
use std::{collections::HashSet, fs::File, os::fd::AsRawFd};

fn key(id: LocalIdentity) -> (u32, u32, u64) {
    (id.device_major, id.device_minor, id.inode)
}
fn identity(file: &File, uri: &Uri) -> Result<LocalIdentity, VfsError> {
    let metadata = crate::sys::stat_at(file.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
        .map_err(|e| VfsError::from_io(e, uri))?;
    if metadata.kind != EntryKind::Directory {
        return Err(VfsError::DestinationChanged { uri: uri.clone() });
    }
    metadata
        .local_identity
        .ok_or_else(|| VfsError::InvalidInput("directory identity unavailable".into()))
}
pub(crate) fn check(
    directory: Uri,
    expected: LocalIdentity,
    sources: Vec<LocalIdentity>,
    context: OpContext,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), VfsError>> + Send + Sync>> {
    let worker_context = context.clone();
    crate::blocking::run(context, move || {
        if sources.is_empty() || sources.len() > 1_000_000 {
            return Err(VfsError::InvalidInput("invalid source ancestry budget".into()));
        }
        let forbidden: HashSet<_> = sources.into_iter().map(key).collect();
        worker_context.blocking_copy_step()?;
        let current = crate::namespace::open(directory.local_bytes(), &directory)?;
        let initial = identity(&current, &directory)?;
        if !expected.matches_observation(initial) {
            return Err(VfsError::DestinationChanged { uri: directory });
        }
        walk(current, &directory, &forbidden, &worker_context)?;
        // Revalidate the caller's path before returning an observation.
        let reopened = crate::namespace::open(directory.local_bytes(), &directory)?;
        if !expected.matches_observation(identity(&reopened, &directory)?) {
            return Err(VfsError::DestinationChanged { uri: directory });
        }
        Ok(())
    })
}

pub(crate) fn guard_move(
    destination: &File,
    directory: &Uri,
    source: LocalIdentity,
    context: &OpContext,
) -> Result<(), VfsError> {
    let current = destination.try_clone().map_err(|e| VfsError::from_io(e, directory))?;
    walk(current, directory, &HashSet::from([key(source)]), context)
}

fn walk(
    current: File,
    directory: &Uri,
    forbidden: &HashSet<(u32, u32, u64)>,
    worker_context: &OpContext,
) -> Result<(), VfsError> {
    let start = current.try_clone().map_err(|e| VfsError::from_io(e, directory))?;
    let chain = trace_ancestry(start, directory, forbidden, worker_context)?;
    verify_ancestry(current, directory, forbidden, worker_context, &chain)
}

// Keep the two kernel ID spaces distinct. A legacy ID is observational
// only, never persisted or used as a unique ID outside this walk.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Mount {
    Unique(u64),
    Legacy(u64),
}

type Location = ((u32, u32, u64), Mount);

fn locate(file: &File, id: LocalIdentity, uri: &Uri) -> Result<Location, VfsError> {
    let mount = match id.mount_id {
        Some(unique) => Mount::Unique(unique),
        None => Mount::Legacy(
            crate::listing_volume::pinned_mount_id(file).map_err(|e| VfsError::from_io(e, uri))?,
        ),
    };
    Ok((key(id), mount))
}

// An ancestor can move while the destination inode stays unchanged. Recheck
// from the pinned directory, including mount transitions and the root.
fn verify_ancestry(
    current: File,
    directory: &Uri,
    forbidden: &HashSet<(u32, u32, u64)>,
    worker_context: &OpContext,
    expected: &[Location],
) -> Result<(), VfsError> {
    let observed = trace_ancestry(current, directory, forbidden, worker_context)?;
    if observed.as_slice() != expected {
        return Err(VfsError::DestinationChanged { uri: directory.clone() });
    }
    Ok(())
}

// A detached mount can also have a self-parenting top directory. Only the
// process root can terminate a successful walk. Recheck it on each pass.
fn verify_root(location: Location, directory: &Uri) -> Result<(), VfsError> {
    let root = crate::namespace::open(b"/", directory)?;
    let id = identity(&root, directory)?;
    if location != locate(&root, id, directory)? {
        return Err(VfsError::DestinationChanged { uri: directory.clone() });
    }
    Ok(())
}

fn trace_ancestry(
    current: File,
    directory: &Uri,
    forbidden: &HashSet<(u32, u32, u64)>,
    worker_context: &OpContext,
) -> Result<Vec<Location>, VfsError> {
    worker_context.blocking_copy_step()?;
    let pin =
        crate::namespace::ProcPin::new(&current).map_err(|e| VfsError::from_io(e, directory))?;
    let path = pin.path().map_err(|e| VfsError::from_io(e, directory))?;
    let chain = trace_path(&current, &path, directory, forbidden, worker_context)?;
    // A rename during the descent can keep the leaf attached to its old
    // directory fd while moving a parent. Do not accept the stale spelling.
    if pin.path().map_err(|e| VfsError::from_io(e, directory))? != path {
        return Err(VfsError::DestinationChanged { uri: directory.clone() });
    }
    Ok(chain)
}

// A BENEATH lookup cannot ascend from the current descriptor. Instead walk
// down from the process root, treating the observed kernel path as untrusted.
// Never follow a redirect or act on a reopened descriptor. Only the original
// pin is used for mutation. Both traces must reach that exact mount and inode.
fn trace_path(
    pinned: &File,
    path: &std::path::Path,
    directory: &Uri,
    forbidden: &HashSet<(u32, u32, u64)>,
    worker_context: &OpContext,
) -> Result<Vec<Location>, VfsError> {
    use rustix::fs::{Mode, OFlags, ResolveFlags};
    use std::{os::unix::ffi::OsStrExt, path::Component};
    let changed = || VfsError::DestinationChanged { uri: directory.clone() };
    let expected = locate(pinned, identity(pinned, directory)?, directory)?;
    let mut components = path.components();
    if components.next() != Some(Component::RootDir) {
        return Err(changed());
    }
    let mut current = crate::namespace::open(b"/", directory)?;
    let mut chain = Vec::new();
    let mut seen = HashSet::new();
    for depth in 0..=10_000 {
        worker_context.blocking_copy_step()?;
        let id = identity(&current, directory)?;
        // Ignore mount/birth here conservatively: aliases of one inode are unsafe too.
        if forbidden.contains(&key(id)) {
            return Err(VfsError::DestinationInsideSource { uri: directory.clone() });
        }
        let location = locate(&current, id, directory)?;
        if depth == 0 {
            verify_root(location, directory)?;
        }
        chain.push(location);
        if !seen.insert(location) {
            return Err(VfsError::InvalidInput("destination ancestry cycle".into()));
        }
        let Some(component) = components.next() else {
            if location != expected {
                return Err(changed());
            }
            return Ok(chain);
        };
        let Component::Normal(name) = component else { return Err(changed()) };
        current = crate::namespace::confined(
            &current,
            name.as_bytes(),
            OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW,
            Mode::empty(),
            ResolveFlags::NO_SYMLINKS,
        )
        .map(File::from)
        .map_err(|error| match error {
            rustix::io::Errno::NOENT | rustix::io::Errno::NOTDIR | rustix::io::Errno::LOOP => {
                changed()
            },
            other => VfsError::from_io(other.into(), directory),
        })?;
    }
    Err(VfsError::InvalidInput("destination ancestry depth budget exceeded".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rename_rejects_detached_mount() -> Result<(), Box<dyn std::error::Error>> {
        use crate::rename::{Step, rename_inner};
        use hics_fm_vfs::RenameFlags;
        use std::{fs, process::Command};

        // Enter the namespace before libtest starts worker threads. Keep the
        // parent outside, so even a failed assertion drops the private mount.
        const PARENT: &str = "HICS_FM_ANCESTRY_PARENT_NS";
        let namespace = fs::read_link("/proc/self/ns/mnt")?;
        let Some(parent) = std::env::var_os(PARENT) else {
            let child = Command::new("unshare")
                .args(["--user", "--map-root-user", "--mount", "--propagation", "private"])
                .arg(std::env::current_exe()?)
                .args(["--exact", "ancestry::tests::rename_rejects_detached_mount", "--nocapture"])
                .env(PARENT, namespace)
                .output()?;
            assert!(
                child.status.success()
                    && String::from_utf8_lossy(&child.stdout).contains("detached rename rejected"),
                "namespace probe failed: {child:?}"
            );
            return Ok(());
        };
        assert_ne!(namespace.as_os_str(), parent);
        let temp = tempfile::tempdir()?;
        let backing = temp.path().join("backing");
        let mount = temp.path().join("mount");
        fs::create_dir_all(backing.join("src"))?;
        fs::write(backing.join("src/payload"), b"keep")?;
        fs::create_dir(backing.join("other"))?;
        fs::create_dir(&mount)?;
        rustix::mount::mount_bind(&backing, &mount)?;

        // Both parents are pinned on the same mount. Without the root
        // check renameat2 can still succeed inside the detached tree.
        let source = mount.join("src");
        let target = mount.join("other/dst");
        let from = Uri::from_absolute_bytes(source.as_os_str().as_encoded_bytes())?;
        let to = Uri::from_absolute_bytes(target.as_os_str().as_encoded_bytes())?;
        let context = OpContext::new(hics_fm_core::DirGeneration(1));
        let flags = RenameFlags::NoReplaceChecked {
            expected_source: identity(&File::open(&source)?, &from)?,
        };
        // Force only the missing UNIQUE mask. Legacy IDs come from the kernel.
        let legacy = |file: File| -> Result<Location, VfsError> {
            let id = LocalIdentity { mount_id: None, ..identity(&file, &from)? };
            locate(&file, id, &from)
        };
        let original = legacy(File::open(&backing)?)?;
        let alias = legacy(File::open(&mount)?)?;
        assert_eq!(original.0, alias.0);
        assert_ne!(original.1, alias.1);
        let mut detached = false;
        let result = rename_inner(from, to.clone(), flags, &context, |step| {
            if step == Step::TargetParent {
                detached =
                    rustix::mount::unmount(&mount, rustix::mount::UnmountFlags::DETACH).is_ok();
                assert!(detached, "cannot detach private bind mount");
            }
        });
        assert!(detached, "missed pinned target stage");
        assert!(
            matches!(&result, Err(VfsError::DestinationChanged { uri }) if *uri == to),
            "unexpected rename outcome: {result:?}"
        );
        assert_eq!(fs::read(backing.join("src/payload"))?, b"keep");
        hics_fm_test_fs::assert_absent!(backing.join("other/dst"), "published in detached volume");
        println!("detached rename rejected");
        Ok(())
    }

    #[test]
    fn only_process_root_can_end_the_parent_walk() -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let uri = Uri::from_absolute_bytes(temp.path().as_os_str().as_encoded_bytes())?;
        let pinned = File::open(temp.path())?;
        let leaf = locate(&pinned, identity(&pinned, &uri)?, &uri)?;
        assert!(
            matches!(
                verify_root(leaf, &uri),
                Err(VfsError::DestinationChanged { uri: changed }) if changed == uri
            ),
            "a self-parenting subtree must not be accepted as the process root"
        );
        let pinned_root = File::open("/")?;
        let root = locate(&pinned_root, identity(&pinned_root, &uri)?, &uri)?;
        verify_root(root, &uri)?;
        let other_mount = match root.1 {
            Mount::Unique(id) => Mount::Unique(id.wrapping_add(1)),
            Mount::Legacy(id) => Mount::Legacy(id.wrapping_add(1)),
        };
        assert!(
            matches!(
                verify_root((root.0, other_mount), &uri),
                Err(VfsError::DestinationChanged { .. })
            ),
            "matching root device and inode must not hide a different mount"
        );
        Ok(())
    }

    #[test]
    fn confined_trace_rejects_replaced_and_redirected_components()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::{fs, os::unix::fs::symlink};
        let temp = tempfile::tempdir()?;
        let base = temp.path().canonicalize()?;
        let old = base.join("old");
        let moved = base.join("moved");
        let path = old.join("leaf");
        fs::create_dir_all(&path)?;
        let pinned = File::open(&path)?;
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())?;
        let context = OpContext::new(hics_fm_core::DirGeneration(1));
        let check = |candidate: &std::path::Path| {
            trace_path(&pinned, candidate, &uri, &HashSet::new(), &context)
        };
        check(&path)?;
        fs::rename(&old, &moved)?;
        fs::create_dir_all(&path)?;
        assert!(
            matches!(check(&path), Err(VfsError::DestinationChanged { .. })),
            "replacement inode accepted"
        );
        fs::remove_dir(&path)?;
        fs::remove_dir(&old)?;
        symlink(&moved, &old)?;
        // The link resolves to precisely the right inode. It must still be rejected.
        assert!(
            matches!(check(&path), Err(VfsError::DestinationChanged { .. })),
            "symlink to original inode accepted"
        );
        assert!(
            matches!(check(&moved.join("../moved/leaf")), Err(VfsError::DestinationChanged { .. })),
            "parent traversal accepted"
        );
        check(&moved.join("leaf"))?;
        Ok(())
    }

    #[test]
    fn reparented_ancestor_changes_chain_even_with_same_leaf_and_depth()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let left = temp.path().join("left");
        let right = temp.path().join("right");
        let leaf = left.join("parent/leaf");
        std::fs::create_dir_all(&leaf)?;
        std::fs::create_dir(&right)?;
        let uri = Uri::from_absolute_bytes(leaf.as_os_str().as_encoded_bytes())?;
        let pinned = File::open(&leaf)?;
        let context = OpContext::new(hics_fm_core::DirGeneration(1));
        let forbidden = HashSet::new();
        let chain = trace_ancestry(pinned.try_clone()?, &uri, &forbidden, &context)?;
        verify_ancestry(pinned.try_clone()?, &uri, &forbidden, &context, &chain)?;
        std::fs::rename(left.join("parent"), right.join("parent"))?;
        assert!(
            matches!(
                verify_ancestry(pinned, &uri, &forbidden, &context, &chain),
                Err(VfsError::DestinationChanged { .. })
            ),
            "moving the parent at equal depth must invalidate the chain"
        );
        Ok(())
    }
}
