//! Keep non-batch and portal preflight independently cancellable.
use super::*;

impl crate::LocalBackend {
    /// Admit at most 64 independent regular files in a bounded read-only probe,
    /// then issue one mutation job with private data defaults, without journal or Undo.
    /// Each extra lane needs a spare blocking permit. A third lane requires a reflink.
    /// Publication is sequential and all lanes finish before the job returns.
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
                    || files.iter().any(|(from, _)| local_pin(from.local_bytes(), None).is_none())
                {
                    return Ok(Vec::new());
                }
            }
            execute::ordered_window(files, cx, |_, _| {})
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
            local_copy(&pair, options, decision, batch, cx)
        })
        .await?;
        if let Some(receipt) = local {
            return Ok(receipt);
        }
        crate::mounted_read::transfer::copy(from, to, options, context).await
    })
}

pub(super) fn local_copy(
    pair: &[Uri; 2],
    options: CopyFileOptions,
    decision: Option<hics_fm_core::ModeDecision>,
    batch: bool,
    cx: &OpContext,
) -> Result<Option<CopyReceipt>, VfsError> {
    let [from, to] = pair;
    match route(pair, cx)? {
        Route::Isolate => Ok(None),
        Route::Pinned(pin) if batch && options.expected_source.is_some() => {
            execute::copy_admitted(from, to, options, cx, pin).map(Some)
        },
        Route::Local | Route::Pinned(_) => {
            copy_inner(from, to, options, decision, cx, |_| {}).map(Some)
        },
    }
}

// A local destination alone cannot authorize an in-process batch. A source
// may be on a different mount or reached through a symlink in a parent.
pub(super) enum Route {
    Isolate,
    Local,
    Pinned(File),
}

pub(super) fn route(pair: &[Uri; 2], cx: &OpContext) -> Result<Route, VfsError> {
    route_at(pair, cx, None)
}

pub(super) fn route_at(
    pair: &[Uri; 2],
    cx: &OpContext,
    root: Option<&crate::namespace::LocalRoot>,
) -> Result<Route, VfsError> {
    if !crate::mounted_read::registered() {
        return Ok(Route::Local);
    }
    if crate::mounted_read::isolate(pair) {
        return Ok(Route::Isolate);
    }
    let [from, to] = pair;
    let source = if let Some(grants) = &cx.portal_sources {
        if grants.get(from).is_none_or(crate::mounted_read::remote) {
            return Ok(Route::Isolate);
        }
        Route::Local
    } else {
        let Some(pin) = local_pin(from.local_bytes(), root) else { return Ok(Route::Isolate) };
        Route::Pinned(pin)
    };
    let (parent, _) = crate::namespace::split_entry(to)?;
    Ok(if local_pin(parent, root).is_some() { source } else { Route::Isolate })
}

fn local_pin(path: &[u8], root: Option<&crate::namespace::LocalRoot>) -> Option<File> {
    crate::namespace::local_entry_at(path, libc::O_PATH | libc::O_NOFOLLOW, root)
        .ok()?
        .filter(|file| !crate::mounted_read::remote(file))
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
