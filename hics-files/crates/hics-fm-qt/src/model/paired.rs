//! Window-scoped, opt-in navigation. Only an explicit confirmation consumes a proposal.
use super::*;
use hics_fm_vfs::{Follow, LocalIdentity};

#[derive(Clone)]
struct Route {
    peer: Uri,
    parts: Vec<EntryName>,
}

pub(super) struct Proposal {
    route: Route,
    target: Uri,
    parent: LocalIdentity,
}

enum Outcome {
    Ready(Uri),
    Missing(Proposal),
    Unavailable,
}

fn route(root: &str, location: &str, peer: &str) -> Option<Route> {
    let root = canonical_location_uri(root).ok()?;
    let location = canonical_location_uri(location).ok()?;
    let peer = canonical_location_uri(peer).ok()?;
    local_uri_bytes(&peer).ok()?;
    let relative =
        location.to_local_path().ok()?.strip_prefix(root.to_local_path().ok()?).ok()?.to_owned();
    let parts = relative
        .iter()
        .map(|name| EntryName::new(name.as_bytes().to_vec()))
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    Some(Route { peer, parts })
}

async fn directory(uri: &Uri, cx: &OpContext) -> Result<Option<LocalIdentity>, ()> {
    match LocalBackend.stat(uri, Follow::NoFollow, StatSync::Refresh, cx.child()).await {
        Ok(info) if info.kind == EntryKind::Directory => info.local_identity.map(Some).ok_or(()),
        Err(VfsError::NotFound { .. }) => Ok(None),
        _ => Err(()),
    }
}

async fn inspect(route: Route, cx: &OpContext) -> Result<Outcome, ()> {
    let mut at = route.peer.clone();
    let mut parent = directory(&at, cx).await?.ok_or(())?;
    for name in &route.parts {
        cx.check().map_err(|_| ())?;
        at = at.join(name.as_bytes()).map_err(|_| ())?;
        match directory(&at, cx).await? {
            Some(id) => parent = id,
            None if !name.contains_bidi_controls() => {
                return Ok(Outcome::Missing(Proposal { route, target: at, parent }));
            },
            None => return Err(()),
        }
    }
    Ok(Outcome::Ready(at))
}

async fn resolve(route: Route, approved: Option<Proposal>, cx: OpContext) -> Result<Outcome, ()> {
    let result = inspect(route.clone(), &cx).await?;
    let Some(approved) = approved else { return Ok(result) };
    let Outcome::Missing(current) = result else { return Ok(result) };
    if current.target != approved.target || !approved.parent.matches_observation(current.parent) {
        return Err(());
    }
    let engine = crate::operations::engine().await.map_err(|_| ())?;
    cx.check().map_err(|_| ())?;
    engine
        .execute(
            hics_fm_ops::Mutation::MkdirChecked {
                target: current.target,
                mode: 0o777,
                expected_parent: current.parent,
            },
            cx.child(),
        )
        .await
        .map_err(|_| ())?;
    inspect(route, &cx).await
}

impl qobject::FolderModel {
    pub fn check_paired_folder(
        mut self: Pin<&mut Self>,
        root: &QString,
        location: &QString,
        peer: &QString,
    ) {
        self.as_mut().rust_mut().paired_probe = None;
        self.as_mut().rust_mut().paired_missing = None;
        if root.is_empty() {
            return;
        }
        let Some(route) = route(&root.to_string(), &location.to_string(), &peer.to_string()) else {
            self.paired_result(&QString::from("outside"), &QString::default());
            return;
        };
        self.launch_pair(route, None);
    }

    pub fn create_paired_folder(mut self: Pin<&mut Self>) {
        if let Some(proposal) = self.as_mut().rust_mut().paired_missing.take() {
            self.launch_pair(proposal.route.clone(), Some(proposal));
        }
    }

    fn launch_pair(mut self: Pin<&mut Self>, route: Route, approved: Option<Proposal>) {
        let Some(runtime) = crate::runtime_handle() else {
            self.paired_result(&QString::from("error"), &QString::default());
            return;
        };
        let mut cx = OpContext::new(DirGeneration(self.rust().generation));
        cx.deadline = Some(std::time::Instant::now() + std::time::Duration::from_secs(30));
        let token = cx.cancellation.clone();
        self.as_mut().rust_mut().paired_probe = Some(token.clone().drop_guard());
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let result =
                crate::worker::recover_worker("paired_folder", resolve(route, approved, cx))
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .unwrap_or(Outcome::Unavailable);
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if token.is_cancelled() {
                    return;
                }
                let (state, uri) = match result {
                    Outcome::Ready(uri) => ("ready", QString::from(uri.as_str())),
                    Outcome::Missing(proposal) => {
                        let path = QString::from(location_text(&proposal.target));
                        model.as_mut().rust_mut().paired_missing = Some(proposal);
                        ("missing", path)
                    },
                    Outcome::Unavailable => ("error", QString::default()),
                };
                model.paired_result(&QString::from(state), &uri);
            }));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    type ResultTest = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn component_boundaries_and_raw_names() -> ResultTest {
        let route_ok = route("/a", "file:///a/sub/%FF%25", "/b").ok_or("no route")?;
        assert_eq!(route_ok.parts[1].as_bytes(), b"\xff%", "raw component preserved");
        for bad in ["/ab/branch", "file:///a/../outside", "search://test"] {
            assert!(route("/a", bad, "/b").is_none(), "unexpected route for {bad}");
        }
        Ok(())
    }

    #[tokio::test]
    async fn proposal_is_read_only_and_parent_exchange_blocks_creation() -> ResultTest {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().to_str().ok_or("root")?;
        let path = tmp.path().join("child");
        std::fs::create_dir(&path)?;
        let request = route("/a", "/a/child/one/two", root).ok_or("no route")?;
        let cx = OpContext::new(DirGeneration(0));
        let Outcome::Missing(proposal) =
            inspect(request.clone(), &cx).await.map_err(|_| "inspect")?
        else {
            return Err("missing expected".into());
        };
        assert_eq!(proposal.target.to_local_path()?, path.join("one"), "only first missing child");
        assert!(!path.join("one").exists(), "no background creation");
        std::fs::rename(&path, tmp.path().join("old"))?;
        std::fs::create_dir(&path)?;
        assert!(
            resolve(request.clone(), Some(proposal), cx.child()).await.is_err(),
            "changed parent must reject"
        );
        assert!(!path.join("one").exists(), "replacement remains untouched");
        std::os::unix::fs::symlink(tmp.path().join("old"), path.join("one"))?;
        assert!(inspect(request, &cx).await.is_err(), "link is not a missing directory");
        Ok(())
    }
}
