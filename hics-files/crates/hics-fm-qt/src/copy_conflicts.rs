//! Advisory preflight only. The engine still enforces no-replace at publication.
use super::*;
use std::collections::HashSet;

impl qobject::CopyJob {
    pub fn inspect_conflicts(mut self: Pin<&mut Self>, sources: &QString, target: &QString) {
        self.rust().probe.cancel();
        let token = CancellationToken::new();
        self.as_mut().rust_mut().probe = token.clone();
        self.as_mut().set_conflict_rows(QString::default());
        let Some(runtime) = crate::RUNTIME.get() else { return };
        let sources = sources.to_string();
        let target = target.to_string();
        if sources.is_empty() || target.is_empty() {
            return;
        }
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let mut ctx = OpContext::new(DirGeneration(0));
            ctx.cancellation = token.clone();
            ctx.deadline = Some(Instant::now() + std::time::Duration::from_secs(10));
            let rows = conflicts(&sources, &target, &ctx).await;
            let _ = qt.queue(move |mut model| {
                crate::require_gui_thread();
                if !token.is_cancelled() {
                    model.as_mut().set_conflict_rows(QString::from(
                        &rows.map_or_else(|| "null".into(), |v| json!(v).to_string()),
                    ));
                }
            });
        });
    }
}

async fn conflicts(sources: &str, target: &str, context: &OpContext) -> Option<Vec<usize>> {
    context.check().ok()?;
    let (sources, dir) = parse_request(sources, target).ok()?;
    let mut seen = HashSet::new();
    let mut conflicts = Vec::new();
    for (i, source) in sources.iter().enumerate() {
        context.check().ok()?;
        let leaf = source.uri.local_bytes().rsplit(|b| *b == b'/').next()?;
        if !seen.insert(leaf) {
            conflicts.push(i);
            continue;
        }
        let mut bytes = dir.local_bytes().to_vec();
        if !bytes.ends_with(b"/") {
            bytes.push(b'/');
        }
        bytes.extend_from_slice(leaf);
        let uri = Uri::from_absolute_bytes(&bytes).ok()?;
        match LocalBackend.stat(&uri, Follow::NoFollow, StatSync::Cached, context.child()).await {
            Ok(_) => conflicts.push(i),
            Err(VfsError::NotFound { .. }) => {},
            Err(_) => return None,
        }
    }
    Some(conflicts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    #[tokio::test]
    async fn duplicate_raw_names_and_dangling_link_are_conflicts()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        symlink("missing", dir.path().join("occupied"))?;
        let mut inputs = Vec::new();
        for name in [b"/a/occupied".as_slice(), b"/b/raw-\xff", b"/c/raw-\xff", b"/d/raw-\xfe"] {
            inputs.push(Source { uri: Uri::from_absolute_bytes(name)?, expected: None });
        }
        let json = copy_sources::encode(&inputs)?;
        let ctx = OpContext::new(DirGeneration(0));
        let dest = dir.path().to_string_lossy();
        assert_eq!(
            conflicts(&json, &dest, &ctx).await,
            Some(vec![0, 2]),
            "dangling symlink and repeated basename only"
        );
        ctx.cancellation.cancel();
        assert_eq!(
            conflicts(&json, &dest, &ctx).await,
            None,
            "cancellation must not imply no conflicts"
        );
        Ok(())
    }
}
