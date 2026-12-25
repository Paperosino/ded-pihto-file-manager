//! Provider routing, recovery admission and archive-copy entry points.
use super::*;

impl OperationEngine {
    /// # Errors: returns an error when the operation fails.
    /// Open an engine with typed source routing and a local stream destination.
    ///
    /// `sources` resolves non-local schemes (for example `archive`) to a read-only
    /// `VfsBackend`; `stream_destination` is the local backend boundary that owns staging,
    /// publication, metadata and durability for stream copies. Existing single-backend
    /// callers use [`OperationEngine::open`] and keep their local→local behavior.
    pub async fn open_with_providers(
        path: impl AsRef<std::path::Path>,
        backend: Arc<dyn VfsBackend>,
        sources: Arc<BackendRegistry>,
        stream_destination: Option<Arc<dyn StreamDestination>>,
        limits: Limits,
    ) -> Result<Self, OperationError> {
        let path = path.as_ref().to_path_buf();
        let journal = tokio::task::spawn_blocking(move || {
            if !path.is_absolute() {
                return Err(JournalError::Invalid("journal path must be absolute"));
            }
            let parent = path.parent().ok_or(JournalError::Invalid("journal parent required"))?;
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(parent)?;
            Journal::open(&path, limits)
        })
        .await
        .map_err(|error| OperationError::worker_failure("operation", error))??;
        if journal.tail_offset().is_some() || journal.unresolved().next().is_some() {
            return Err(OperationError::RecoveryRequired);
        }
        Ok(Self(Arc::new(Inner {
            spawner: Arc::new(hics_fm_vfs::spawner::TrackedSpawner::default()),
            backend,
            sources,
            stream_destination,
            // LOCK: Recovery and execution must serialize writes to this journal.
            journal: Arc::new(Mutex::new(journal)),
            queue: Arc::new(Semaphore::new(64)),
            running: Arc::new(Semaphore::new(RUNNING as usize)),
            directories: StdMutex::new(BTreeMap::new()),
            paused: AtomicBool::new(false),
            closing: AtomicBool::new(false),
        })))
    }
    /// # Errors: returns an error when the operation fails.
    /// Explicit recovery admission for an existing private journal only.
    /// Never creates a missing file/parent or repairs a torn tail. Ordinary execute
    /// stays paused while unresolved history exists; clean journals admit ordinary
    /// work. Correlated restore acquires the exclusive running permit in either case.
    pub async fn open_for_recovery(
        path: impl AsRef<std::path::Path>,
        backend: Arc<dyn VfsBackend>,
        limits: Limits,
    ) -> Result<Self, OperationError> {
        Self::open_for_recovery_with_providers(
            path,
            backend,
            Arc::new(BackendRegistry::default()),
            None,
            limits,
        )
        .await
    }
    /// # Errors: returns an error when the operation fails.
    /// Recovery admission retaining the same typed source/destination providers as the
    /// ordinary engine. Recovery never turns an archive source into a local path.
    pub async fn open_for_recovery_with_providers(
        path: impl AsRef<std::path::Path>,
        backend: Arc<dyn VfsBackend>,
        sources: Arc<BackendRegistry>,
        stream_destination: Option<Arc<dyn StreamDestination>>,
        limits: Limits,
    ) -> Result<Self, OperationError> {
        let path = path.as_ref().to_path_buf();
        let journal = tokio::task::spawn_blocking(move || Journal::open_existing(&path, limits))
            .await
            .map_err(|error| OperationError::worker_failure("operation", error))??;
        if journal.tail_offset().is_some() {
            return Err(JournalError::TornTail.into());
        }
        let paused = journal.unresolved().next().is_some();
        Ok(Self(Arc::new(Inner {
            spawner: Arc::new(hics_fm_vfs::spawner::TrackedSpawner::default()),
            backend,
            sources,
            stream_destination,
            // LOCK: Recovery and execution must serialize writes to this journal.
            journal: Arc::new(Mutex::new(journal)),
            queue: Arc::new(Semaphore::new(64)),
            running: Arc::new(Semaphore::new(RUNNING as usize)),
            directories: StdMutex::new(BTreeMap::new()),
            paused: AtomicBool::new(paused),
            closing: AtomicBool::new(false),
        })))
    }
    /// # Errors: returns an error when the operation fails.
    /// Copy one verified archive member stream into a local destination.
    ///
    /// This is the narrow OPS-020 engine route: the engine must have been opened with
    /// [`OperationEngine::open_with_providers`], a registry containing the `archive` source
    /// backend, and a local [`StreamDestination`]. A local→archive target is refused by
    /// `execute` with a typed `Unsupported`; no local-path fallback is attempted.
    ///
    /// The §5.2 archive row is authoritative: `reflink`/`preserve_sparse` are normalized off
    /// for an archive source and the copy is reported as `CopyMethod::ArchiveStream`.
    /// Archive entries carry no Unix owner/mode/xattr/ACL or atime evidence, so options that
    /// request those metadata classes are refused with typed `Unsupported` before intent.
    pub async fn copy_archive_to_local(
        &self,
        source: Uri,
        target: Uri,
        options: CopyFileOptions,
        context: OpContext,
    ) -> Result<Receipt, OperationError> {
        self.execute(Mutation::CopyFile { source, target, options }, context).await
    }
    /// # Errors: returns an error when the operation fails.
    /// Inspect unresolved entries after an uncertain result. Running operations are
    /// not exposed as recovery work. All journal access stays off the calling thread.
    pub async fn recovery_entries(&self) -> Result<Vec<crate::RecoveryEntry>, OperationError> {
        self.recovery_report().await.map(|report| report.pending)
    }
    /// # Errors: returns an error when the operation fails.
    /// Coherent bounded snapshot of pending recovery work and completed warnings.
    pub async fn recovery_report(&self) -> Result<crate::RecoveryReport, OperationError> {
        if self.0.closing.load(Ordering::Acquire) {
            return Err(VfsError::Cancelled.into());
        }
        let admission =
            self.0.queue.clone().try_acquire_owned().map_err(|_| OperationError::Busy)?;
        let shared = self.0.clone();
        self.journal(move |journal| {
            let _admission = admission;
            if journal.tail_offset().is_some() {
                return Err(JournalError::TornTail.into());
            }
            Ok(crate::RecoveryReport {
                pending: if shared.paused.load(Ordering::Acquire) {
                    crate::recovery_entries(journal)
                } else {
                    Vec::new()
                },
                torn_tail_offset: None,
                warnings: crate::warning_entries(journal),
            })
        })
        .await
    }
    /// # Errors: returns an error when the operation fails.
    /// Explicitly acknowledge one reviewed uncertain result without touching its
    /// filesystem objects. Waits for owned jobs before persisting the decision.
    /// This does not assert success or make the operation eligible for undo.
    pub async fn acknowledge_reviewed(
        &self,
        op: OpId,
        context: OpContext,
    ) -> Result<(), OperationError> {
        if self.0.closing.load(Ordering::Acquire) {
            return Err(VfsError::Cancelled.into());
        }
        let context = context.child();
        let _cancel = CancelOnDrop(context.clone());
        context.check()?;
        let admission =
            self.0.queue.clone().try_acquire_owned().map_err(|_| OperationError::Busy)?;
        let exclusive = wait(&context, self.0.running.clone().acquire_many_owned(RUNNING))
            .await?
            .map_err(|error| OperationError::worker_failure("operation", error))?;
        if self.0.closing.load(Ordering::Acquire) {
            return Err(VfsError::Cancelled.into());
        }
        let shared = self.0.clone();
        self.journal(move |journal| {
            let (_exclusive, _admission) = (exclusive, admission);
            context.check()?;
            crate::acknowledge_reviewed(journal, op)?;
            if journal.tail_offset().is_none() && journal.unresolved().next().is_none() {
                shared.paused.store(false, Ordering::Release);
            }
            Ok(())
        })
        .await
    }
}

#[cfg(test)]
mod archive_copy_tests {
    use super::*;
    use hics_fm_backend_local::LocalBackend;
    use hics_fm_core::DirGeneration;
    use hics_fm_vfs::{
        BackendRegistry, CopyMethod, DirStream, ListOptions, SourceIdentity, StatxLike,
        StreamCrcPolicy, StreamCursor, StreamDestination, StreamEvidence, StreamRead, StreamSource,
        StreamSourceRequest, VfsBackend,
    };
    use std::{future::Future, pin::Pin, sync::Arc};

    struct Memory {
        bytes: Arc<[u8]>,
        position: usize,
        evidence: StreamEvidence,
        verified: hics_fm_vfs::VerifiedSourceIdentity,
    }

    impl StreamRead for Memory {
        fn read_next<'a>(
            &'a mut self,
            max_length: u32,
            cx: OpContext,
        ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, VfsError>> + Send + Sync + 'a>> {
            let start = self.position;
            let max = usize::try_from(max_length).unwrap_or(0);
            let end = start.saturating_add(max).min(self.bytes.len());
            let data = self.bytes[start..end].to_vec();
            self.position = end;
            Box::pin(async move {
                cx.check()?;
                Ok(data)
            })
        }

        fn finish<'a>(
            &'a mut self,
            cx: OpContext,
        ) -> Pin<
            Box<
                dyn Future<Output = Result<hics_fm_vfs::VerifiedSourceIdentity, VfsError>>
                    + Send
                    + Sync
                    + 'a,
            >,
        > {
            let evidence = self.evidence.clone();
            let verified = self.verified.clone();
            let complete = self.position == self.bytes.len();
            Box::pin(async move {
                cx.check()?;
                if !complete {
                    return Err(VfsError::InvalidInput("incomplete archive stream".into()));
                }
                if !evidence.publish(verified.clone()) {
                    return Err(VfsError::InvalidInput("evidence already published".into()));
                }
                Ok(verified)
            })
        }
    }

    struct ArchiveSource {
        payload: Arc<[u8]>,
    }

    impl VfsBackend for ArchiveSource {
        fn stat(
            &self,
            _uri: &Uri,
            _follow: Follow,
            _sync: StatSync,
            cx: OpContext,
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<StatxLike, VfsError>> + Send + Sync>,
        > {
            Box::pin(async move {
                cx.check()?;
                Err(VfsError::Unsupported { op: "stat", scheme: "archive" })
            })
        }

        fn list(
            &self,
            _uri: &Uri,
            _options: ListOptions,
            cx: OpContext,
        ) -> Result<DirStream, VfsError> {
            cx.check()?;
            Err(VfsError::Unsupported { op: "list", scheme: "archive" })
        }

        fn open_stream_source(&self, uri: &Uri, cx: OpContext) -> StreamSourceRequest {
            let bytes = Arc::clone(&self.payload);
            let member_uri = uri.as_str().to_owned();
            Box::pin(async move {
                cx.check()?;
                let size = u64::try_from(bytes.len())
                    .map_err(|error| VfsError::InvalidInput(error.to_string()))?;
                let evidence = StreamEvidence::new();
                let verified = hics_fm_vfs::VerifiedSourceIdentity {
                    member_uri: member_uri.clone(),
                    verified_size: size,
                    declared_crc32: None,
                    verified_crc32: None,
                    crc_policy: StreamCrcPolicy::NotDeclared,
                    container_device_major: 1,
                    container_device_minor: 2,
                    container_inode: 3,
                    container_size: 4,
                    container_mtime_sec: 5,
                    container_mtime_nsec: 6,
                    container_ctime_sec: 7,
                    container_ctime_nsec: 8,
                    container_revalidated: true,
                };
                Ok(StreamSource {
                    reader: StreamCursor::new(Memory {
                        bytes: Arc::clone(&bytes),
                        position: 0,
                        evidence: evidence.clone(),
                        verified,
                    }),
                    identity: SourceIdentity::Archive(hics_fm_vfs::ArchiveSourceIdentity {
                        container_device_major: 1,
                        container_device_minor: 2,
                        container_inode: 3,
                        container_size: 4,
                        container_mtime_sec: 5,
                        container_mtime_nsec: 6,
                        container_ctime_sec: 7,
                        container_ctime_nsec: 8,
                        member_uri,
                        member_size: size,
                        member_crc32: None,
                    }),
                    logical_bytes: size,
                    evidence,
                })
            })
        }
    }

    #[tokio::test]
    async fn engine_routes_typed_archive_source_to_local_destination()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let payload = Arc::<[u8]>::from(b"engine archive payload".to_vec());
        let source_uri = Uri::parse("archive:///tmp/container.zip!/member")?;
        let target_path = root.path().join("target");
        let target_uri = Uri::from_absolute_bytes(target_path.as_os_str().as_encoded_bytes())?;
        let mut registry = BackendRegistry::default();
        registry.register(
            "archive",
            "fake-archive",
            0,
            Arc::new(ArchiveSource { payload: Arc::clone(&payload) }),
        )?;
        let engine = OperationEngine::open_with_providers(
            root.path().join("undo.jsonl"),
            Arc::new(LocalBackend),
            Arc::new(registry),
            Some(Arc::new(LocalBackend) as Arc<dyn StreamDestination>),
            Limits::default(),
        )
        .await?;
        let receipt = engine
            .copy_archive_to_local(
                source_uri.clone(),
                target_uri.clone(),
                CopyFileOptions::private_data(),
                OpContext::new(DirGeneration(1)),
            )
            .await?;
        assert_eq!(
            receipt.copied.as_ref().map(|copy| copy.method),
            Some(CopyMethod::ArchiveStream),
            "engine must persist the archive stream transfer method"
        );
        assert_eq!(std::fs::read(&target_path)?, payload.to_vec(), "destination bytes");

        let local_path = root.path().join("local");
        std::fs::write(&local_path, b"local")?;
        let local_source = Uri::from_absolute_bytes(local_path.as_os_str().as_encoded_bytes())?;
        let archive_target = Uri::parse("archive:///tmp/container.zip!/other")?;
        let error = engine
            .copy_archive_to_local(
                local_source,
                archive_target,
                CopyFileOptions::private_data(),
                OpContext::new(DirGeneration(1)),
            )
            .await;
        assert!(
            matches!(
                error,
                Err(OperationError::Backend(VfsError::Unsupported {
                    op: "copy",
                    scheme: "archive"
                }))
            ),
            "local→archive must be a typed refusal, got {error:?}"
        );
        Ok(())
    }
}
