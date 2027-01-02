//! Verification for retirement.
use super::*;

pub(super) fn root(
    uri: &Uri,
    expected: LocalIdentity,
    kind: EntryKind,
) -> Result<(File, CString, File), VfsError> {
    let (path, name) = crate::namespace::split(uri)?;
    let parent = reopen(&crate::namespace::open(path, uri)?)?;
    let flags = match kind {
        EntryKind::Directory => libc::O_DIRECTORY,
        EntryKind::File => libc::O_NONBLOCK | libc::O_NOCTTY,
        _ => return Err(invalid("invalid retirement root type")),
    };
    let file = opened(&parent, name.as_bytes(), libc::O_RDONLY | flags)?;
    let observed = stat(&file)?;
    if observed.kind != kind
        || !observed.local_identity.is_some_and(|id| expected.matches_observation(id))
    {
        return Err(VfsError::SourceChanged { uri: uri.clone() });
    }
    Ok((parent, name, file))
}
fn relative(root: &File, path: &[u8], flags: i32) -> Result<File, VfsError> {
    if path.is_empty() {
        // read_at does not share an offset. Never reopen the source by its old name.
        return root.try_clone().map_err(|e| invalid(e.to_string()));
    }
    let mut parent = reopen(root)?;
    let parts: Vec<_> = path.split(|byte| *byte == b'/').collect();
    for (index, name) in parts.iter().enumerate() {
        let next_flags =
            if index + 1 == parts.len() { flags } else { libc::O_RDONLY | libc::O_DIRECTORY };
        parent = opened(&parent, name, next_flags)?;
    }
    Ok(parent)
}
fn children(file: &File, context: &OpContext) -> Result<BTreeSet<Vec<u8>>, VfsError> {
    let directory = reopen(file)?;
    let mut output = BTreeSet::new();
    let mut buffer = vec![0; 32 * 1024];
    loop {
        context.check()?;
        let count = crate::sys::read_directory(directory.as_raw_fd(), &mut buffer)
            .map_err(|error| invalid(error.to_string()))?;
        if count == 0 {
            return Ok(output);
        }
        for (name, _) in crate::sys::decode_records(
            buffer.get(..count).ok_or_else(|| invalid("invalid directory read"))?,
        )? {
            if name != b"." && name != b".." {
                output.insert(name);
            }
            if output.len() > 100_000 {
                return Err(invalid("retirement directory entry budget exceeded"));
            }
        }
    }
}
fn same_bytes(a: &File, b: &File, size: u64, context: &OpContext) -> Result<(), VfsError> {
    let mut left = vec![0; 64 * 1024];
    let mut right = vec![0; left.len()];
    let mut offset = 0;
    while offset < size {
        context.check()?;
        let count = usize::try_from((size - offset).min(left.len() as u64))
            .map_err(|error| invalid(error.to_string()))?;
        let left = left.get_mut(..count).ok_or_else(|| invalid("short left buffer"))?;
        let right = right.get_mut(..count).ok_or_else(|| invalid("short right buffer"))?;
        a.read_exact_at(left, offset).map_err(|error| invalid(error.to_string()))?;
        b.read_exact_at(right, offset).map_err(|error| invalid(error.to_string()))?;
        if left != right {
            return Err(invalid("source/destination content differs after copy"));
        }
        offset += count as u64;
    }
    Ok(())
}
pub(super) fn verify(
    source: &File,
    target: &File,
    nodes: &[RetirementNode],
    context: &OpContext,
) -> Result<(), VfsError> {
    let mut expected = BTreeMap::<Vec<u8>, BTreeSet<Vec<u8>>>::new();
    for node in nodes {
        if node.kind == EntryKind::Directory {
            expected.entry(node.relative.clone()).or_default();
        }
        if !node.relative.is_empty() {
            let mut parts = node.relative.rsplitn(2, |byte| *byte == b'/');
            let name = parts.next().ok_or_else(|| invalid("missing name"))?;
            let parent = parts.next().unwrap_or_default();
            expected.entry(parent.to_vec()).or_default().insert(name.to_vec());
        }
    }
    for node in nodes {
        context.check()?;
        let flags = match node.kind {
            EntryKind::Directory => libc::O_RDONLY | libc::O_DIRECTORY,
            EntryKind::File => libc::O_RDONLY | libc::O_NONBLOCK,
            EntryKind::Symlink => libc::O_PATH,
            _ => return Err(invalid("special source cannot be retired")),
        };
        let a = relative(source, &node.relative, flags)?;
        let b = relative(target, &node.relative, flags)?;
        let before_a = stat(&a)?;
        let before_b = stat(&b)?;
        if before_a.kind != node.kind
            || before_b.kind != node.kind
            || !before_a.local_identity.is_some_and(|id| node.source.matches_observation(id))
            || !before_b.local_identity.is_some_and(|id| node.target.matches_observation(id))
        {
            return Err(invalid("retirement source/target identity changed"));
        }
        match node.kind {
            EntryKind::Directory => {
                let wanted = expected
                    .get(&node.relative)
                    .ok_or_else(|| invalid("missing directory coverage"))?;
                if &children(&a, context)? != wanted || &children(&b, context)? != wanted {
                    return Err(invalid("source/target contains missing or unplanned entries"));
                }
            },
            EntryKind::File => {
                let size = before_a.size.ok_or_else(|| invalid("source size unavailable"))?;
                if before_b.size != Some(size) {
                    return Err(invalid("copied file size changed"));
                }
                same_bytes(&a, &b, size, context)?;
            },
            EntryKind::Symlink => {
                if native::read_link(&a)? != native::read_link(&b)? {
                    return Err(invalid("copied symbolic-link bytes differ"));
                }
            },
            _ => return Err(invalid("unsupported retirement kind")),
        }
        let after_a = stat(&a)?;
        let after_b = stat(&b)?;
        if before_a.local_identity != after_a.local_identity
            || before_b.local_identity != after_b.local_identity
            || before_a.size != after_a.size
            || before_b.size != after_b.size
            || before_a.mtime != after_a.mtime
            || before_b.mtime != after_b.mtime
            || before_a.ctime != after_a.ctime
            || before_b.ctime != after_b.ctime
        {
            return Err(invalid("source/target changed during retirement verification"));
        }
    }
    Ok(())
}
