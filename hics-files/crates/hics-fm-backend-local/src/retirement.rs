//! Descriptor-anchored, non-destructive source retirement after a verified tree copy.
//! No function in this module unlinks data. Ambiguous or changed objects are retained.
use hics_fm_core::{EntryName, Uri};
use hics_fm_vfs::{EntryKind, Follow, LocalIdentity, OpContext, StatSync, VfsError};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::CString,
    fs::File,
    future::Future,
    io::{self, Write},
    os::{
        fd::AsRawFd,
        unix::fs::{FileExt, MetadataExt},
    },
    pin::Pin,
};
#[path = "sys/retirement.rs"]
mod native;

/// One exact source/target pair from a fully covered tree-copy plan.
#[derive(Clone, Debug)]
pub struct RetirementNode {
    /// Raw slash-separated relative path; empty only for the selected root.
    pub relative: Vec<u8>,
    /// Captured source kind; special files are refused before claim.
    pub kind: EntryKind,
    /// Captured selected/planned source identity, never a newly accepted replacement.
    pub source: LocalIdentity,
    /// Identity published by the corresponding copy receipt.
    pub target: LocalIdentity,
}
/// Owned descriptors retain the selected tree and copied tree during verification/claim.
pub struct PreparedRetirement {
    source_uri: Uri,
    target_uri: Uri,
    parent: File,
    name: CString,
    source: File,
    target: File,
    target_parent: File,
    target_name: CString,
    nodes: Vec<RetirementNode>,
}
/// Retained data location and explicit post-claim outcome. Never means physical deletion.
#[derive(Debug)]
pub struct RetirementClaim {
    /// Descriptor observations persisted before a later explicit restore is admitted.
    pub anchor: Option<RetainedSourceAnchor>,
    /// Intended quarantine path; use payload only when its location is confirmed.
    pub quarantine: Uri,
    /// Exact canonical path of the retained payload (may be absent after safe restoration).
    pub payload: Option<Uri>,
    /// Planned location only; never an assertion about the current namespace.
    pub intended_payload: Uri,
    /// Actual post-claim root observation, including an unexpected claimed object.
    pub observed: Option<LocalIdentity>,
    /// Every variant retains data; no variant authorizes purge or claims a complete move.
    pub disposition: RetirementDisposition,
    /// Explicit partial/recovery reason; no automatic purge is authorized by this result.
    pub detail: String,
}
/// Explicit source-retirement result, distinct from successful permanent deletion.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum RetirementDisposition {
    /// Complete readback/entry-set verification; source retained for explicit review.
    RetainedVerified,
    /// Changed/unexpected source restored to its free original name without overwrite.
    RestoredChanged,
    /// Changed/uncertain source retained; original-name occupant was never overwritten.
    RetainedChanged,
}
fn reopen(file: &File) -> Result<File, VfsError> {
    crate::namespace::opened(file, c".", libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW, 0)
        .map_err(|error| invalid(format!("retirement directory descriptor: {error}")))
}
fn invalid(message: impl Into<String>) -> VfsError {
    VfsError::InvalidInput(message.into())
}
fn failure(error: io::Error, uri: &Uri) -> VfsError {
    VfsError::from_io(error, uri)
}
fn component(bytes: &[u8]) -> Result<CString, VfsError> {
    EntryName::new(bytes.to_vec()).map_err(|error| invalid(error.to_string()))?;
    CString::new(bytes).map_err(|error| invalid(error.to_string()))
}
fn stat(file: &File) -> Result<hics_fm_vfs::StatxLike, VfsError> {
    crate::sys::stat_at(file.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
        .map_err(|error| invalid(format!("retirement descriptor metadata: {error}")))
}
fn opened(parent: &File, name: &[u8], flags: i32) -> Result<File, VfsError> {
    crate::namespace::opened(parent, &component(name)?, flags | libc::O_NOFOLLOW, 0)
        .map_err(|error| invalid(format!("retirement child descriptor: {error}")))
}
fn root(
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
fn verify(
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
impl crate::LocalBackend {
    /// Pin and verify a fully covered copy. Bounded memory/workers; no source mutation.
    pub fn prepare_retirement(
        &self,
        source: Uri,
        target: Uri,
        nodes: Vec<RetirementNode>,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<PreparedRetirement, VfsError>> + Send + Sync>> {
        crate::blocking::run(context.clone(), move || {
            let first = nodes.first().ok_or_else(|| invalid("empty coverage"))?;
            if nodes.len() > 100_000
                || !first.relative.is_empty()
                || !(first.kind == EntryKind::Directory
                    || (nodes.len() == 1 && first.kind == EntryKind::File))
            {
                return Err(invalid("invalid retirement coverage"));
            }
            let mut seen = BTreeSet::new();
            let mut total = 0usize;
            for node in &nodes {
                total = total
                    .checked_add(node.relative.len())
                    .ok_or_else(|| invalid("path budget overflow"))?;
                if total > 16 * 1024 * 1024 || !seen.insert(node.relative.clone()) {
                    return Err(invalid("invalid/oversized retirement paths"));
                }
                if !node.relative.is_empty() {
                    for part in node.relative.split(|byte| *byte == b'/') {
                        component(part)?;
                    }
                }
            }
            let (parent, name, source_file) = root(&source, first.source, first.kind)?;
            let (target_parent, target_name, target_file) =
                root(&target, first.target, first.kind)?;
            verify(&source_file, &target_file, &nodes, &context)?;
            Ok(PreparedRetirement {
                source_uri: source,
                target_uri: target,
                parent,
                name,
                source: source_file,
                target: target_file,
                target_parent,
                target_name,
                nodes,
            })
        })
    }
    /// Claim into an owner-only sibling directory AFTER the durable review intent.
    /// The caller must retain/report the returned location and must never auto-purge it.
    pub fn claim_retirement(
        &self,
        prepared: PreparedRetirement,
        name: Vec<u8>,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<RetirementClaim, VfsError>> + Send + Sync>> {
        crate::blocking::run_mutation(context, move |context| {
            claim(prepared, name, context, |_| Ok(()))
        })
    }
}
#[derive(Clone, Copy)]
enum ClaimStage {
    BeforeRename,
    AfterRename,
}
/// Resolve a live descriptor and prove the resulting path still identifies it.
/// This is an observation, not a capability for a later path-based mutation.
fn confirmed_directory(file: &File) -> Option<Uri> {
    use std::os::unix::ffi::OsStrExt;
    let path = crate::namespace::ProcPin::new(file).and_then(|pin| pin.path()).ok()?;
    let bytes = path.as_os_str().as_bytes();
    let uri = Uri::from_absolute_bytes(bytes).ok()?;
    let reopened = crate::namespace::open(bytes, &uri).ok()?;
    let expected = stat(file).ok()?.local_identity?;
    let actual = stat(&reopened).ok()?.local_identity?;
    expected.matches_observation(actual).then_some(uri)
}
fn confirmed_payload(private: &File, expected: Option<LocalIdentity>) -> Option<Uri> {
    confirmed_entry(private, b"payload", expected)
}
fn confirmed_entry(private: &File, name: &[u8], expected: Option<LocalIdentity>) -> Option<Uri> {
    let directory = confirmed_directory(private)?;
    let mut raw = directory.local_bytes().to_vec();
    raw.push(b'/');
    raw.extend_from_slice(name);
    let uri = Uri::from_absolute_bytes(&raw).ok()?;
    let (parent, name) = crate::namespace::split(&uri).ok()?;
    let reopened = crate::namespace::open(parent, &uri).ok()?;
    let pinned = stat(private).ok()?.local_identity?;
    if !pinned.matches_observation(stat(&reopened).ok()?.local_identity?) {
        return None;
    }
    let actual = crate::sys::stat_at(
        reopened.as_raw_fd(),
        name.as_bytes(),
        Follow::NoFollow,
        StatSync::Refresh,
    )
    .ok()?
    .local_identity?;
    expected?.matches_observation(actual).then_some(uri)
}
// A pinned target directory can be renamed while the readback is running.
// Prove both the visible parent and the published entry, not just the old fd.
fn check_destination(prepared: &PreparedRetirement) -> Result<(), VfsError> {
    let (parent, _) = crate::namespace::split(&prepared.target_uri)?;
    let visible = crate::namespace::open(parent, &prepared.target_uri)?;
    let pinned = stat(&prepared.target_parent)?.local_identity;
    let current = stat(&visible)?.local_identity;
    if !pinned.zip(current).is_some_and(|(a, b)| a.matches_observation(b)) {
        return Err(VfsError::DestinationChanged { uri: prepared.target_uri.clone() });
    }
    let entry = crate::sys::stat_at(
        visible.as_raw_fd(),
        prepared.target_name.as_bytes(),
        Follow::NoFollow,
        StatSync::Refresh,
    )
    .map_err(|error| failure(error, &prepared.target_uri))?;
    let first = prepared.nodes.first().ok_or_else(|| invalid("empty coverage"))?;
    if entry.kind != first.kind
        || !entry.local_identity.is_some_and(|id| first.target.matches_observation(id))
    {
        return Err(VfsError::DestinationChanged { uri: prepared.target_uri.clone() });
    }
    Ok(())
}

fn claim(
    prepared: PreparedRetirement,
    name: Vec<u8>,
    context: &OpContext,
    mut barrier: impl FnMut(ClaimStage) -> io::Result<()>,
) -> Result<RetirementClaim, VfsError> {
    let private_name = component(&name)?;
    if !name.starts_with(b".hics-retained-") {
        return Err(invalid("private retirement name required"));
    }
    context.check()?;
    check_destination(&prepared)?;
    let expected = prepared.nodes.first().ok_or_else(|| invalid("empty coverage"))?.source;
    let current = crate::sys::stat_at(
        prepared.parent.as_raw_fd(),
        prepared.name.as_bytes(),
        Follow::NoFollow,
        StatSync::Refresh,
    )
    .map_err(|error| failure(error, &prepared.source_uri))?;
    if !current.local_identity.is_some_and(|id| expected.matches_observation(id)) {
        return Err(VfsError::SourceChanged { uri: prepared.source_uri });
    }
    crate::sys::mkdir_at(prepared.parent.as_raw_fd(), &private_name, 0o700)
        .map_err(|error| failure(error, &prepared.source_uri))?;
    let private = opened(&prepared.parent, &name, libc::O_RDONLY | libc::O_DIRECTORY)?;
    let meta = private.metadata().map_err(|error| failure(error, &prepared.source_uri))?;
    if meta.mode() & 0o777 != 0o700 || meta.uid() != native::uid() {
        return Err(invalid(
            "retirement directory must be owner-only with the source parent's owner",
        ));
    }
    let (parent_bytes, _) = crate::namespace::split(&prepared.source_uri)?;
    let mut raw = parent_bytes.to_vec();
    raw.push(b'/');
    raw.extend_from_slice(&name);
    let quarantine = Uri::from_absolute_bytes(&raw).map_err(|error| invalid(error.to_string()))?;
    raw.extend_from_slice(b"/payload");
    let payload = Uri::from_absolute_bytes(&raw).map_err(|error| invalid(error.to_string()))?;
    let payload_name = component(b"payload")?;
    let mut manifest = crate::namespace::opened(
        &private,
        c"recovery.txt",
        libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW,
        0o600,
    )
    .map_err(|error| failure(error, &quarantine))?;
    let record = format!(
        "source_uri={}\ndestination_uri={}\nintended_retained_uri={}\nsource_parent_identity={:?}\nquarantine_identity={:?}\n",
        prepared.source_uri,
        prepared.target_uri,
        payload,
        stat(&prepared.parent)?.local_identity,
        stat(&private)?.local_identity
    );
    manifest
        .write_all(record.as_bytes())
        .and_then(|()| manifest.sync_all())
        .and_then(|()| private.sync_all())
        .and_then(|()| prepared.parent.sync_all())
        .map_err(|error| failure(error, &quarantine))?;
    context.check()?;
    barrier(ClaimStage::BeforeRename)
        .map_err(|error| invalid(format!("before-rename barrier failed: {error}")))?;
    native::rename(&prepared.parent, &prepared.name, &private, &payload_name)
        .map_err(|error| failure(error, &prepared.source_uri))?;
    barrier(ClaimStage::AfterRename).map_err(|error| {
        invalid(format!(
            "after-rename barrier failed; intended retained payload {payload}: {error}"
        ))
    })?;
    // After this syscall all errors must carry a retained/recovery location.
    let observed =
        crate::sys::stat_at(private.as_raw_fd(), b"payload", Follow::NoFollow, StatSync::Refresh)
            .ok()
            .and_then(|meta| meta.local_identity);
    let pinned_parent = stat(&prepared.parent).ok().and_then(|meta| meta.local_identity);
    let visible_parent = crate::namespace::open(parent_bytes, &prepared.source_uri)
        .ok()
        .and_then(|file| stat(&file).ok())
        .and_then(|meta| meta.local_identity);
    let parent_matches = pinned_parent
        .zip(visible_parent)
        .is_some_and(|(expected, actual)| expected.matches_observation(actual));
    let checked = if check_destination(&prepared).is_err() {
        Err("destination root namespace changed; retained source requires review".to_owned())
    } else if !parent_matches {
        Err("source parent namespace changed; recovery URI requires manual inspection".to_owned())
    } else if observed.is_some_and(|id| expected.matches_observation(id)) {
        verify(&prepared.source, &prepared.target, &prepared.nodes, context)
            .and_then(|()| check_destination(&prepared))
            .map_err(|error| error.to_string())
    } else {
        Err("the object claimed after copying is not the selected source".to_owned())
    };
    let verification_passed = checked.is_ok();
    let mut restored = false;
    let detail = match checked {
        Ok(()) => format!(
            "Verified pinned destination {}. Source retained for explicit review. No data was purged.",
            prepared.target_uri
        ),
        Err(reason) => {
            // Restore an unexpected/changed object without replacing a concurrent name.
            let still = crate::sys::stat_at(
                private.as_raw_fd(),
                b"payload",
                Follow::NoFollow,
                StatSync::Refresh,
            )
            .ok()
            .and_then(|meta| meta.local_identity);
            if observed
                .zip(still)
                .is_some_and(|(expected, actual)| expected.matches_observation(actual))
            {
                restored =
                    native::rename(&private, &payload_name, &prepared.parent, &prepared.name)
                        .is_ok();
            }
            format!(
                "{reason}; {}",
                if restored {
                    "claimed source restored to its original name".to_owned()
                } else {
                    "source retained; original name was not overwritten".to_owned()
                }
            )
        },
    };
    let durability = private.sync_all().and_then(|()| prepared.parent.sync_all());
    let confirmed = if restored { None } else { confirmed_payload(&private, observed) };
    // Readback and both syncs can take arbitrarily long. A pinned descriptor alone
    // cannot tell us whether the recovery path still works or the old name is free.
    let mut detail = detail;
    let disposition = if restored {
        RetirementDisposition::RestoredChanged
    } else if verification_passed && durability.is_ok() {
        let original = crate::sys::stat_at(
            prepared.parent.as_raw_fd(),
            prepared.name.as_bytes(),
            Follow::NoFollow,
            StatSync::Refresh,
        );
        let conflict = if confirmed.as_ref() != Some(&payload) {
            Some("recovery path changed or became inaccessible")
        } else if !matches!(original, Err(ref e) if e.raw_os_error() == Some(libc::ENOENT)) {
            Some("original name occupied or inaccessible")
        } else if check_destination(&prepared).is_err() {
            Some("destination changed during final directory sync")
        } else {
            None
        };
        if let Some(reason) = conflict {
            detail = format!("{reason}; manual review required; no data purged");
            RetirementDisposition::RetainedChanged
        } else {
            RetirementDisposition::RetainedVerified
        }
    } else {
        RetirementDisposition::RetainedChanged
    };
    let detail = format!(
        "{detail}; intended payload={payload}; confirmed current payload={}",
        confirmed.as_ref().map_or_else(|| "unknown or restored".to_owned(), ToString::to_string)
    );
    let anchor = stat(&prepared.parent)
        .ok()
        .and_then(|m| m.local_identity)
        .zip(stat(&private).ok().and_then(|m| m.local_identity))
        .zip(observed)
        .map(|((source_parent, quarantine), payload)| RetainedSourceAnchor {
            source_parent,
            quarantine,
            payload,
        });
    Ok(RetirementClaim {
        anchor,
        quarantine,
        payload: confirmed,
        intended_payload: payload,
        observed,
        disposition,
        detail: match durability {
            Ok(()) => detail,
            Err(error) => format!("{detail}; directory sync failed: {error}"),
        },
    })
}

fn purge(
    source: Uri,
    payload: Uri,
    anchor: RetainedSourceAnchor,
    context: &OpContext,
) -> Result<RetainedSourcePurge, VfsError> {
    context.check()?;
    if [anchor.source_parent, anchor.quarantine, anchor.payload]
        .into_iter()
        .any(|id| id.birth.is_none())
    {
        return Err(invalid("safe purge unavailable: persisted birth identity is missing"));
    }
    let (parent_path, _source_name) = crate::namespace::split(&source)?;
    let parent = reopen(&crate::namespace::open(parent_path, &source)?)?;
    if !stat(&parent)?.local_identity.is_some_and(|id| anchor.source_parent.matches_observation(id))
    {
        return Err(invalid("purge source parent identity changed"));
    }
    let (private_path, payload_name) = crate::namespace::split(&payload)?;
    if payload_name.as_bytes() != b"payload" {
        return Err(invalid("invalid retained payload name"));
    }
    let private = reopen(&crate::namespace::open(private_path, &payload)?)?;
    let meta = private.metadata().map_err(|e| failure(e, &payload))?;
    if meta.mode() & 0o777 != 0o700
        || meta.uid() != native::uid()
        || !stat(&private)?
            .local_identity
            .is_some_and(|id| anchor.quarantine.matches_observation(id))
    {
        return Err(invalid("purge quarantine identity/permissions changed"));
    }
    let selected = opened(&private, b"payload", libc::O_PATH)?;
    let metadata = stat(&selected)?;
    if !matches!(metadata.kind, EntryKind::Directory | EntryKind::File)
        || !metadata.local_identity.is_some_and(|id| anchor.payload.matches_observation(id))
    {
        return Err(invalid("purge payload identity changed"));
    }
    context.check()?;
    if metadata.kind == EntryKind::Directory {
        crate::sys::removal::purge_directory(&private, c"payload", &selected)
            .map_err(|source| VfsError::Published { uri: payload.clone(), source })?;
    } else {
        crate::sys::removal::verify_purge_target(&private, c"payload", &selected)
            .map_err(|error| VfsError::from_io(error, &payload))?;
        native::unlink(&private, c"payload")
            .map_err(|source| VfsError::Published { uri: payload.clone(), source })?;
    }
    private.sync_all().map_err(|source| VfsError::Published { uri: payload.clone(), source })?;
    Ok(RetainedSourcePurge::Purged { payload, kind: metadata.kind, observed: anchor.payload })
}

#[cfg(test)]
#[path = "retirement_tests.rs"]
mod tests;

/// Persisted identities strengthen a later restore; paths alone never authorize it.
#[derive(Clone, Copy, Debug)]
pub struct RetainedSourceAnchor {
    /// Original directory containing the selected source.
    pub source_parent: LocalIdentity,
    /// Owner-only quarantine directory.
    pub quarantine: LocalIdentity,
    /// Actual retained root, not a freshly accepted replacement.
    pub payload: LocalIdentity,
}
/// Explicit restore result. Unknown never means rollback or verified restoration.
#[derive(Debug)]
#[non_exhaustive]
pub enum RetainedSourceRestore {
    /// Selected inode was observed at its original name after durable directory sync.
    Restored {
        /// Confirmed original source URI.
        source: Uri,
        /// Post-publication selected identity observation.
        observed: LocalIdentity,
    },
    /// Data is preserved; these are observations and intended recovery locations only.
    Unknown {
        /// Intended claim location, never a confirmed-path fallback.
        claim: Uri,
        /// Confirmed selected payload location, if known.
        confirmed: Option<Uri>,
        /// Reason requiring explicit review.
        detail: String,
    },
}
/// Explicit terminal removal of a verified retained payload. Unknown requires review;
/// this is never an automatic purge and never means the destination was verified here.
#[derive(Debug)]
#[non_exhaustive]
pub enum RetainedSourcePurge {
    /// Retained payload was durably removed after anchor validation.
    Purged {
        /// Confirmed retained payload URI that was removed.
        payload: Uri,
        /// Kind observed before removal.
        kind: EntryKind,
        /// Identity observed before removal.
        observed: LocalIdentity,
    },
    /// The mutation may have happened; callers must review the retained state.
    Unknown {
        /// Reason requiring explicit review.
        detail: String,
    },
}
#[derive(Clone, Copy)]
enum RestoreStage {
    BeforeClaim,
    AfterClaim,
    BeforePublish,
    AfterPublish,
}
impl crate::LocalBackend {
    /// Caller must persist a correlated restore intent with `claim_name` BEFORE invoking.
    /// Every rename is no-clobber. No remove, unlink, purge or automatic rollback exists.
    pub fn restore_retained_source(
        &self,
        source: Uri,
        payload: Uri,
        anchor: RetainedSourceAnchor,
        claim_name: Vec<u8>,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<RetainedSourceRestore, VfsError>> + Send + Sync>> {
        crate::blocking::run_mutation(context, move |context| {
            restore(source, payload, anchor, claim_name, context, |_| Ok(()))
        })
    }
    /// Permanently remove an already-verified retained payload after explicit review.
    /// The caller must have persisted a purge intent and confirmed the destination first.
    /// The source parent and private quarantine/payload anchors are revalidated; no
    /// user pathname is used for deletion. A missing birth identity is refused.
    pub fn purge_retained_source(
        &self,
        source: Uri,
        payload: Uri,
        anchor: RetainedSourceAnchor,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<RetainedSourcePurge, VfsError>> + Send + Sync>> {
        crate::blocking::run_mutation(context, move |context| {
            purge(source, payload, anchor, context)
        })
    }
}
fn restore(
    source: Uri,
    payload: Uri,
    anchor: RetainedSourceAnchor,
    claim_name: Vec<u8>,
    context: &OpContext,
    mut barrier: impl FnMut(RestoreStage) -> io::Result<()>,
) -> Result<RetainedSourceRestore, VfsError> {
    context.check()?;
    // Persisted dev/inode without birth cannot distinguish inode reuse after restart.
    // Do not strengthen missing historical evidence with a fresh replacement's birth.
    if [anchor.source_parent, anchor.quarantine, anchor.payload]
        .into_iter()
        .any(|id| id.birth.is_none())
    {
        return Err(invalid("safe restore unavailable: persisted birth identity is missing"));
    }

    let (parent_path, source_name) = crate::namespace::split(&source)?;
    let parent = reopen(&crate::namespace::open(parent_path, &source)?)?;
    if !stat(&parent)?.local_identity.is_some_and(|id| anchor.source_parent.matches_observation(id))
    {
        return Err(invalid("restore source parent identity changed"));
    }
    let (private_path, payload_name) = crate::namespace::split(&payload)?;
    if payload_name.as_bytes() != b"payload" {
        return Err(invalid("invalid retained payload name"));
    }
    let private = reopen(&crate::namespace::open(private_path, &payload)?)?;
    let meta = private.metadata().map_err(|e| failure(e, &payload))?;
    if meta.mode() & 0o777 != 0o700
        || meta.uid() != native::uid()
        || !stat(&private)?
            .local_identity
            .is_some_and(|id| anchor.quarantine.matches_observation(id))
    {
        return Err(invalid("restore quarantine identity/permissions changed"));
    }
    // Pin the persisted payload; a replacement between this observation and rename
    // is detected *after claim*. This check is not atomic expected-inode rename.
    let selected = opened(&private, b"payload", libc::O_PATH)?;
    let metadata = stat(&selected)?;
    if !matches!(metadata.kind, EntryKind::Directory | EntryKind::File)
        || !metadata.local_identity.is_some_and(|id| anchor.payload.matches_observation(id))
    {
        return Err(invalid("restore payload identity changed"));
    }
    let claim_component = component(&claim_name)?;
    if !claim_name.starts_with(b".hics-restore-") {
        return Err(invalid("invalid restore claim name"));
    }
    let mut raw = private_path.to_vec();
    raw.push(b'/');
    raw.extend_from_slice(&claim_name);
    let claim_dir_uri = Uri::from_absolute_bytes(&raw).map_err(|e| invalid(e.to_string()))?;
    raw.extend_from_slice(b"/payload");
    let claim_uri = Uri::from_absolute_bytes(&raw).map_err(|e| invalid(e.to_string()))?;
    context.check()?;
    crate::sys::mkdir_at(private.as_raw_fd(), &claim_component, 0o700)
        .map_err(|e| failure(e, &payload))?;
    let claimed = opened(&private, &claim_name, libc::O_RDONLY | libc::O_DIRECTORY)?;
    private.sync_all().map_err(|e| failure(e, &claim_dir_uri))?;
    context.check()?;
    barrier(RestoreStage::BeforeClaim).map_err(|e| invalid(e.to_string()))?;
    if let Err(error) = native::rename(&private, &payload_name, &claimed, c"payload") {
        // A mounted filesystem may report an error after a remote side effect.
        // An attempted rename is not evidence of rollback or an unchanged namespace.
        return Ok(RetainedSourceRestore::Unknown {
            claim: claim_uri,
            confirmed: confirmed_payload(&claimed, Some(anchor.payload))
                .or_else(|| confirmed_payload(&private, Some(anchor.payload))),
            detail: format!("payload claim rename failed; side effects require review: {error}"),
        });
    }
    // From the first payload mutation attempt onward errors are typed Unknown.
    let unknown = |detail: String| RetainedSourceRestore::Unknown {
        claim: claim_uri.clone(),
        confirmed: confirmed_payload(&claimed, Some(anchor.payload))
            .or_else(|| confirmed_entry(&parent, source_name.as_bytes(), Some(anchor.payload))),
        detail,
    };
    let mut finish = || -> Result<(Uri, LocalIdentity), String> {
        barrier(RestoreStage::AfterClaim).map_err(|e| e.to_string())?;
        claimed.sync_all().and_then(|()| private.sync_all()).map_err(|e| e.to_string())?;
        let actual = crate::sys::stat_at(
            claimed.as_raw_fd(),
            b"payload",
            Follow::NoFollow,
            StatSync::Refresh,
        )
        .map_err(|e| e.to_string())?
        .local_identity
        .ok_or("claimed identity unavailable")?;
        if !anchor.payload.matches_observation(actual) {
            return Err("payload replaced during claim; every object retained".into());
        }
        context.check().map_err(|e| e.to_string())?;
        barrier(RestoreStage::BeforePublish).map_err(|e| e.to_string())?;
        native::rename(&claimed, c"payload", &parent, &source_name).map_err(|e| e.to_string())?;
        barrier(RestoreStage::AfterPublish).map_err(|e| e.to_string())?;
        parent.sync_all().and_then(|()| claimed.sync_all()).map_err(|e| e.to_string())?;
        let actual = crate::sys::stat_at(
            parent.as_raw_fd(),
            source_name.as_bytes(),
            Follow::NoFollow,
            StatSync::Refresh,
        )
        .map_err(|e| e.to_string())?
        .local_identity
        .ok_or("restored identity unavailable")?;
        if !anchor.payload.matches_observation(actual) {
            return Err("publish raced with external replacement; restoration unconfirmed".into());
        }
        let visible_parent =
            crate::namespace::open(parent_path, &source).map_err(|e| e.to_string())?;
        if !stat(&visible_parent)
            .map_err(|e| e.to_string())?
            .local_identity
            .is_some_and(|id| anchor.source_parent.matches_observation(id))
        {
            return Err("source parent namespace pivoted; original URI unconfirmed".into());
        }
        Ok((source.clone(), actual))
    };
    match finish() {
        Ok((source, observed)) => Ok(RetainedSourceRestore::Restored { source, observed }),
        Err(detail) => Ok(unknown(detail)),
    }
}
