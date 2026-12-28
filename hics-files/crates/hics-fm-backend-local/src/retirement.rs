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
use claim::claim;
use verification::{root, verify};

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
#[derive(Clone, Copy)]
enum ClaimStage {
    BeforeRename,
    AfterRename,
}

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
mod verification;
#[derive(Clone, Copy)]
enum RestoreStage {
    BeforeClaim,
    AfterClaim,
    BeforePublish,
    AfterPublish,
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

mod claim;
fn stat(file: &File) -> Result<hics_fm_vfs::StatxLike, VfsError> {
    crate::sys::stat_at(file.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
        .map_err(|error| invalid(format!("retirement descriptor metadata: {error}")))
}
fn opened(parent: &File, name: &[u8], flags: i32) -> Result<File, VfsError> {
    crate::namespace::opened(parent, &component(name)?, flags | libc::O_NOFOLLOW, 0)
        .map_err(|error| invalid(format!("retirement child descriptor: {error}")))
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

#[cfg(test)]
mod tests {
    //! retirement tests module (tests).
    use super::*;
    use hics_fm_core::DirGeneration;
    use std::{
        fs,
        os::unix::{
            ffi::OsStrExt,
            fs::{OpenOptionsExt, symlink},
        },
        path::{Path, PathBuf},
    };
    type TestResult = Result<(), Box<dyn std::error::Error>>;
    fn uri(path: &Path) -> Result<Uri, Box<dyn std::error::Error>> {
        Ok(Uri::from_absolute_bytes(path.as_os_str().as_bytes())?)
    }
    fn observed(path: &Path) -> Result<LocalIdentity, Box<dyn std::error::Error>> {
        let file = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
            .open(path)?;
        stat(&file)?.local_identity.ok_or_else(|| "missing fixture identity".into())
    }
    struct Fixture {
        _root: tempfile::TempDir,
        source: PathBuf,
        target: PathBuf,
        nodes: Vec<RetirementNode>,
    }
    impl Fixture {
        fn new() -> Result<Self, Box<dyn std::error::Error>> {
            let root = tempfile::tempdir()?;
            let source = root.path().join("source");
            let target = root.path().join("destination");
            fs::create_dir(&source)?;
            fs::create_dir(&target)?;
            fs::write(source.join("file"), b"verified bytes")?;
            fs::write(target.join("file"), b"verified bytes")?;
            let nodes = vec![
                RetirementNode {
                    relative: vec![],
                    kind: EntryKind::Directory,
                    source: observed(&source)?,
                    target: observed(&target)?,
                },
                RetirementNode {
                    relative: b"file".to_vec(),
                    kind: EntryKind::File,
                    source: observed(&source.join("file"))?,
                    target: observed(&target.join("file"))?,
                },
            ];
            Ok(Self { _root: root, source, target, nodes })
        }
        async fn prepare(&self) -> Result<PreparedRetirement, VfsError> {
            crate::LocalBackend
                .prepare_retirement(
                    uri(&self.source).map_err(|e| invalid(e.to_string()))?,
                    uri(&self.target).map_err(|e| invalid(e.to_string()))?,
                    self.nodes.clone(),
                    context(),
                )
                .await
        }
    }
    fn context() -> OpContext {
        OpContext::new(DirGeneration(1))
    }
    #[tokio::test]
    async fn verified_claim_keeps_every_source_byte_and_reports_retained_not_deleted() -> TestResult
    {
        let f = Fixture::new()?;
        let result =
            claim(f.prepare().await?, b".hics-retained-test".to_vec(), &context(), |_| Ok(()))?;
        assert_eq!(result.disposition, RetirementDisposition::RetainedVerified);
        hics_fm_test_fs::assert_absent!(f.source);
        let retained = f._root.path().join(".hics-retained-test/payload");
        assert_eq!(fs::read(retained.join("file"))?, b"verified bytes");
        assert_eq!(fs::read(f.target.join("file"))?, b"verified bytes");
        assert!(
            result
                .payload
                .as_ref()
                .ok_or("confirmed payload missing")?
                .as_str()
                .ends_with("/.hics-retained-test/payload"),
            "retained payload URI missing private claim path"
        );
        Ok(())
    }
    #[tokio::test]
    async fn before_claim_root_swap_restores_foreign_directory_without_deleting_anything()
    -> TestResult {
        let f = Fixture::new()?;
        let saved = f._root.path().join("selected-saved");
        let result =
            claim(f.prepare().await?, b".hics-retained-test".to_vec(), &context(), |stage| {
                if matches!(stage, ClaimStage::BeforeRename) {
                    fs::rename(&f.source, &saved)?;
                    fs::create_dir(&f.source)?;
                    fs::write(f.source.join("foreign"), b"must survive")?;
                }
                Ok(())
            })?;
        assert_eq!(result.disposition, RetirementDisposition::RestoredChanged);
        assert_eq!(fs::read(f.source.join("foreign"))?, b"must survive");
        assert_eq!(fs::read(saved.join("file"))?, b"verified bytes");
        hics_fm_test_fs::assert_absent!(f._root.path().join(".hics-retained-test/payload"));
        Ok(())
    }
    #[tokio::test]
    async fn occupied_original_name_never_gets_overwritten_during_recovery() -> TestResult {
        let f = Fixture::new()?;
        let saved = f._root.path().join("selected-saved");
        let result =
            claim(f.prepare().await?, b".hics-retained-test".to_vec(), &context(), |stage| {
                match stage {
                    ClaimStage::BeforeRename => {
                        fs::rename(&f.source, &saved)?;
                        fs::create_dir(&f.source)?;
                        fs::write(f.source.join("foreign"), b"claimed foreign")?;
                    },
                    ClaimStage::AfterRename => {
                        fs::create_dir(&f.source)?;
                        fs::write(f.source.join("new"), b"never overwrite")?;
                    },
                }
                Ok(())
            })?;
        assert_eq!(result.disposition, RetirementDisposition::RetainedChanged);
        assert_eq!(fs::read(f.source.join("new"))?, b"never overwrite");
        assert_eq!(fs::read(saved.join("file"))?, b"verified bytes");
        assert_eq!(
            fs::read(f._root.path().join(".hics-retained-test/payload/foreign"))?,
            b"claimed foreign"
        );
        Ok(())
    }
    #[tokio::test]
    async fn newly_added_unplanned_data_survives_claim_and_safe_restoration() -> TestResult {
        let f = Fixture::new()?;
        let result =
            claim(f.prepare().await?, b".hics-retained-test".to_vec(), &context(), |stage| {
                if matches!(stage, ClaimStage::BeforeRename) {
                    fs::write(f.source.join("new-data"), b"not copied")?;
                }
                Ok(())
            })?;
        assert_eq!(result.disposition, RetirementDisposition::RestoredChanged);
        assert_eq!(fs::read(f.source.join("new-data"))?, b"not copied");
        hics_fm_test_fs::assert_absent!(f.target.join("new-data"));
        Ok(())
    }
    #[tokio::test]
    async fn in_place_source_edit_after_readback_is_preserved() -> TestResult {
        let f = Fixture::new()?;
        let before = observed(&f.source.join("file"))?;
        let result =
            claim(f.prepare().await?, b".hics-retained-test".to_vec(), &context(), |stage| {
                if matches!(stage, ClaimStage::BeforeRename) {
                    fs::write(f.source.join("file"), b"new same inode")?;
                }
                Ok(())
            })?;
        assert_eq!(result.disposition, RetirementDisposition::RestoredChanged);
        assert_eq!(observed(&f.source.join("file"))?, before);
        assert_eq!(fs::read(f.source.join("file"))?, b"new same inode");
        assert_eq!(fs::read(f.target.join("file"))?, b"verified bytes");
        Ok(())
    }
    #[tokio::test]
    async fn leaf_symlink_replacement_never_follows_or_modifies_outside_data() -> TestResult {
        let f = Fixture::new()?;
        let outside = f._root.path().join("outside");
        fs::write(&outside, b"outside sentinel")?;
        let saved = f._root.path().join("saved-file");
        let result =
            claim(f.prepare().await?, b".hics-retained-test".to_vec(), &context(), |stage| {
                if matches!(stage, ClaimStage::BeforeRename) {
                    fs::rename(f.source.join("file"), &saved)?;
                    symlink(&outside, f.source.join("file"))?;
                }
                Ok(())
            })?;
        assert_eq!(result.disposition, RetirementDisposition::RestoredChanged);
        assert_eq!(fs::read(&outside)?, b"outside sentinel");
        assert_eq!(fs::read(saved)?, b"verified bytes");
        assert!(
            fs::symlink_metadata(f.source.join("file"))?.file_type().is_symlink(),
            "replacement symlink lost after claim"
        );
        Ok(())
    }
    #[tokio::test]
    async fn preverification_refuses_content_mismatch_and_unplanned_entries_without_mutations()
    -> TestResult {
        let f = Fixture::new()?;
        fs::write(f.source.join("file"), b"different data")?;
        assert!(f.prepare().await.is_err(), "changed contents passed retirement preflight");
        assert!(f.source.exists(), "preflight failure removed source: {:?}", f.source);
        fs::write(f.source.join("file"), b"verified bytes")?;
        fs::write(f.source.join("new"), b"never copied")?;
        assert!(f.prepare().await.is_err(), "unplanned entry passed preflight");
        assert_eq!(fs::read(f.source.join("new"))?, b"never copied");
        assert_eq!(fs::read_dir(f._root.path())?.count(), 2);
        Ok(())
    }
    #[tokio::test]
    async fn cancellation_before_claim_leaves_source_and_namespace_intact() -> TestResult {
        let f = Fixture::new()?;
        let prepared = f.prepare().await?;
        let ctx = context();
        ctx.cancellation.cancel();
        assert!(
            matches!(
                claim(prepared, b".hics-retained-test".to_vec(), &ctx, |_| Ok(())),
                Err(VfsError::Cancelled)
            ),
            "cancelled claim did not report Cancelled"
        );
        assert!(f.source.exists(), "cancelled claim removed source: {:?}", f.source);
        assert_eq!(fs::read_dir(f._root.path())?.count(), 2);
        Ok(())
    }

    #[tokio::test]
    async fn raw_names_literal_links_and_hardlinks_survive_retained_claim() -> TestResult {
        use std::ffi::OsStr;
        let mut f = Fixture::new()?;
        let raw = OsStr::from_bytes(b"raw-\xff");
        fs::rename(f.source.join("file"), f.source.join(raw))?;
        fs::rename(f.target.join("file"), f.target.join(raw))?;
        f.nodes[1].relative = raw.as_bytes().to_vec();
        fs::hard_link(f.source.join(raw), f.source.join("hard"))?;
        fs::hard_link(f.target.join(raw), f.target.join("hard"))?;
        symlink(OsStr::from_bytes(b"../outside-\xfe"), f.source.join("link"))?;
        symlink(OsStr::from_bytes(b"../outside-\xfe"), f.target.join("link"))?;
        for (name, kind) in [("hard", EntryKind::File), ("link", EntryKind::Symlink)] {
            f.nodes.push(RetirementNode {
                relative: name.as_bytes().to_vec(),
                kind,
                source: observed(&f.source.join(name))?,
                target: observed(&f.target.join(name))?,
            });
        }
        let result =
            claim(f.prepare().await?, b".hics-retained-test".to_vec(), &context(), |_| Ok(()))?;
        assert_eq!(result.disposition, RetirementDisposition::RetainedVerified);
        let payload = f._root.path().join(".hics-retained-test/payload");
        assert_eq!(fs::read(payload.join(raw))?, b"verified bytes");
        assert_eq!(
            fs::metadata(payload.join(raw))?.ino(),
            fs::metadata(payload.join("hard"))?.ino()
        );
        assert_eq!(fs::read_link(payload.join("link"))?.as_os_str().as_bytes(), b"../outside-\xfe");
        Ok(())
    }

    #[tokio::test]
    async fn source_parent_symlink_pivot_only_restores_through_pinned_parent() -> TestResult {
        let container = tempfile::tempdir()?;
        let parent = container.path().join("parent");
        let saved = container.path().join("saved-parent");
        let outside = container.path().join("outside");
        fs::create_dir(&parent)?;
        fs::create_dir(&outside)?;
        let f = Fixture::new()?;
        let source = parent.join("source");
        fs::create_dir(&source)?;
        fs::write(source.join("file"), b"verified bytes")?;
        fs::create_dir(outside.join("source"))?;
        fs::write(outside.join("source/sentinel"), b"never touch")?;
        let nodes = vec![
            RetirementNode {
                relative: vec![],
                kind: EntryKind::Directory,
                source: observed(&source)?,
                target: observed(&f.target)?,
            },
            RetirementNode {
                relative: b"file".to_vec(),
                kind: EntryKind::File,
                source: observed(&source.join("file"))?,
                target: observed(&f.target.join("file"))?,
            },
        ];
        let prepared = crate::LocalBackend
            .prepare_retirement(uri(&source)?, uri(&f.target)?, nodes, context())
            .await?;
        let result = claim(prepared, b".hics-retained-test".to_vec(), &context(), |stage| {
            if matches!(stage, ClaimStage::BeforeRename) {
                fs::rename(&parent, &saved)?;
                symlink(&outside, &parent)?;
            }
            Ok(())
        })?;
        assert_eq!(result.disposition, RetirementDisposition::RestoredChanged);
        assert_eq!(fs::read(saved.join("source/file"))?, b"verified bytes");
        assert_eq!(fs::read(outside.join("source/sentinel"))?, b"never touch");
        assert_eq!(fs::read_dir(&outside)?.count(), 1);
        Ok(())
    }

    #[tokio::test]
    async fn parent_rename_after_claim_reports_actual_retained_location() -> TestResult {
        let container = tempfile::tempdir()?;
        let parent = container.path().join("parent");
        let moved = container.path().join("moved");
        fs::create_dir(&parent)?;
        let f = Fixture::new()?;
        let source = parent.join("source");
        fs::create_dir(&source)?;
        fs::write(source.join("file"), b"verified bytes")?;
        let mut nodes = f.nodes.clone();
        nodes[0].source = observed(&source)?;
        nodes[1].source = observed(&source.join("file"))?;
        let prepared = crate::LocalBackend
            .prepare_retirement(uri(&source)?, uri(&f.target)?, nodes, context())
            .await?;
        let result = claim(prepared, b".hics-retained-test".to_vec(), &context(), |stage| {
            if matches!(stage, ClaimStage::AfterRename) {
                fs::rename(&parent, &moved)?;
                fs::create_dir(&parent)?;
                // Occupy pinned original name so recovery retains rather than restoring.
                fs::create_dir(moved.join("source"))?;
                fs::write(moved.join("source/sentinel"), b"preserve")?;
            }
            Ok(())
        })?;
        assert_eq!(result.disposition, RetirementDisposition::RetainedChanged);
        assert_eq!(result.payload, Some(uri(&moved.join(".hics-retained-test/payload"))?));
        assert_ne!(result.payload.as_ref(), Some(&result.intended_payload));
        assert_eq!(fs::read(moved.join("source/sentinel"))?, b"preserve");
        assert_eq!(fs::read(moved.join(".hics-retained-test/payload/file"))?, b"verified bytes");
        Ok(())
    }

    #[tokio::test]
    async fn failed_barrier_aborts_before_claim_instead_of_testing_an_unperformed_swap()
    -> TestResult {
        let f = Fixture::new()?;
        let error =
            claim(f.prepare().await?, b".hics-retained-test".to_vec(), &context(), |stage| {
                match stage {
                    ClaimStage::BeforeRename => Err(io::Error::other("injected barrier failure")),
                    ClaimStage::AfterRename => Ok(()),
                }
            });
        assert!(
            matches!(error, Err(VfsError::InvalidInput(message)) if message.contains("injected barrier failure")),
            "injected barrier error did not propagate"
        );
        assert_eq!(fs::read(f.source.join("file"))?, b"verified bytes");
        hics_fm_test_fs::assert_absent!(f._root.path().join(".hics-retained-test/payload"));
        Ok(())
    }

    async fn retained_fixture() -> Result<(Fixture, RetirementClaim), Box<dyn std::error::Error>> {
        let f = Fixture::new()?;
        let claim =
            claim(f.prepare().await?, b".hics-retained-restore".to_vec(), &context(), |_| Ok(()))?;
        Ok((f, claim))
    }
    fn restore_fixture(
        f: &Fixture,
        claim: &RetirementClaim,
        barrier: impl FnMut(RestoreStage) -> io::Result<()>,
    ) -> Result<RetainedSourceRestore, VfsError> {
        restore(
            uri(&f.source).map_err(|e| invalid(e.to_string()))?,
            claim.payload.clone().ok_or_else(|| invalid("no payload"))?,
            claim.anchor.ok_or_else(|| invalid("no anchor"))?,
            b".hics-restore-test".to_vec(),
            &context(),
            barrier,
        )
    }
    #[tokio::test]
    async fn explicit_restore_is_no_clobber_and_preserves_retained_and_destination() -> TestResult {
        let (f, claim) = retained_fixture().await?;
        fs::create_dir(&f.source)?;
        fs::write(f.source.join("occupant"), b"never replace")?;
        let result = restore_fixture(&f, &claim, |_| Ok(()))?;
        assert!(
            matches!(result, RetainedSourceRestore::Unknown { .. }),
            "occupied restore destination must leave Unknown outcome"
        );
        assert_eq!(fs::read(f.source.join("occupant"))?, b"never replace");
        assert_eq!(
            fs::read(
                f._root.path().join(".hics-retained-restore/.hics-restore-test/payload/file")
            )?,
            b"verified bytes"
        );
        assert_eq!(fs::read(f.target.join("file"))?, b"verified bytes");
        Ok(())
    }
    #[tokio::test]
    async fn explicit_restore_claim_detects_preclaim_payload_swap_and_retains_both() -> TestResult {
        let (f, claim) = retained_fixture().await?;
        let private = f._root.path().join(".hics-retained-restore");
        let result = restore_fixture(&f, &claim, |stage| {
            if matches!(stage, RestoreStage::BeforeClaim) {
                fs::rename(private.join("payload"), private.join("selected-saved"))?;
                fs::create_dir(private.join("payload"))?;
                fs::write(private.join("payload/foreign"), b"foreign bytes")?;
            }
            Ok(())
        })?;
        assert!(
            matches!(result, RetainedSourceRestore::Unknown { .. }),
            "payload swap before claim not reported as Unknown"
        );
        hics_fm_test_fs::assert_absent!(f.source);
        assert_eq!(fs::read(private.join("selected-saved/file"))?, b"verified bytes");
        assert_eq!(fs::read(private.join(".hics-restore-test/payload/foreign"))?, b"foreign bytes");
        Ok(())
    }
    #[tokio::test]
    async fn explicit_restore_final_claim_swap_is_unknown_and_drops_no_data() -> TestResult {
        let (f, claim) = retained_fixture().await?;
        let stage_dir = f._root.path().join(".hics-retained-restore/.hics-restore-test");
        let result = restore_fixture(&f, &claim, |stage| {
            if matches!(stage, RestoreStage::BeforePublish) {
                fs::rename(stage_dir.join("payload"), stage_dir.join("selected-saved"))?;
                fs::create_dir(stage_dir.join("payload"))?;
                fs::write(stage_dir.join("payload/foreign"), b"foreign bytes")?;
            }
            Ok(())
        })?;
        assert!(
            matches!(result, RetainedSourceRestore::Unknown { .. }),
            "last claim swap not reported as Unknown"
        );
        assert_eq!(fs::read(stage_dir.join("selected-saved/file"))?, b"verified bytes");
        assert_eq!(fs::read(f.source.join("foreign"))?, b"foreign bytes");
        Ok(())
    }
    #[tokio::test]
    async fn explicit_restore_confirms_selected_inode_and_raw_name() -> TestResult {
        use std::ffi::OsStr;
        let f = Fixture::new()?;
        let source = f.source.with_file_name(OsStr::from_bytes(b"source-\xff%#"));
        fs::rename(&f.source, &source)?;
        let prepared = crate::LocalBackend
            .prepare_retirement(uri(&source)?, uri(&f.target)?, f.nodes.clone(), context())
            .await?;
        let claim = claim(prepared, b".hics-retained-restore".to_vec(), &context(), |_| Ok(()))?;
        let result = restore(
            uri(&source)?,
            claim.payload.ok_or("missing payload")?,
            claim.anchor.ok_or("missing anchor")?,
            b".hics-restore-test".to_vec(),
            &context(),
            |_| Ok(()),
        )?;
        assert!(
            matches!(result, RetainedSourceRestore::Restored { .. }),
            "valid raw-name payload did not return Restored"
        );
        assert_eq!(observed(&source)?, f.nodes[0].source);
        assert_eq!(fs::read(source.join("file"))?, b"verified bytes");
        Ok(())
    }
    #[tokio::test]
    async fn explicit_restore_cancellation_after_claim_retains_data_for_review() -> TestResult {
        let (f, claim) = retained_fixture().await?;
        let ctx = context();
        let result = restore(
            uri(&f.source)?,
            claim.payload.ok_or("missing payload")?,
            claim.anchor.ok_or("missing anchor")?,
            b".hics-restore-test".to_vec(),
            &ctx,
            |stage| {
                if matches!(stage, RestoreStage::AfterClaim) {
                    ctx.cancellation.cancel();
                }
                Ok(())
            },
        )?;
        assert!(
            matches!(result, RetainedSourceRestore::Unknown { .. }),
            "late cancellation lost review status"
        );
        hics_fm_test_fs::assert_absent!(f.source);
        assert_eq!(
            fs::read(
                f._root.path().join(".hics-retained-restore/.hics-restore-test/payload/file")
            )?,
            b"verified bytes"
        );
        Ok(())
    }
    #[tokio::test]
    async fn explicit_restore_crash_boundary_reports_claim_and_preserves_data() -> TestResult {
        let (f, claim) = retained_fixture().await?;
        let result = restore_fixture(&f, &claim, |stage| {
            if matches!(stage, RestoreStage::AfterClaim) {
                return Err(io::Error::other("simulated stop after claim"));
            }
            Ok(())
        })?;
        assert!(
            matches!(result, RetainedSourceRestore::Unknown { confirmed: Some(_), .. }),
            "crash boundary lost confirmed claim"
        );
        assert_eq!(
            fs::read(
                f._root.path().join(".hics-retained-restore/.hics-restore-test/payload/file")
            )?,
            b"verified bytes"
        );
        Ok(())
    }
    #[tokio::test]
    async fn explicit_restore_rejects_replaced_parent_quarantine_and_payload_before_mutation()
    -> TestResult {
        for changed in 0..3 {
            let (f, mut claim) = retained_fixture().await?;
            let anchor = claim.anchor.as_mut().ok_or("missing anchor")?;
            match changed {
                0 => anchor.source_parent.inode += 1,
                1 => anchor.quarantine.inode += 1,
                _ => anchor.payload.inode += 1,
            }
            assert!(
                restore_fixture(&f, &claim, |_| Ok(())).is_err(),
                "replaced recovery component accepted"
            );
            hics_fm_test_fs::assert_absent!(f.source);
            assert_eq!(
                fs::read(f._root.path().join(".hics-retained-restore/payload/file"))?,
                b"verified bytes"
            );
            hics_fm_test_fs::assert_absent!(
                f._root.path().join(".hics-retained-restore/.hics-restore-test")
            );
        }
        Ok(())
    }

    #[tokio::test]
    async fn explicit_restore_parent_pivot_never_touches_replacement_namespace() -> TestResult {
        let container = tempfile::tempdir()?;
        let parent = container.path().join("parent");
        let moved = container.path().join("moved-parent");
        fs::create_dir(&parent)?;
        let f = Fixture::new()?;
        let source = parent.join("source");
        fs::create_dir(&source)?;
        fs::write(source.join("file"), b"verified bytes")?;
        let mut nodes = f.nodes.clone();
        nodes[0].source = observed(&source)?;
        nodes[1].source = observed(&source.join("file"))?;
        let prepared = crate::LocalBackend
            .prepare_retirement(uri(&source)?, uri(&f.target)?, nodes, context())
            .await?;
        let retained = claim(prepared, b".hics-retained-restore".to_vec(), &context(), |_| Ok(()))?;
        let result = restore(
            uri(&source)?,
            retained.payload.ok_or("missing payload")?,
            retained.anchor.ok_or("missing anchor")?,
            b".hics-restore-test".to_vec(),
            &context(),
            |stage| {
                if matches!(stage, RestoreStage::BeforePublish) {
                    fs::rename(&parent, &moved)?;
                    fs::create_dir(&parent)?;
                    fs::create_dir(parent.join("source"))?;
                    fs::write(parent.join("source/sentinel"), b"replacement bytes")?;
                }
                Ok(())
            },
        )?;
        assert!(
            matches!(result, RetainedSourceRestore::Unknown { .. }),
            "parent pivot reported safe completion"
        );
        assert_eq!(fs::read(parent.join("source/sentinel"))?, b"replacement bytes");
        assert_eq!(fs::read(moved.join("source/file"))?, b"verified bytes");
        Ok(())
    }

    #[test]
    fn explicit_restore_process_stop_child() -> TestResult {
        let Some(root) = std::env::var_os("HICS_RESTORE_CRASH_FIXTURE") else {
            return Ok(());
        };
        let root = PathBuf::from(root);
        let source = root.join("source");
        let target = root.join("target");
        fs::create_dir(&source)?;
        fs::create_dir(&target)?;
        fs::write(source.join("file"), b"crash retained bytes")?;
        fs::write(target.join("file"), b"crash retained bytes")?;
        let nodes = vec![
            RetirementNode {
                relative: vec![],
                kind: EntryKind::Directory,
                source: observed(&source)?,
                target: observed(&target)?,
            },
            RetirementNode {
                relative: b"file".to_vec(),
                kind: EntryKind::File,
                source: observed(&source.join("file"))?,
                target: observed(&target.join("file"))?,
            },
        ];
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        let prepared = runtime.block_on(crate::LocalBackend.prepare_retirement(
            uri(&source)?,
            uri(&target)?,
            nodes,
            context(),
        ))?;
        let claim = claim(prepared, b".hics-retained-crash".to_vec(), &context(), |_| Ok(()))?;
        let _ = restore(
            uri(&source)?,
            claim.payload.ok_or("missing payload")?,
            claim.anchor.ok_or("missing anchor")?,
            b".hics-restore-crash".to_vec(),
            &context(),
            |stage| {
                if matches!(stage, RestoreStage::AfterClaim) {
                    // Real process termination: skips the restore result and every Rust destructor.
                    std::process::exit(93);
                }
                Ok(())
            },
        )?;
        Err("child did not reach crash boundary".into())
    }
    #[test]
    fn explicit_restore_process_stop_preserves_all_data_at_durable_intended_claim() -> TestResult {
        let root = tempfile::tempdir()?;
        // The child deliberately exits before its libtest summary. Capture that partial
        // harness output instead of interleaving it with the parent's complete results.
        let output = std::process::Command::new(std::env::current_exe()?)
            .args(["--exact", "retirement::tests::explicit_restore_process_stop_child"])
            .env("HICS_RESTORE_CRASH_FIXTURE", root.path())
            .output()?;
        assert_eq!(
            output.status.code(),
            Some(93),
            "child stdout={}; stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        hics_fm_test_fs::assert_absent!(root.path().join("source"));
        assert_eq!(
            fs::read(root.path().join(".hics-retained-crash/.hics-restore-crash/payload/file"))?,
            b"crash retained bytes"
        );
        assert_eq!(fs::read(root.path().join("target/file"))?, b"crash retained bytes");
        Ok(())
    }

    #[tokio::test]
    async fn explicit_restore_without_persisted_birth_never_mutates_namespace() -> TestResult {
        for missing in 0..3 {
            let (f, mut claim) = retained_fixture().await?;
            let anchor = claim.anchor.as_mut().ok_or("missing anchor")?;
            match missing {
                0 => anchor.source_parent.birth = None,
                1 => anchor.quarantine.birth = None,
                _ => anchor.payload.birth = None,
            }
            assert!(
                restore_fixture(&f, &claim, |_| Ok(())).is_err(),
                "missing birth timestamp allowed recovery"
            );
            hics_fm_test_fs::assert_absent!(f.source);
            hics_fm_test_fs::assert_absent!(
                f._root.path().join(".hics-retained-restore/.hics-restore-test")
            );
            assert_eq!(
                fs::read(f._root.path().join(".hics-retained-restore/payload/file"))?,
                b"verified bytes"
            );
        }
        Ok(())
    }

    #[tokio::test]
    async fn explicit_restore_external_replacement_after_publish_is_unknown() -> TestResult {
        let (f, claim) = retained_fixture().await?;
        let saved = f._root.path().join("published-selected-saved");
        let result = restore_fixture(&f, &claim, |stage| {
            if matches!(stage, RestoreStage::AfterPublish) {
                fs::rename(&f.source, &saved)?;
                fs::create_dir(&f.source)?;
                fs::write(f.source.join("foreign"), b"replacement survives")?;
            }
            Ok(())
        })?;
        assert!(
            matches!(result, RetainedSourceRestore::Unknown { .. }),
            "replacement after restore not marked Unknown"
        );
        assert_eq!(fs::read(saved.join("file"))?, b"verified bytes");
        assert_eq!(fs::read(f.source.join("foreign"))?, b"replacement survives");
        assert_eq!(fs::read(f.target.join("file"))?, b"verified bytes");
        Ok(())
    }

    #[tokio::test]
    async fn explicit_restore_claim_rename_error_is_unknown_and_retains_both_names() -> TestResult {
        let (f, claim) = retained_fixture().await?;
        let private = f._root.path().join(".hics-retained-restore");
        let result = restore_fixture(&f, &claim, |stage| {
            if matches!(stage, RestoreStage::BeforeClaim) {
                fs::create_dir(private.join(".hics-restore-test/payload"))?;
                fs::write(
                    private.join(".hics-restore-test/payload/foreign"),
                    b"foreign claim occupant",
                )?;
            }
            Ok(())
        })?;
        assert!(
            matches!(result, RetainedSourceRestore::Unknown { confirmed: Some(_), .. }),
            "claim rename failure lost confirmed location"
        );
        hics_fm_test_fs::assert_absent!(f.source);
        assert_eq!(fs::read(private.join("payload/file"))?, b"verified bytes");
        assert_eq!(
            fs::read(private.join(".hics-restore-test/payload/foreign"))?,
            b"foreign claim occupant"
        );
        Ok(())
    }

    #[tokio::test]
    async fn single_file_retirement_verifies_bytes_before_and_after_claim() -> TestResult {
        for stage in ["initial", "source", "target", "verified"] {
            let dir = tempfile::tempdir()?;
            let src = dir.path().join("original");
            let dst = dir.path().join("copy");
            fs::write(&src, b"original")?;
            fs::write(&dst, if stage == "initial" { b"modified" } else { b"original" })?;
            let identity = observed(&src)?;
            let nodes = vec![RetirementNode {
                relative: Vec::new(),
                kind: EntryKind::File,
                source: identity,
                target: observed(&dst)?,
            }];
            let prepared = crate::LocalBackend
                .prepare_retirement(uri(&src)?, uri(&dst)?, nodes, context())
                .await;
            if stage == "initial" {
                assert!(prepared.is_err(), "same-size content mismatch must refuse retirement");
                assert_eq!(fs::read(&src)?, b"original", "failed verification changed source");
                continue;
            }
            let result = claim(prepared?, b".hics-retained-test".to_vec(), &context(), |step| {
                if matches!(step, ClaimStage::BeforeRename) {
                    match stage {
                        "source" => fs::write(&src, b"modified")?,
                        "target" => fs::write(&dst, b"modified")?,
                        _ => {},
                    }
                }
                Ok(())
            })?;
            if stage == "verified" {
                assert_eq!(
                    result.disposition,
                    RetirementDisposition::RetainedVerified,
                    "matching copy"
                );
                hics_fm_test_fs::assert_absent!(src, "verified original name should be vacant");
                let payload = dir.path().join(".hics-retained-test/payload");
                assert_eq!(observed(&payload)?, identity, "original inode must remain recoverable");
                assert_eq!(fs::read(&payload)?, b"original", "payload must preserve data");
            } else {
                assert_eq!(
                    result.disposition,
                    RetirementDisposition::RestoredChanged,
                    "race on {stage}"
                );
                assert_eq!(
                    observed(&src)?,
                    identity,
                    "race on {stage} must restore original inode"
                );
                assert_eq!(
                    fs::read(&src)?,
                    if stage == "source" { b"modified" } else { b"original" },
                    "race on {stage}"
                );
            }
        }
        Ok(())
    }

    #[tokio::test]
    async fn destination_parent_swap_after_claim_restores_the_original() -> TestResult {
        let dir = tempfile::tempdir()?;
        let src = dir.path().join("source");
        let parent = dir.path().join("destination");
        let displaced = dir.path().join("displaced");
        fs::create_dir(&parent)?;
        let target = parent.join("file");
        fs::write(&src, b"selected")?;
        fs::copy(&src, &target)?;
        let nodes = vec![RetirementNode {
            relative: Vec::new(),
            kind: EntryKind::File,
            source: observed(&src)?,
            target: observed(&target)?,
        }];
        let prepared = crate::LocalBackend
            .prepare_retirement(uri(&src)?, uri(&target)?, nodes, context())
            .await?;
        let result = claim(prepared, b".hics-retained-test".to_vec(), &context(), |step| {
            if matches!(step, ClaimStage::AfterRename) {
                fs::rename(&parent, &displaced)?;
                fs::create_dir(&parent)?;
                fs::write(&target, b"unrelated")?;
            }
            Ok(())
        })?;
        assert_eq!(
            result.disposition,
            RetirementDisposition::RestoredChanged,
            "destination no longer visible"
        );
        assert_eq!(fs::read(src)?, b"selected", "original must return to the selected name");
        assert_eq!(fs::read(target)?, b"unrelated", "replacement must remain untouched");
        assert_eq!(fs::read(displaced.join("file"))?, b"selected", "displaced copy must survive");
        Ok(())
    }

    #[tokio::test]
    async fn recreated_source_name_requires_review_even_after_matching_readback() -> TestResult {
        let f = Fixture::new()?;
        let result =
            claim(f.prepare().await?, b".hics-retained-test".to_vec(), &context(), |stage| {
                if matches!(stage, ClaimStage::AfterRename) {
                    symlink("missing-foreign-target", &f.source)?;
                }
                Ok(())
            })?;
        assert_eq!(
            result.disposition,
            RetirementDisposition::RetainedChanged,
            "an occupied source name must prevent clean verification: {result:?}"
        );
        assert_eq!(
            fs::read_link(&f.source)?,
            Path::new("missing-foreign-target"),
            "foreign link at {:?}",
            f.source
        );
        assert_eq!(
            fs::read(f._root.path().join(".hics-retained-test/payload/file"))?,
            b"verified bytes",
            "lost original: {result:?}"
        );
        Ok(())
    }

    #[tokio::test]
    async fn relocated_quarantine_cannot_be_reported_as_verified_at_intended_path() -> TestResult {
        let f = Fixture::new()?;
        let private = f._root.path().join(".hics-retained-test");
        let moved = f._root.path().join("moved");
        let result =
            claim(f.prepare().await?, b".hics-retained-test".to_vec(), &context(), |stage| {
                if matches!(stage, ClaimStage::AfterRename) {
                    fs::rename(&private, &moved)?;
                    fs::create_dir(&private)?;
                    fs::write(private.join("payload"), b"foreign")?;
                }
                Ok(())
            })?;
        assert_eq!(
            result.disposition,
            RetirementDisposition::RetainedChanged,
            "relocated recovery directory must not pass verification: {result:?}"
        );
        assert_eq!(
            result.payload,
            Some(uri(&moved.join("payload"))?),
            "must identify moved payload: {result:?}"
        );
        assert_eq!(
            fs::read(private.join("payload"))?,
            b"foreign",
            "foreign replacement in {private:?}"
        );
        assert_eq!(
            fs::read(moved.join("payload/file"))?,
            b"verified bytes",
            "lost original in {moved:?}"
        );
        Ok(())
    }

    #[tokio::test]
    async fn verified_retained_payload_is_purged_only_after_anchor_check() -> TestResult {
        let f = Fixture::new()?;
        let claim =
            claim(f.prepare().await?, b".hics-retained-test".to_vec(), &context(), |_| Ok(()))?;
        let anchor = claim.anchor.ok_or("retained anchor missing")?;
        let payload = claim.payload.clone().ok_or("confirmed retained payload missing")?;
        let result = crate::LocalBackend
            .purge_retained_source(uri(&f.source)?, payload, anchor, context())
            .await?;
        assert!(
            matches!(result, RetainedSourcePurge::Purged { .. }),
            "verified retained payload was not purged: {result:?}"
        );
        hics_fm_test_fs::assert_absent!(f._root.path().join(".hics-retained-test/payload"));
        assert_eq!(fs::read(f.target.join("file"))?, b"verified bytes");
        hics_fm_test_fs::assert_absent!(f.source);
        Ok(())
    }

    #[tokio::test]
    async fn purge_refuses_a_replaced_payload_and_keeps_the_replacement() -> TestResult {
        let f = Fixture::new()?;
        let claim =
            claim(f.prepare().await?, b".hics-retained-test".to_vec(), &context(), |_| Ok(()))?;
        let anchor = claim.anchor.ok_or("retained anchor missing")?;
        let payload = claim.payload.clone().ok_or("confirmed retained payload missing")?;
        let payload_path = f._root.path().join(".hics-retained-test/payload");
        fs::rename(&payload_path, f._root.path().join("saved-payload"))?;
        fs::create_dir(&payload_path)?;
        fs::write(payload_path.join("foreign"), b"must survive")?;
        let result = crate::LocalBackend
            .purge_retained_source(uri(&f.source)?, payload, anchor, context())
            .await;
        assert!(result.is_err(), "purge accepted a replaced payload: {result:?}");
        assert_eq!(fs::read(payload_path.join("foreign"))?, b"must survive");
        assert_eq!(fs::read(f._root.path().join("saved-payload/file"))?, b"verified bytes");
        Ok(())
    }
}
