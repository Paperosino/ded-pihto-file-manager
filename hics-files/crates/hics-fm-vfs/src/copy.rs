//! Explicit initial single-regular-file copy policy, separate from user-facing defaults.
use crate::{OpContext, VfsError};
use hics_fm_core::Uri;
use std::{future::Future, pin::Pin};
/// Requested capabilities. No Default: callers must choose preservation/durability explicitly.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct CopyFileOptions {
    /// Optional precondition: pinned source must match this prior observation.
    pub expected_source: Option<crate::LocalIdentity>,
    /// Destination directory identity captured before the batch; checked on its opened FD.
    pub expected_target_parent: Option<crate::LocalIdentity>,
    /// Permit cloning. When false, local copies use explicit buffered I/O
    /// even for filesystems that can clone ranges transparently.
    pub reflink: bool,
    /// Preserve holes using extent discovery; unsupported discovery fails explicitly.
    pub preserve_sparse: bool,
    /// Preserve rwx permissions. When the final owner still matches the source, preserve
    /// S_ISUID/S_ISGID as well; otherwise those bits are cleared and reported. Without this
    /// flag the result is private mode 0600, independent of source permissions.
    pub preserve_mode: bool,
    /// Try to set the published inode's uid/gid to the source's owner. Ownership is a
    /// privileged attribute: an EPERM degradation is reported, never silently ignored.
    pub preserve_owner: bool,
    /// Preserve the source's pre-read atime and mtime.
    pub preserve_times: bool,
    /// Preserve visible non-ACL extended attributes; refusal is not silently ignored.
    pub preserve_xattrs: bool,
    /// Preserve POSIX access ACL through libacl. Requires preserve_mode.
    pub preserve_acl: bool,
    /// Allow only documented xattr-unavailable / SELinux-capability permission warnings.
    /// Data, ACL, resource-limit and other metadata errors remain fatal.
    pub allow_metadata_warnings: bool,
    /// Sync the completed inode before publication and destination directory afterwards.
    pub strict_durability: bool,
}
/// Transfer path used for the final data extent (earlier extents may use faster paths).
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum CopyMethod {
    /// No allocated extent was copied (empty/all-hole file).
    NoData,
    /// Whole-file filesystem clone.
    Reflink,
    /// In-kernel range copy.
    CopyFileRange,
    /// In-kernel sendfile transfer.
    Sendfile,
    /// Positioned read/write fallback with a bounded buffer.
    Buffered,
    /// Bounded VFS stream into a local destination (the archive-backend strategy).
    ArchiveStream,
}
/// Bounded, deduplicated metadata degradation; values and attribute names are not stored.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CopyWarnings {
    /// Visible non-ACL xattrs could not be read or set because the FS lacks support.
    pub xattrs_unsupported: bool,
    /// SELinux context preservation was denied by the current credentials.
    pub selinux_denied: bool,
    /// File capability preservation was denied by the current credentials.
    pub capabilities_denied: bool,
    /// The requested source uid/gid could not be applied. File ownership differs.
    pub owner_denied: bool,
    /// NFS refused an ownership or extended attribute write.
    pub nfs_server_denied: bool,
    /// The final owner differs from the source, so S_ISUID/S_ISGID were removed.
    pub special_bits_cleared: bool,
}
/// Exact container stamp and declared member metadata for a non-local stream source.
///
/// The stamp describes the outer container file that was opened. `member_uri` is the exact
/// typed archive URI (container path plus selector/chain). `member_size` and `member_crc32`
/// are declared by the index, not verified: ZIP declares both, while TAR declares size and
/// no content CRC (`member_crc32 == None`). Verified EOF evidence is reported separately
/// through [`StreamEvidence`] and must not be inferred from this value.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ArchiveSourceIdentity {
    /// Container device major number.
    pub container_device_major: u32,
    /// Container device minor number.
    pub container_device_minor: u32,
    /// Container inode number.
    pub container_inode: u64,
    /// Container file length in bytes.
    pub container_size: u64,
    /// Container modification time, whole seconds.
    pub container_mtime_sec: i64,
    /// Container modification time, nanoseconds.
    pub container_mtime_nsec: i64,
    /// Container status-change time, whole seconds.
    pub container_ctime_sec: i64,
    /// Container status-change time, nanoseconds.
    pub container_ctime_nsec: i64,
    /// Exact typed archive URI of the selected member.
    pub member_uri: String,
    /// Decoded member length declared by the index, in bytes.
    pub member_size: u64,
    /// CRC-32 declared by the index, not verified; `None` when the format declares none (TAR).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member_crc32: Option<u32>,
}
/// Typed identity of a read-only VFS stream source.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum SourceIdentity {
    /// Archive container and member evidence.
    Archive(ArchiveSourceIdentity),
}
/// Which verification policy a streamed member used at verified EOF.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum StreamCrcPolicy {
    /// ZIP: the declared CRC-32 was checked against the verified decoded bytes.
    Declared,
    /// TAR: no content CRC is declared; verification is declared size plus container stamp.
    NotDeclared,
}
/// Evidence a streaming source may publish only after its declared member reached EOF.
///
/// For ZIP the declared CRC and size are checked against the decoded bytes. TAR declares no
/// content CRC, so its policy is [`StreamCrcPolicy::NotDeclared`] and `verified_crc32` is
/// `None`: the verified identity is the declared size plus the revalidated container stamp.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct VerifiedSourceIdentity {
    /// Exact typed archive URI of the streamed member.
    pub member_uri: String,
    /// Decoded bytes verified by the source reader.
    pub verified_size: u64,
    /// CRC-32 declared by the container, if the format declares one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declared_crc32: Option<u32>,
    /// CRC-32 computed over verified decoded bytes only when a CRC policy was declared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified_crc32: Option<u32>,
    /// Verification policy that produced this evidence.
    pub crc_policy: StreamCrcPolicy,
    /// Container device major number revalidated at EOF.
    pub container_device_major: u32,
    /// Container device minor number revalidated at EOF.
    pub container_device_minor: u32,
    /// Container inode number revalidated at EOF.
    pub container_inode: u64,
    /// Container file length revalidated at EOF.
    pub container_size: u64,
    /// Container modification time, whole seconds, revalidated at EOF.
    pub container_mtime_sec: i64,
    /// Container modification time, nanoseconds, revalidated at EOF.
    pub container_mtime_nsec: i64,
    /// Container status-change time, whole seconds, revalidated at EOF.
    pub container_ctime_sec: i64,
    /// Container status-change time, nanoseconds, revalidated at EOF.
    pub container_ctime_nsec: i64,
    /// True only when the pinned descriptor and current path were revalidated at EOF.
    pub container_revalidated: bool,
}
/// Shared handle that stays empty until a stream's `finish` succeeds and verifies its member.
#[derive(Clone, Debug, Default)]
pub struct StreamEvidence {
    // LOCK: The producer publishes one verified identity for the consumer of the same stream.
    verified: std::sync::Arc<std::sync::Mutex<Option<VerifiedSourceIdentity>>>,
}
/// One-shot backend reader for a forward-only decoded stream.
///
/// There is deliberately no offset and no random access here. Each call consumes the next
/// bounded chunk of the one member opened for this stream. The handle is not cloneable so two
/// consumers cannot race the same cursor or a shared file cursor. Futures borrow the reader so
/// tests can wrap and gate a real backend reader.
/// Boxed futures keep dynamic dispatch object-safe and preserve cancellation
/// across backends without committing callers to a concrete executor.
pub trait StreamRead: Send + Sync {
    /// Consume the next chunk of at most `max_length` bytes. Empty means EOF only.
    fn read_next<'a>(
        &'a mut self,
        max_length: u32,
        cx: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, VfsError>> + Send + Sync + 'a>>;
    /// Finish verification against the pinned container. Must precede publication.
    fn finish<'a>(
        &'a mut self,
        cx: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<VerifiedSourceIdentity, VfsError>> + Send + Sync + 'a>>;
}
/// Non-clone owner of one forward-only decoded stream cursor.
pub struct StreamCursor(Option<Box<dyn StreamRead>>);
/// Read-only VFS source ready for a cross-backend stream copy.
///
/// `reader` is forward-only and one-shot. `evidence` is shared with the opened source and
/// stays empty until `finish` succeeds after verifying declared size/CRC policy and the
/// revalidated container. Reaching the declared byte count in `read_next` never publishes it.
/// Owned source description carrying one single-owner stream cursor.
pub struct StreamSource {
    /// One-shot forward-only decoded stream; not cloneable and without random access.
    pub reader: StreamCursor,
    /// Declared identity of the exact member carried by `reader`.
    pub identity: SourceIdentity,
    /// Declared logical byte length of the member.
    pub logical_bytes: u64,
    /// Shared EOF verification handle; empty until a successful `finish`.
    pub evidence: StreamEvidence,
}
/// Result of opening a read-only non-local stream source.
pub type StreamSourceRequest =
    Pin<Box<dyn Future<Output = Result<StreamSource, VfsError>> + Send + Sync>>;
/// Destination backend contract for a verified VFS stream.
///
/// This is a separate typed boundary from `VfsBackend::copy_file`: the source is not a local
/// path and must not be projected onto one. A destination implementation owns the local
/// staging, publication, metadata and durability pipeline.
/// Boxed futures keep dynamic dispatch object-safe and preserve cancellation
/// across backends without committing callers to a concrete executor.
pub trait StreamDestination: Send + Sync + 'static {
    /// Copy one verified read-only VFS stream into a local-file destination.
    fn copy_file_from_stream(
        &self,
        source: &Uri,
        stream: StreamSource,
        target: &Uri,
        options: CopyFileOptions,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<CopyReceipt, VfsError>> + Send + Sync>>;
}
/// Successful publication of a complete regular file, not an Undo authorization token.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct CopyReceipt {
    /// Explicit metadata losses even when file publication succeeds.
    pub warnings: CopyWarnings,
    /// Actual published inode observed through its owned descriptor, when supported.
    pub published_identity: Option<crate::LocalIdentity>,
    /// Final logical size, including holes.
    pub logical_bytes: u64,
    /// Logical bytes skipped as holes during transfer. None for whole-file
    /// clones and backends without extent accounting. Not physical allocation.
    pub hole_bytes: Option<u64>,
    /// Final transfer path used.
    pub method: CopyMethod,
    /// Hole preservation was requested and supported (or whole-file cloning was used).
    pub sparse_preserved: bool,
    /// Whether this copy ran without its staging file (REQ-OPS-947/955).
    ///
    /// Reported separately from `method`, which describes the transfer path: a buffered copy
    /// is not the same risk as one written straight to its final name.
    pub safety: CopySafety,
}

/// How safe the publication of a copy was.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum CopySafety {
    /// Staged, verified and published atomically. An interruption cannot leave a partial
    /// file under the final name.
    #[default]
    Staged,
    /// Written straight to the final name because there was no room for a staging file. An
    /// interruption can leave a truncated file that looks like a complete one.
    Direct,
}

/// Current data-transfer stage. Data completion does not authorize success or Undo.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum CopyStage {
    /// Admission, source validation or destination preparation has not finished.
    #[default]
    Preparing,
    /// Logical file extents are being copied (holes/reflink count as logical coverage).
    Data,
    /// Data is staged; validation, metadata, durability and publication remain.
    Finalizing,
}
/// One bounded observation of a single copy attempt, independent of its terminal receipt.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CopyProgressSnapshot {
    /// Observation epoch for retries of the same file; zero means no attempt.
    pub attempt: u64,
    /// Logical bytes staged so far; not physical disk/network traffic.
    pub logical_bytes: u64,
    /// Measured data bytes for an extent-aware transfer. None when the
    /// backend reports logical progress only (e.g. whole-file cloning).
    pub data_bytes: Option<u64>,
    /// Pinned source length, once known. Unknown is distinct from an empty file.
    pub total_bytes: Option<u64>,
    /// Data transfer or nonterminal finalization.
    pub stage: CopyStage,
}
/// Constant-memory latest-value transfer observation. Never calls user/UI code.
#[derive(Debug, Default)]
pub struct CopyProgress(
    std::sync::Mutex<CopyProgressSnapshot>,
    std::sync::Mutex<Option<hics_fm_core::Uri>>,
);
impl CopyFileOptions {
    /// Construct an explicit private data copy; this is not the application's copy default.
    #[must_use]
    pub const fn private_data() -> Self {
        Self {
            expected_source: None,
            expected_target_parent: None,
            reflink: true,
            preserve_sparse: true,
            preserve_mode: false,
            preserve_owner: false,
            preserve_times: false,
            preserve_xattrs: false,
            preserve_acl: false,
            allow_metadata_warnings: false,
            strict_durability: false,
        }
    }
}
impl CopyWarnings {
    /// No metadata degradation was reported.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        !self.xattrs_unsupported
            && !self.selinux_denied
            && !self.capabilities_denied
            && !self.owner_denied
            && !self.nfs_server_denied
            && !self.special_bits_cleared
    }
}
impl VerifiedSourceIdentity {
    /// Whether verified EOF evidence confirms the declaration opened by the source.
    #[must_use]
    pub fn confirms(&self, declared: &ArchiveSourceIdentity) -> bool {
        self.member_uri == declared.member_uri
            && self.verified_size == declared.member_size
            && self.declared_crc32 == declared.member_crc32
            && self.container_device_major == declared.container_device_major
            && self.container_device_minor == declared.container_device_minor
            && self.container_inode == declared.container_inode
            && self.container_size == declared.container_size
            && self.container_mtime_sec == declared.container_mtime_sec
            && self.container_mtime_nsec == declared.container_mtime_nsec
            && self.container_ctime_sec == declared.container_ctime_sec
            && self.container_ctime_nsec == declared.container_ctime_nsec
            && self.container_revalidated
            && match self.crc_policy {
                StreamCrcPolicy::Declared => {
                    self.declared_crc32.is_some() && self.verified_crc32 == self.declared_crc32
                },
                StreamCrcPolicy::NotDeclared => {
                    self.declared_crc32.is_none() && self.verified_crc32.is_none()
                },
            }
    }
}
impl StreamEvidence {
    /// Construct an empty evidence handle.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    /// Publish verified EOF evidence. Returns false when evidence was already published.
    ///
    /// Only the source reader may call this from a successful `finish`, after size, CRC policy
    /// and container revalidation passed. It is not a success receipt for a source that merely
    /// returned all bytes without verification.
    pub fn publish(&self, evidence: VerifiedSourceIdentity) -> bool {
        let mut slot = self.verified.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if slot.is_some() {
            return false;
        }
        *slot = Some(evidence);
        true
    }
    /// Verified EOF evidence, or `None` while the member has not been verified.
    #[must_use]
    pub fn verified(&self) -> Option<VerifiedSourceIdentity> {
        self.verified.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }
}
impl StreamCursor {
    /// Take ownership of a backend stream reader.
    #[must_use]
    pub fn new(reader: impl StreamRead + 'static) -> Self {
        Self(Some(Box::new(reader)))
    }
    /// # Errors: returns an error when the operation fails.
    /// Consume the next bounded chunk. Empty means EOF; only `finish` publishes evidence.
    pub async fn read_next(&mut self, max_length: u32, cx: OpContext) -> Result<Vec<u8>, VfsError> {
        cx.check()?;
        if max_length == 0 || max_length > 1024 * 1024 {
            return Err(VfsError::InvalidInput("invalid stream read length".into()));
        }
        let reader = self
            .0
            .as_mut()
            .ok_or_else(|| VfsError::InvalidInput("archive stream failed".into()))?;
        let data = reader.read_next(max_length, cx.child()).await?;
        cx.check()?;
        if data.len() > usize::try_from(max_length).unwrap_or(usize::MAX) {
            return Err(VfsError::InvalidInput("oversized stream chunk".into()));
        }
        Ok(data)
    }
    /// # Errors: returns an error when the operation fails.
    /// Revalidate the container and return verified EOF evidence.
    ///
    /// Take the reader before checking cancellation. A failed or abandoned finish
    /// permanently closes this cursor, including when the delegate never started.
    /// Successful publication of evidence belongs to the backend. A later cancellation
    /// can still stop the destination, but cannot undo successful verification.
    pub async fn finish(&mut self, cx: OpContext) -> Result<VerifiedSourceIdentity, VfsError> {
        let mut reader =
            self.0.take().ok_or_else(|| VfsError::InvalidInput("archive stream failed".into()))?;
        cx.check()?;
        let verified = reader.finish(cx.child()).await?;
        self.0 = Some(reader);
        Ok(verified)
    }
}

impl CopySafety {
    /// The stable name used in operation reports (REQ-OPS-955).
    #[must_use]
    pub fn report_name(self) -> &'static str {
        match self {
            CopySafety::Staged => "safe",
            CopySafety::Direct => "direct",
        }
    }

    /// Whether the interface must warn before and report after (REQ-OPS-948/951).
    #[must_use]
    pub fn requires_warning(self) -> bool {
        self == CopySafety::Direct
    }
}
impl CopyReceipt {
    /// Assemble a successful backend receipt.
    #[must_use]
    pub fn new(logical_bytes: u64, method: CopyMethod, sparse_preserved: bool) -> Self {
        Self {
            logical_bytes,
            hole_bytes: None,
            method,
            sparse_preserved,
            published_identity: None,
            warnings: CopyWarnings::default(),
            // The default is the staged path, so every existing caller keeps promising what
            // it always promised; only the backend that skips staging says otherwise.
            safety: CopySafety::Staged,
        }
    }

    /// Mark how this copy was published (REQ-OPS-955).
    #[must_use]
    pub fn with_safety(mut self, safety: CopySafety) -> Self {
        self.safety = safety;
        self
    }
}
impl CopyProgress {
    /// Record the actual exclusive name, including any keep-both suffix.
    pub fn direct_publication(&self, path: &hics_fm_core::Uri) {
        *self.1.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(path.clone());
    }

    /// Diagnostic only. The name may have been replaced since publication.
    #[must_use]
    pub fn direct_path(&self) -> Option<hics_fm_core::Uri> {
        self.1.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    /// Read a consistent observation without waiting for disk work.
    #[must_use]
    pub fn snapshot(&self) -> CopyProgressSnapshot {
        *self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    /// Begin a fresh backend attempt using the pinned source size.
    pub fn begin(&self, total_bytes: u64) {
        *self.1.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        let mut state = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(attempt) = state.attempt.checked_add(1) else {
            // Exhausted telemetry identity never wraps into an old observation epoch.
            state.total_bytes = None;
            state.logical_bytes = 0;
            state.data_bytes = None;
            state.stage = CopyStage::Preparing;
            return;
        };
        *state = CopyProgressSnapshot {
            attempt,
            logical_bytes: 0,
            data_bytes: None,
            total_bytes: Some(total_bytes),
            stage: CopyStage::Data,
        };
    }
    /// Advance logical coverage monotonically within this attempt, bounded by its size.
    pub fn advance_to(&self, logical_bytes: u64) {
        let mut state = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.stage == CopyStage::Data {
            if let Some(total) = state.total_bytes {
                state.logical_bytes = state.logical_bytes.max(logical_bytes.min(total));
            }
        }
    }
    /// Advance past one non-overlapping chunk, including any holes before
    /// the new offset. Retain the logical offset separately for recovery.
    pub fn advance_extent(&self, end: u64, written: u64) {
        let mut state = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.stage != CopyStage::Data {
            return;
        }
        if let Some(total) = state.total_bytes {
            let next = end.min(total).max(state.logical_bytes);
            let delta = written.min(next - state.logical_bytes);
            state.data_bytes = Some(state.data_bytes.unwrap_or(state.logical_bytes) + delta);
            state.logical_bytes = next;
        }
    }

    /// Data is staged, but checks/fsync/publication and the engine's journal may still fail.
    pub fn finalizing(&self) {
        let mut state = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(total) = state.total_bytes {
            state.logical_bytes = total;
            state.stage = CopyStage::Finalizing;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retry_epoch_advances_and_exhaustion_disables_telemetry_without_wrapping() {
        let progress = CopyProgress::default();
        progress.begin(100);
        progress.advance_to(90);
        let first = progress.snapshot().attempt;
        progress.begin(100);
        progress.advance_to(95);
        assert_eq!(progress.snapshot().attempt, first + 1);
        let exhausted = CopyProgress::default();
        exhausted.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).attempt = u64::MAX;
        for _ in 0..2 {
            exhausted.begin(100);
            exhausted.advance_to(100);
            exhausted.finalizing();
            assert_eq!(exhausted.snapshot().attempt, u64::MAX);
            assert_eq!(exhausted.snapshot().total_bytes, None);
            assert_eq!(exhausted.snapshot().stage, CopyStage::Preparing);
        }
    }
    #[test]
    fn sparse_progress_excludes_skipped_bytes_and_deduplicates_offsets() {
        let progress = CopyProgress::default();
        progress.begin(1000);
        progress.advance_extent(950, 50);
        progress.advance_extent(950, 50);
        progress.advance_extent(800, 700);
        assert_eq!(progress.snapshot().data_bytes, Some(50));
        progress.advance_extent(u64::MAX, u64::MAX);
        progress.finalizing();
        assert_eq!(progress.snapshot().data_bytes, Some(100));
        assert_eq!(progress.snapshot().logical_bytes, 1000);
        progress.begin(100);
        assert_eq!(progress.snapshot().data_bytes, None);
    }
    #[test]
    fn attempt_progress_is_bounded_monotonic_and_never_a_success_receipt() {
        let progress = CopyProgress::default();
        progress.advance_to(100);
        progress.finalizing();
        assert_eq!(progress.snapshot(), CopyProgressSnapshot::default());
        progress.begin(u64::MAX);
        progress.advance_to(u64::MAX - 1);
        progress.advance_to(1);
        assert_eq!(progress.snapshot().logical_bytes, u64::MAX - 1);
        progress.finalizing();
        progress.advance_to(0);
        assert_eq!(progress.snapshot().stage, CopyStage::Finalizing);
        assert_eq!(progress.snapshot().logical_bytes, u64::MAX);
        progress.begin(0);
        assert_eq!(progress.snapshot().total_bytes, Some(0));
        assert_eq!(progress.snapshot().stage, CopyStage::Data);
        progress.advance_to(u64::MAX);
        assert_eq!(progress.snapshot().logical_bytes, 0);
    }

    fn declaration(crc: Option<u32>) -> ArchiveSourceIdentity {
        ArchiveSourceIdentity {
            container_device_major: 8,
            container_device_minor: 1,
            container_inode: 42,
            container_size: 4096,
            container_mtime_sec: 10,
            container_mtime_nsec: 11,
            container_ctime_sec: 12,
            container_ctime_nsec: 13,
            member_uri: "archive:///a.zip!/member".into(),
            member_size: 99,
            member_crc32: crc,
        }
    }

    fn evidence(policy: StreamCrcPolicy, verified_crc: Option<u32>) -> VerifiedSourceIdentity {
        VerifiedSourceIdentity {
            member_uri: "archive:///a.zip!/member".into(),
            verified_size: 99,
            declared_crc32: matches!(policy, StreamCrcPolicy::Declared).then_some(7),
            verified_crc32: verified_crc,
            crc_policy: policy,
            container_device_major: 8,
            container_device_minor: 1,
            container_inode: 42,
            container_size: 4096,
            container_mtime_sec: 10,
            container_mtime_nsec: 11,
            container_ctime_sec: 12,
            container_ctime_nsec: 13,
            container_revalidated: true,
        }
    }

    #[test]
    fn zip_evidence_confirms_declared_crc_while_tar_claims_no_content_crc() {
        let zip_declared = declaration(Some(7));
        let zip = evidence(StreamCrcPolicy::Declared, Some(7));
        assert!(zip.confirms(&zip_declared), "matching ZIP evidence must confirm: {zip:?}");
        assert!(
            !evidence(StreamCrcPolicy::Declared, Some(8)).confirms(&zip_declared),
            "a wrong verified CRC must not confirm"
        );
        assert!(
            !evidence(StreamCrcPolicy::NotDeclared, None).confirms(&zip_declared),
            "a no-CRC policy must not confirm a ZIP declaration"
        );
        let tar_declared = declaration(None);
        let tar = evidence(StreamCrcPolicy::NotDeclared, None);
        assert!(tar.confirms(&tar_declared), "matching TAR evidence must confirm: {tar:?}");
        assert!(
            !evidence(StreamCrcPolicy::NotDeclared, Some(0)).confirms(&tar_declared),
            "TAR evidence must not claim a verified content CRC"
        );
        assert!(
            !evidence(StreamCrcPolicy::Declared, Some(7)).confirms(&tar_declared),
            "a CRC policy must not confirm a TAR declaration"
        );
    }

    #[test]
    fn evidence_requires_exact_uri_size_stamp_and_eof_revalidation() {
        let declared = declaration(Some(7));
        let base = evidence(StreamCrcPolicy::Declared, Some(7));
        assert!(base.confirms(&declared), "base evidence must confirm: {base:?}");
        let mut wrong_uri = base.clone();
        wrong_uri.member_uri.push('x');
        assert!(!wrong_uri.confirms(&declared), "changed member URI must not confirm");
        let mut wrong_size = base.clone();
        wrong_size.verified_size += 1;
        assert!(!wrong_size.confirms(&declared), "changed verified size must not confirm");
        let mut wrong_inode = base.clone();
        wrong_inode.container_inode += 1;
        assert!(!wrong_inode.confirms(&declared), "changed container inode must not confirm");
        let mut wrong_stamp = base.clone();
        wrong_stamp.container_mtime_nsec += 1;
        assert!(!wrong_stamp.confirms(&declared), "changed container stamp must not confirm");
        let mut unrevalidated = base;
        unrevalidated.container_revalidated = false;
        assert!(
            !unrevalidated.confirms(&declared),
            "evidence without EOF container revalidation must not confirm"
        );
    }

    #[test]
    fn evidence_handle_stays_empty_then_publishes_once() {
        let handle = StreamEvidence::new();
        assert!(handle.verified().is_none(), "new evidence handle must be empty");
        let first = evidence(StreamCrcPolicy::Declared, Some(7));
        assert!(handle.publish(first.clone()), "first publication must succeed");
        assert_eq!(handle.verified().as_ref(), Some(&first), "published evidence must be readable");
        assert!(!handle.publish(first.clone()), "second publication must be refused");
        assert_eq!(
            handle.verified().as_ref(),
            Some(&first),
            "refused publication must not replace evidence"
        );
    }
}
