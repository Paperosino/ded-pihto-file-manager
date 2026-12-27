//! Recover a private extraction stage by operation ID, never by a supplied pathname.
use super::*;

pub(super) fn stage_leaf(op: OpId) -> String {
    format!(".hics-extract-{:032x}.partial", u128::from(op.0))
}

struct Stage {
    uri: Uri,
    parent: ObjectIdentity,
    directory: ObjectIdentity,
}

fn refused() -> OperationError {
    VfsError::InvalidInput("unverified or completed extraction stage".into()).into()
}

fn lookup(journal: &Journal, op: OpId) -> Option<Stage> {
    let events = journal.events();
    let mut records = events.iter().filter(|e| e.op == op);
    let EventKind::Begin { kind: MutationKind::Mkdir, mkdir: Some(policy), target, .. } =
        &records.next()?.kind
    else {
        return None;
    };
    let EventKind::StepDone { observed: Some(directory), created: Some(created), step: 0, .. } =
        &records.next()?.kind
    else {
        return None;
    };
    if !matches!(records.next()?.kind, EventKind::Commit { .. })
        || records.next().is_some()
        || target != created
        || policy.mode != 0o700
        || !policy.strict_durability
        || directory.birth.is_none()
        || policy.expected_parent.birth.is_none()
    {
        return None;
    }
    let uri = Uri::parse(target).ok()?;
    let leaf = uri.try_local_bytes()?.rsplit(|b| *b == b'/').next()?;
    let nonce = leaf.strip_prefix(b".hics-extract-")?.strip_suffix(b".partial")?;
    if nonce.len() != 32 || !nonce.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    // A published or previously trashed stage cannot be offered again, even if
    // someone moves the original inode back to its old staging name.
    for event in events {
        if let EventKind::Begin { source: Some(source), .. } = &event.kind {
            if source == target && journal.state(event.op) != Some(crate::State::Aborted) {
                return None;
            }
        }
    }
    Some(Stage { uri, parent: policy.expected_parent, directory: *directory })
}

impl OperationEngine {
    /// # Errors: returns an error when the operation fails.
    /// Pick an unpublished destination. stage_extraction creates the 0700 directory,
    /// pins its parent and publishes without overwriting an existing name.
    pub fn temporary_extraction_target() -> StageResult<Uri> {
        use std::os::unix::fs::MetadataExt;
        let base = "/var/tmp";
        let info = std::fs::symlink_metadata(base)?;
        if !info.is_dir()
            || (info.uid() != 0 && info.uid() != rustix::process::geteuid().as_raw())
            || info.mode() & 0o1000 == 0
            || rustix::fs::statfs(base)?.f_type == libc::TMPFS_MAGIC
        {
            return Err("unavailable private extraction storage".into());
        }
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(|_| "random source unavailable")?;
        Ok(Uri::from_absolute_bytes(
            format!("{base}/hics-extract-{:032x}", u128::from_le_bytes(bytes)).as_bytes(),
        )?)
    }

    /// # Errors: returns an error when the operation fails.
    /// Move an interrupted extraction, including the verified partial results,
    /// to the ordinary trash. Never descend or permanently delete members.
    pub async fn undo_extraction(
        &self,
        op: OpId,
        context: OpContext,
    ) -> Result<Receipt, OperationError> {
        context.check()?;
        let stage = self.journal(move |j| lookup(j, op).ok_or_else(refused)).await?;
        let raw = stage.uri.local_bytes();
        let end = raw.iter().rposition(|b| *b == b'/').ok_or_else(refused)?;
        let parent = Uri::from_absolute_bytes(raw.get(..end.max(1)).ok_or_else(refused)?)
            .map_err(|_| refused())?;
        let mut captured = None;
        for (uri, key) in [(&parent, stage.parent), (&stage.uri, stage.directory)] {
            let stat = self
                .0
                .backend
                .stat(uri, Follow::NoFollow, StatSync::Refresh, context.child())
                .await?;
            let actual = stat.local_identity.ok_or_else(refused)?;
            if stat.kind != EntryKind::Directory || ObjectIdentity::from(actual) != key {
                return Err(refused());
            }
            captured = Some(actual);
        }
        self.execute(
            Mutation::Trash { source: stage.uri, expected: captured.ok_or_else(refused)? },
            context,
        )
        .await
    }
}

use hics_fm_vfs::LocalIdentity;
use std::{
    ffi::OsStr,
    fs::File,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
};
/// Failure before publication of a private extraction stage.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum StageError {
    /// Validation or identity mismatch.
    #[error("{0}")]
    Invalid(&'static str),
    /// Local filesystem operation.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// Descriptor-relative system operation.
    #[error(transparent)]
    System(#[from] rustix::io::Errno),
    /// Invalid path.
    #[error(transparent)]
    Uri(#[from] hics_fm_core::UriError),
    /// Backend inspection or cancellation.
    #[error(transparent)]
    Backend(#[from] VfsError),
    /// Journalled creation or publication.
    #[error(transparent)]
    Operation(#[from] OperationError),
    /// Worker exited before returning a result.
    #[error(transparent)]
    Join(#[from] tokio::task::JoinError),
    /// Archive decoder supplied by the caller.
    #[error("extraction writer failed: {0}")]
    Writer(#[source] hics_fm_vfs::WorkerCause),
}
impl From<&'static str> for StageError {
    fn from(reason: &'static str) -> Self {
        Self::Invalid(reason)
    }
}
type StageResult<T> = Result<T, StageError>;
fn pin(uri: &Uri, id: LocalIdentity) -> StageResult<File> {
    use rustix::fs::{Mode, OFlags, major, minor, open};
    let file = File::from(open(
        OsStr::from_bytes(uri.local_bytes()),
        OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::RDONLY | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    let m = file.metadata()?;
    if (major(m.dev()), minor(m.dev()), m.ino()) != (id.device_major, id.device_minor, id.inode) {
        return Err("staging directory changed".into());
    }
    Ok(file)
}

impl OperationEngine {
    /// # Errors: returns an error when the operation fails.
    /// Create and journal a private sibling, run the decoder on a blocking worker
    /// and publish only on success. A failed stage stays available for explicit undo.
    pub async fn stage_extraction(
        &self,
        target: Uri,
        ctx: OpContext,
        begin: impl FnOnce(OpId, &Uri) -> std::io::Result<()> + Send,
        write: impl FnOnce(&File, &OpContext, OpId, &Uri) -> StageResult<()> + Send + 'static,
    ) -> StageResult<Receipt> {
        if !target.is_local() {
            return Err("local destination required".into());
        }
        let (parent, expected_parent) = self.move_parent(&target, &ctx).await?;
        let op = OpId::new().map_err(OperationError::from)?;
        let stage = parent.join(stage_leaf(op).as_bytes())?;
        let mutation =
            Mutation::MkdirChecked { target: stage.clone(), mode: 0o700, expected_parent };
        let receipt = self
            .admitted(ctx.child(), move |engine, context| async move {
                engine.run(mutation, context, MoveMode::Ordinary, None, Some(op)).await
            })
            .await?;
        begin(op, &stage)?;
        let id = receipt.created_directory.ok_or("unconfirmed staging directory")?;
        let staged = stage.clone();
        let child = ctx.child();
        // An abandoned caller must not release the journal flock while decoding.
        let lease = self.clone();
        let root = tokio::task::spawn_blocking(move || -> StageResult<File> {
            let _lease = lease;
            let root = pin(&staged, id)?;
            write(&root, &child, op, &staged)?;
            Ok(root)
        })
        .await??;
        ctx.check()?;
        let current =
            self.0.backend.stat(&stage, Follow::NoFollow, StatSync::Refresh, ctx.child()).await?;
        if !expected_parent.matches_observation(self.move_parent(&target, &ctx).await?.1)
            || !current.local_identity.is_some_and(|v| id.matches_observation(v))
        {
            return Err("publication path changed".into());
        }
        let published = self
            .execute(Mutation::Rename { source: stage, target, expected_source: Some(id) }, ctx)
            .await?;
        drop(root);
        Ok(published)
    }
}

impl OperationEngine {
    pub(super) async fn expired_stage(
        &self,
        op: OpId,
        cutoff: Duration,
        context: &OpContext,
    ) -> Result<bool, OperationError> {
        let Some(stage) = self.journal(move |j| Ok(lookup(j, op))).await? else { return Ok(false) };
        let raw = stage.uri.local_bytes();
        let end = raw.iter().rposition(|b| *b == b'/').ok_or_else(refused)?;
        if raw.get(end + 1..) != Some(stage_leaf(op).as_bytes()) {
            return Ok(false);
        }
        let parent = Uri::from_absolute_bytes(raw.get(..end.max(1)).ok_or_else(refused)?)
            .map_err(|_| refused())?;
        for (uri, key) in [(&parent, stage.parent), (&stage.uri, stage.directory)] {
            let stat = match self
                .0
                .backend
                .stat(uri, Follow::NoFollow, StatSync::Refresh, context.child())
                .await
            {
                Err(VfsError::NotFound { .. }) => return Ok(false),
                result => result?,
            };
            if stat.kind != EntryKind::Directory
                || stat.local_identity.map(ObjectIdentity::from) != Some(key)
            {
                return Ok(false);
            }
            if uri == &stage.uri {
                if stat.uid != Some(rustix::process::geteuid().as_raw())
                    || stat.mode.map(|bits| bits & 0o7777) != Some(0o700)
                {
                    return Ok(false);
                }
                for time in [stat.btime, stat.mtime, stat.ctime] {
                    let Some(t) = time else { return Ok(false) };
                    let Ok(seconds) = u64::try_from(t.sec) else { return Ok(false) };
                    if t.nsec >= 1_000_000_000 || Duration::new(seconds, t.nsec) >= cutoff {
                        return Ok(false);
                    }
                }
            }
        }
        Ok(true)
    }
}
