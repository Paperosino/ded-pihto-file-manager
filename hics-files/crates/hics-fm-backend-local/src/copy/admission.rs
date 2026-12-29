//! Keep non-batch and portal preflight independently cancellable.
use super::*;

impl crate::LocalBackend {
    /// Admit at most 64 independent regular files in a bounded read-only probe,
    /// then issue one mutation job with private data defaults, without journal or Undo.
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
            let Ok((parent, target)) = targets::Destination::split(to) else {
                return Ok(Vec::new());
            };
            if parent != directory.local_bytes() {
                return Ok(Vec::new());
            }
            files.push((from.clone(), target));
        }
        if !targets::unique(files.iter().map(|(_, target)| target.name())) {
            return Ok(Vec::new());
        }
        // An eligible destination says nothing about a FAT, NTFS or stalled
        // source later in the window. Decline before publishing any prefix.
        // This advisory probe never replaces the live checks in the worker.
        context.check()?;
        let sources = files.iter().map(|(from, _)| from.clone()).collect();
        if !crate::batch_readable(sources, context.child()).await {
            context.check()?;
            return Ok(Vec::new());
        }
        crate::blocking::run_mutation(context, move |cx| {
            if crate::mounted_read::registered() {
                let paths: Vec<_> =
                    files.iter().flat_map(|(from, to)| [from.clone(), to.uri().clone()]).collect();
                if crate::mounted_read::isolate(&paths)
                    || files.iter().any(|(from, _)| !local_path(from.local_bytes()))
                {
                    return Ok(Vec::new());
                }
            }
            execute::private_window(files, cx, |_| {})
        })
        .await
    }
}

pub(crate) fn copy(
    from: Uri,
    to: Uri,
    options: CopyFileOptions,
    context: OpContext,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<CopyReceipt, VfsError>> + Send + Sync>>
{
    Box::pin(async move {
        let batch = context.portal_sources.is_none()
            && context.batch_directory.as_ref().is_some_and(|(directory, _)| {
                crate::namespace::split_entry(&to)
                    .is_ok_and(|(parent, _)| parent == directory.local_bytes())
            });
        let decision = if batch {
            None
        } else {
            let size = preflight(&from, &to, options, &context).await?;
            Some(crate::space_mode::decide_for(&to, size, &context).await?)
        };
        let pair = [from.clone(), to.clone()];
        let local = crate::blocking::run_mutation(context.child(), move |cx| {
            if isolated(&pair, cx)? {
                return Ok(None);
            }
            let [from, to] = pair;
            copy_inner(&from, &to, options, decision, cx, |_| {}).map(Some)
        })
        .await?;
        if let Some(receipt) = local {
            return Ok(receipt);
        }
        crate::mounted_read::transfer::copy(from, to, options, context).await
    })
}

// A local destination alone cannot authorize an in-process batch. A source
// may be on a different mount or reached through a symlink in a parent.
fn isolated(pair: &[Uri; 2], cx: &OpContext) -> Result<bool, VfsError> {
    if !crate::mounted_read::registered() {
        return Ok(false);
    }
    if crate::mounted_read::isolate(pair) {
        return Ok(true);
    }
    let [from, to] = pair;
    if let Some(grants) = &cx.portal_sources {
        if grants.get(from).is_none_or(crate::mounted_read::remote) {
            return Ok(true);
        }
    } else if !local_path(from.local_bytes()) {
        return Ok(true);
    }
    let (parent, _) = crate::namespace::split_entry(to)?;
    Ok(!local_path(parent))
}

fn local_path(path: &[u8]) -> bool {
    crate::namespace::local_entry(path, libc::O_PATH | libc::O_NOFOLLOW)
        .is_ok_and(|f| f.is_some_and(|f| !crate::mounted_read::remote(&f)))
}

async fn preflight(
    from: &Uri,
    to: &Uri,
    options: CopyFileOptions,
    context: &OpContext,
) -> Result<u64, VfsError> {
    // Check the expected directory before any capacity query. Both lookups
    // use the same isolated stat route as ordinary mounted metadata.
    if let Some(expected) = options.expected_target_parent {
        let (parent, _) = crate::namespace::split_entry(to)?;
        let changed = || VfsError::DestinationChanged { uri: to.clone() };
        let parent = Uri::from_absolute_bytes(parent).map_err(|_| changed())?;
        let actual =
            crate::metadata::stat(parent, Follow::NoFollow, StatSync::Refresh, context.child())
                .await
                .map_err(|e| match e {
                    VfsError::Cancelled | VfsError::Timeout => e,
                    _ => changed(),
                })?;
        if actual.local_identity != Some(expected) {
            return Err(changed());
        }
    }
    if let Some(grants) = &context.portal_sources {
        let file = grants
            .get(from)
            .ok_or_else(|| VfsError::SourceChanged { uri: from.clone() })?
            .try_clone()
            .map_err(|e| VfsError::from_io(e, from))?;
        let probe = from.clone();
        let size = crate::blocking::run_read(context.child(), move |_| {
            if crate::mounted_read::isolate(std::slice::from_ref(&probe))
                || crate::mounted_read::remote(&file)
            {
                return Ok(Err(file));
            }
            file.metadata().map(|m| Ok(m.len())).map_err(|e| VfsError::from_io(e, &probe))
        })
        .await?;
        return match size {
            Ok(n) => Ok(n),
            Err(file) => {
                crate::mounted_read::activation::grant_size(file, from, context.child()).await
            },
        };
    }
    crate::metadata::stat(from.clone(), Follow::NoFollow, StatSync::Refresh, context.child())
        .await?
        .size
        .ok_or_else(|| VfsError::SourceChanged { uri: from.clone() })
}
