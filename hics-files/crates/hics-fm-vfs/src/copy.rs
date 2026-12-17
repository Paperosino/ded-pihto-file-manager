//! Explicit initial single-regular-file copy policy, separate from user-facing defaults.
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
    /// The final owner differs from the source, so S_ISUID/S_ISGID were removed.
    pub special_bits_cleared: bool,
}
impl CopyWarnings {
    /// No metadata degradation was reported.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        !self.xattrs_unsupported
            && !self.selinux_denied
            && !self.capabilities_denied
            && !self.owner_denied
            && !self.special_bits_cleared
    }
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
pub enum CopySafety {
    /// Staged, verified and published atomically. An interruption cannot leave a partial
    /// file under the final name.
    #[default]
    Staged,
    /// Written straight to the final name because there was no room for a staging file. An
    /// interruption can leave a truncated file that looks like a complete one.
    Direct,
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

/// Current data-transfer stage. Data completion does not authorize success or Undo.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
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
mod progress_tests {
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
}
