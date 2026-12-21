//! Select consecutive independent files only. A decline leaves normal copy
//! policy in charge, including conflicts, hard links and low-space prompts.
use super::*;

pub(super) struct Candidates<'a> {
    pub recent: &'a std::collections::VecDeque<hics_fm_ops::OpId>,
    pub sources: &'a [Source],
    pub first: &'a hics_fm_vfs::StatxLike,
    pub rest: &'a [Result<hics_fm_vfs::StatxLike, VfsError>],
    pub directory: &'a Uri,
    pub mounts: &'a hics_fm_vfs::mounts::MountPlan,
    pub options: CopyFileOptions,
}

impl Candidates<'_> {
    pub(super) async fn submit(
        self,
        engine: &OperationEngine,
        context: OpContext,
    ) -> Result<Vec<Result<hics_fm_ops::Receipt, OperationError>>, OperationError> {
        if self.sources.len() < 2 || context.batch_directory.is_none() {
            return Ok(Vec::new());
        }
        let mut requests = Vec::new();
        let mut ids = std::collections::BTreeSet::new();
        let rows =
            std::iter::once(Some(self.first)).chain(self.rest.iter().map(|m| m.as_ref().ok()));
        for (src, row) in self.sources.iter().zip(rows).take(64) {
            let Some(m) = row else { break };
            let (Some(id), Some(size)) = (m.local_identity, m.size) else { break };
            // Large files need their own live speed, ETA and extent progress.
            if m.kind != EntryKind::File
                || m.nlink != Some(1)
                || size > 1024 * 1024
                || !src.uri.is_local()
                || self.mounts.lookup(&src.uri).is_some()
                || !ids.insert(link_key(id))
            {
                break;
            }
            let Some(name) = src.uri.local_bytes().rsplit(|b| *b == b'/').next() else { break };
            let Ok(target) = self.directory.join(name) else { break };
            let mut options = self.options;
            options.expected_source = Some(id);
            requests.push((src.uri.clone(), target, options, size));
        }
        if requests.len() < 2 {
            return Ok(Vec::new());
        }
        if !hics_fm_backend_local::batch_readable(
            requests.iter().map(|r| r.0.clone()).collect(),
            context.child(),
        )
        .await
        {
            return Ok(Vec::new());
        }
        engine.copy_regular_window(requests, self.recent.iter().copied().collect(), context).await
    }
}
