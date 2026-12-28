//! Keep non-batch and portal preflight independently cancellable.
use super::*;

pub(crate) fn copy(
    from: Uri,
    to: Uri,
    options: CopyFileOptions,
    context: OpContext,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<CopyReceipt, VfsError>> + Send + Sync>>
{
    if context.portal_sources.is_none()
        && context.batch_directory.as_ref().is_some_and(|(directory, _)| {
            crate::namespace::split_entry(&to)
                .is_ok_and(|(parent, _)| parent == directory.local_bytes())
        })
    {
        // Keep size, destination capacity and publication on one worker.
        // Never reuse a previous file's decision or infer direct-copy consent.
        return crate::blocking::run_mutation(context, move |context| {
            copy_inner(&from, &to, options, None, context, |_| {})
        });
    }
    Box::pin(async move {
        // REQ-OPS-944: measure before the blocking worker starts, because choosing the mode
        // is an ordinary await and the worker cannot wait on the filesystem it is about to
        // write to.
        // The size is read before the worker so the decision describes the real data: a zero
        // here would let a large copy pass the check on a full disk.
        let probe = from.clone();
        let grants = context.portal_sources.clone();
        let destination = to.clone();
        let source_size = crate::blocking::run(context.child(), move || {
            // A swapped directory must not be reported as a capacity query failure.
            // copy_inner still verifies the opened directory before any publication.
            if let Some(expected) = options.expected_target_parent {
                let (parent, _) = crate::namespace::split_entry(&destination)?;
                check_directory(parent, expected, &destination)?;
            }
            if let Some(grants) = grants {
                let fd = grants
                    .get(&probe)
                    .ok_or_else(|| VfsError::SourceChanged { uri: probe.clone() })?;
                return fd.metadata().map(|m| m.len()).map_err(|e| VfsError::from_io(e, &probe));
            }
            source_check::source_metadata(&probe)
                .map(|meta| meta.len())
                .map_err(|err| VfsError::from_io(err, &probe))
        })
        .await?;
        let decision = crate::space_mode::decide_for(&to, source_size, &context).await?;
        crate::blocking::run_mutation(context, move |context| {
            copy_inner(&from, &to, options, decision, context, |_| {})
        })
        .await
    })
}

impl crate::LocalBackend {
    /// Copy at most 64 independent regular files with private data defaults in one
    /// blocking job. Low-level VFS operation, without an operation journal or Undo.
    /// The caller must handle the returned prefix, including the first failed item.
    /// An empty prefix declines the entire window before any file is published.
    ///
    /// # Errors
    /// Returns admission, worker or directory errors. A worker failure is not
    /// evidence of an untouched destination. Never retry a window blindly.
    pub async fn copy_private_window(
        &self,
        requests: &[(Uri, Uri)],
        context: OpContext,
    ) -> Result<Vec<Result<CopyReceipt, VfsError>>, VfsError> {
        let Some((directory, _)) = &context.batch_directory else {
            return Ok(Vec::new());
        };
        if !(2..=64).contains(&requests.len())
            || !directory.is_local()
            || context.portal_sources.is_some()
            || context.direct_copy_confirmed
            || context.copy_progress.is_some()
        {
            return Ok(Vec::new());
        }
        // A collision inside the window is known before publication. Leave
        // the entire selection to per-file conflict handling.
        let mut files = Vec::with_capacity(requests.len());
        for (from, to) in requests {
            if !from.is_local() || !to.is_local() || from == to {
                return Ok(Vec::new());
            }
            let Ok((parent, name)) = crate::namespace::split_entry(to) else {
                return Ok(Vec::new());
            };
            if parent != directory.local_bytes() {
                return Ok(Vec::new());
            }
            let name =
                CString::new(name).map_err(|error| VfsError::InvalidInput(error.to_string()))?;
            files.push((from.clone(), to.clone(), name));
        }
        if !targets::unique(files.iter().map(|(_, _, name)| name.as_bytes())) {
            return Ok(Vec::new());
        }
        crate::blocking::run_mutation(context, move |cx| execute::private_window(files, cx, |_| {}))
            .await
    }
}
