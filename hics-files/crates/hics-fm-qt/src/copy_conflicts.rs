//! Advisory conflict list and observations for explicit, checked conflict decisions.
use super::*;
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Resolution {
    Replace,
    Merge,
}

#[derive(PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SingleDecision {
    pub(super) action: Resolution,
    pub(super) indices: std::collections::BTreeSet<usize>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Groups {
    replace: Vec<usize>,
    merge: Vec<usize>,
    both: Vec<usize>,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Wire {
    Single(SingleDecision),
    Groups(Groups),
}

#[derive(PartialEq, Eq)]
pub(super) struct Decision {
    actions: BTreeMap<usize, Resolution>,
    both: std::collections::BTreeSet<usize>,
}
impl Decision {
    pub(super) fn replaces(&self) -> bool {
        self.actions.values().any(|a| *a == Resolution::Replace)
    }
    fn decode(encoded: &str) -> Option<Self> {
        let mut actions = BTreeMap::new();
        let mut both = std::collections::BTreeSet::new();
        match serde_json::from_str(encoded).ok()? {
            Wire::Single(single) => {
                for i in single.indices {
                    actions.insert(i, single.action);
                }
            },
            Wire::Groups(groups) => {
                for (indices, action) in
                    [(groups.replace, Resolution::Replace), (groups.merge, Resolution::Merge)]
                {
                    for i in indices {
                        if actions.insert(i, action).is_some() {
                            return None;
                        }
                    }
                }
                for i in groups.both {
                    if actions.contains_key(&i) || !both.insert(i) {
                        return None;
                    }
                }
            },
        }
        if actions.is_empty() && both.is_empty() || actions.keys().chain(&both).any(|i| *i >= 10000)
        {
            return None;
        }
        Some(Self { actions, both })
    }
}

#[derive(PartialEq, Eq)]
pub(super) struct ConflictPolicy {
    pub(super) decision: Option<Decision>,
    pub(super) keep_both: bool,
    pub(super) exceptions: std::collections::BTreeSet<usize>,
}
impl ConflictPolicy {
    pub(super) fn decode(keep_both: bool, encoded: &str) -> Option<Self> {
        if encoded.len() > 65536 {
            return None;
        }
        if encoded.trim_start().starts_with('{') {
            let decision = Decision::decode(encoded)?;
            if keep_both {
                return None;
            }
            return Some(Self {
                exceptions: decision.both.clone(),
                decision: Some(decision),
                keep_both,
            });
        }
        let exceptions: std::collections::BTreeSet<usize> = if encoded.is_empty() {
            Default::default()
        } else {
            serde_json::from_str(encoded).ok()?
        };
        if exceptions.last().is_some_and(|index| *index >= 10000) {
            return None;
        }
        Some(Self { keep_both, exceptions, decision: None })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Observation {
    pub(super) identity: hics_fm_vfs::LocalIdentity,
    pub(super) kind: EntryKind,
    size: Option<u64>,
    modified: Option<hics_fm_vfs::Timestamp>,
    changed: Option<hics_fm_vfs::Timestamp>,
}
impl Observation {
    pub(super) fn capture(info: &hics_fm_vfs::StatxLike) -> Option<Self> {
        Some(Self {
            identity: info.local_identity?,
            kind: info.kind,
            size: info.size,
            modified: info.mtime,
            changed: info.ctime,
        })
    }
}

#[derive(Clone)]
pub(super) struct Scan {
    pub(super) folder: Option<(Uri, hics_fm_vfs::LocalIdentity)>,
    sources: String,
    target: String,
    observed: BTreeMap<usize, Observation>,
}
impl Scan {
    pub(super) fn resolve(
        &self,
        sources: &str,
        target: &str,
        decision: &Decision,
    ) -> Option<BTreeMap<usize, (Resolution, Observation)>> {
        if self.sources != sources || self.target != target {
            return None;
        }
        if decision.both.iter().any(|i| !self.observed.contains_key(i)) {
            return None;
        }
        decision
            .actions
            .iter()
            .map(|(&index, &action)| Some((index, (action, *self.observed.get(&index)?))))
            .collect()
    }
}

async fn folder_guard(
    sources: &str,
    target: &str,
    ctx: &OpContext,
) -> Option<(Uri, hics_fm_vfs::LocalIdentity)> {
    let (_, dir) = parse_request_for_copy(sources, target, true).ok()?;
    let info =
        LocalBackend.stat(&dir, Follow::NoFollow, StatSync::Refresh, ctx.child()).await.ok()?;
    (info.kind == EntryKind::Directory).then_some((dir, info.local_identity?))
}

impl Scan {
    fn same_folder(&self, other: &Self) -> bool {
        matches!((&self.folder,&other.folder),(Some((_,left)),Some((_,right))) if left.matches_observation(*right))
    }
    async fn revalidate(&mut self, saved: &Self, ctx: &OpContext) {
        if !self.same_folder(saved) || self.sources != saved.sources {
            return;
        }
        let Ok((items, _)) = parse_request_for_copy(&self.sources, &self.target, true) else {
            self.observed.clear();
            return;
        };
        for index in saved.observed.keys() {
            if !self.observed.contains_key(index) {
                continue;
            }
            let Some(source) = items.get(*index) else {
                self.observed.remove(index);
                continue;
            };
            let live = LocalBackend
                .stat(&source.uri, Follow::NoFollow, StatSync::Refresh, ctx.child())
                .await
                .ok()
                .and_then(|s| s.local_identity);
            if !matches!((source.expected,live),(Some(expected),Some(actual)) if expected.matches_observation(actual))
            {
                self.observed.remove(index);
            }
        }
    }
}

impl qobject::CopyJob {
    pub fn remember_conflicts(mut self: Pin<&mut Self>, indices: &QString) {
        let saved = ConflictPolicy::decode(false, &indices.to_string()).and_then(|policy| {
            if policy.exceptions.is_empty() {
                return None;
            }
            let scan = self.rust().observed_conflicts.as_ref()?;
            let mut selected = scan.as_ref().clone();
            selected.observed.retain(|i, _| policy.exceptions.contains(i));
            Some(Arc::new(selected))
        });
        self.as_mut().rust_mut().remembered_conflicts = saved;
    }
    pub fn same_conflict_folder(&self) -> bool {
        let state = self.rust();
        matches!((&state.remembered_conflicts,&state.observed_conflicts),(Some(saved),Some(now)) if saved.same_folder(now))
    }
    pub fn same_conflict(&self, index: i32) -> bool {
        let state = self.rust();
        let (Ok(i), Some(saved), Some(now)) =
            (usize::try_from(index), &state.remembered_conflicts, &state.observed_conflicts)
        else {
            return false;
        };
        saved.observed.get(&i).is_some_and(|before| now.observed.get(&i) == Some(before))
    }

    pub fn inspect_conflicts(
        mut self: Pin<&mut Self>,
        sources: &QString,
        target: &QString,
        check_links: bool,
    ) {
        self.rust().probe.cancel();
        self.as_mut().rust_mut().observed_conflicts = None;
        self.as_mut().rust_mut().link_request = None;
        self.as_mut().set_hardlink_ready(false);
        self.as_mut().set_hardlink_scanned(QString::default());
        let token = CancellationToken::new();
        self.as_mut().rust_mut().probe = token.clone();
        self.as_mut().review_conflicts(false);
        self.as_mut().set_conflict_rows(QString::default());
        let Some(runtime) = crate::runtime_handle() else { return };
        let sources = sources.to_string();
        let target = target.to_string();
        if sources.is_empty() || target.is_empty() {
            return;
        }
        let saved = self.rust().remembered_conflicts.clone();
        let qt_rows = self.qt_thread();
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let mut ctx = OpContext::new(DirGeneration(0));
            ctx.cancellation = token.clone();
            ctx.deadline = Some(Instant::now() + std::time::Duration::from_secs(10));
            let (rows, snapshot) = crate::worker::recover_worker("copy.conflicts", async {
                let folder = folder_guard(&sources, &target, &ctx).await;
                let mut observed = BTreeMap::new();
                let rows = scan(&sources, &target, &ctx, Some(&mut observed)).await;
                let mut snapshot =
                    Scan { folder, sources: sources.clone(), target: target.clone(), observed };
                if let Some(saved) = saved.as_ref() {
                    snapshot.revalidate(saved, &ctx).await;
                }
                let valid = rows.is_some().then(|| Arc::new(snapshot));
                (rows, valid)
            })
            .await
            .unwrap_or_default();
            let rows_token = token.clone();
            crate::delivery(qt_rows.queue(move |mut model| {
                crate::require_gui_thread();
                if !rows_token.is_cancelled() {
                    model.as_mut().rust_mut().observed_conflicts = snapshot;
                    model.as_mut().set_conflict_rows(QString::from(
                        &rows.map_or_else(|| "null".into(), |v| json!(v).to_string()),
                    ));
                }
            }));
            if !check_links || token.is_cancelled() {
                return;
            }
            let eligible = crate::worker::recover_worker(
                "copy.hardlink",
                hardlink_destination(&sources, &target, &ctx),
            )
            .await
            .unwrap_or_default();
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if !token.is_cancelled() && !*model.busy() {
                    let scanned = QString::from(&target);
                    if let Some((dir, id)) = eligible {
                        model.as_mut().rust_mut().link_request = Some((sources, target, dir, id));
                        model.as_mut().set_hardlink_ready(true);
                    }
                    model.as_mut().set_hardlink_scanned(scanned);
                }
            }));
        });
    }
}

impl qobject::CopyJob {
    pub fn review_conflicts(mut self: Pin<&mut Self>, enabled: bool) {
        self.rust().table_probe.cancel();
        self.as_mut().set_conflict_table(QString::default());
        if !enabled {
            return;
        }
        let (Some(scan), Some(runtime)) =
            (self.rust().observed_conflicts.clone(), crate::runtime_handle())
        else {
            self.as_mut().set_conflict_table(QString::from("null"));
            return;
        };
        let rows = self.conflict_rows().to_string();
        let token = CancellationToken::new();
        self.as_mut().rust_mut().table_probe = token.clone();
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let mut context = OpContext::new(DirGeneration(0));
            context.cancellation = token.clone();
            context.deadline = Some(Instant::now() + std::time::Duration::from_secs(60));
            let table =
                crate::worker::recover_worker("copy.review", review(&scan, &rows, &context))
                    .await
                    .unwrap_or_default()
                    .unwrap_or_else(|| "null".to_owned());
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if !token.is_cancelled()
                    && model
                        .rust()
                        .observed_conflicts
                        .as_ref()
                        .is_some_and(|s| Arc::ptr_eq(s, &scan))
                {
                    model.as_mut().set_conflict_table(QString::from(&table));
                }
            }));
        });
    }
    pub fn compare_conflict(
        mut self: Pin<&mut Self>,
        sources: &QString,
        target: &QString,
        index: i32,
    ) {
        self.rust().detail_probe.cancel();
        let token = CancellationToken::new();
        self.as_mut().rust_mut().detail_probe = token.clone();
        self.as_mut().set_conflict_detail(QString::default());
        let (Ok(index), Some(runtime)) = (usize::try_from(index), crate::runtime_handle()) else {
            return;
        };
        let qt = self.qt_thread();
        let sources = sources.to_string();
        let target = target.to_string();
        runtime.spawn(async move {
            let mut context = OpContext::new(DirGeneration(0));
            context.cancellation = token.clone();
            context.deadline = Some(Instant::now() + std::time::Duration::from_secs(5));
            let result = crate::worker::recover_worker(
                "copy.comparison",
                comparison(&sources, &target, index, &context),
            )
            .await
            .unwrap_or_default();
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if !token.is_cancelled() {
                    model.as_mut().set_conflict_detail(QString::from(&json!(result).to_string()));
                }
            }));
        });
    }
}

pub(crate) async fn conflicts(
    sources: &str,
    target: &str,
    context: &OpContext,
) -> Option<Vec<usize>> {
    scan(sources, target, context, None).await
}

async fn scan(
    sources: &str,
    target: &str,
    context: &OpContext,
    mut observed: Option<&mut BTreeMap<usize, Observation>>,
) -> Option<Vec<usize>> {
    context.check().ok()?;
    let (sources, dir) = parse_request_for_copy(sources, target, true).ok()?;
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
            Ok(info) => {
                if let (Some(map), Some(identity)) =
                    (observed.as_deref_mut(), Observation::capture(&info))
                {
                    map.insert(i, identity);
                }
                conflicts.push(i);
            },
            Err(VfsError::NotFound { .. }) => {},
            Err(_) => return None,
        }
    }
    context.check().ok()?;
    Some(conflicts)
}

async fn facts(uri: &Uri, ctx: &OpContext) -> Option<Value> {
    ctx.check().ok()?;
    let info =
        LocalBackend.stat(uri, Follow::NoFollow, StatSync::Refresh, ctx.child()).await.ok()?;
    let kind = match info.kind {
        EntryKind::File => "file",
        EntryKind::Directory => "folder",
        EntryKind::Symlink => "link",
        _ => "other",
    };
    Some(json!({"uri":uri.as_str(),"kind":kind,"size":info.size.map(|n|n.to_string()),
        "seconds":info.mtime.map(|t|t.sec.to_string()),"nanos":info.mtime.map(|t|t.nsec)}))
}

async fn local_pair(items: &[Source], dir: &Uri, ctx: &OpContext) -> Option<()> {
    ctx.check().ok()?;
    let mounts = hics_fm_vfs::mounts::MountPlan::load().await;
    ctx.check().ok()?;
    if mounts.lookup(dir).is_some() {
        return None;
    }
    for item in items {
        ctx.check().ok()?;
        if mounts.lookup(&item.uri).is_some() {
            return None;
        }
    }
    Some(())
}

async fn comparison(sources: &str, target: &str, index: usize, ctx: &OpContext) -> Option<Value> {
    ctx.check().ok()?;
    let (items, dir) = parse_request(sources, target).ok()?;
    local_pair(&items, &dir, ctx).await?;
    pair_facts(&items, &dir, index, ctx).await
}

async fn review(scan: &Scan, rows: &str, ctx: &OpContext) -> Option<String> {
    let indices: Vec<usize> = serde_json::from_str(rows).ok()?;
    let (items, dir) = parse_request(&scan.sources, &scan.target).ok()?;
    local_pair(&items, &dir, ctx).await?;
    let mut list = Vec::new();
    for index in indices {
        ctx.check().ok()?;
        let source = &items.get(index)?.uri;
        let leaf = source.local_bytes().rsplit(|b| *b == b'/').next()?;
        let name = EntryName::new(leaf.to_vec()).ok()?;
        let pair = pair_facts(&items, &dir, index, ctx).await;
        let left = pair
            .as_ref()
            .and_then(|v| v.get("left"))
            .and_then(|v| v.get("kind"))
            .and_then(Value::as_str);
        let right = pair
            .as_ref()
            .and_then(|v| v.get("right"))
            .and_then(|v| v.get("kind"))
            .and_then(Value::as_str);
        let known = scan.observed.contains_key(&index) && pair.is_some();
        let kind = if known && left == right { left.unwrap_or("other") } else { "other" };
        let candidate = pair.as_ref().and_then(|v| v.get("candidate")).and_then(Value::as_str);
        list.push(json!({"index":index,"source":source.as_str(),"name":name.edit_text(),"kind":kind,"candidate":candidate,"known":known}));
    }
    ctx.check().ok()?;
    Some(json!(list).to_string())
}

async fn pair_facts(items: &[Source], dir: &Uri, index: usize, ctx: &OpContext) -> Option<Value> {
    let source = &items.get(index)?.uri;
    let leaf = source.local_bytes().rsplit(|b| *b == b'/').next()?;
    let name = EntryName::new(leaf.to_vec()).ok()?;
    let child = |leaf: &[u8]| {
        let mut bytes = dir.local_bytes().to_vec();
        if !bytes.ends_with(b"/") {
            bytes.push(b'/');
        }
        bytes.extend_from_slice(leaf);
        Uri::from_absolute_bytes(&bytes).ok()
    };
    let dest = child(leaf)?;
    let left = facts(source, ctx).await?;
    let right = facts(&dest, ctx).await?;
    // This is a hint only. The copy engine must recheck the selected policy
    // and publish with no-replace even if the user inspected this pair.
    ctx.check().ok()?;
    let mut candidate = None;
    let limit = LocalBackend
        .filesystem_space(dir, ctx.child())
        .await
        .ok()
        .and_then(|s| s.max_name_bytes)
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| *n > 0);
    if let Some(max) = limit {
        for n in 2..=10_000 {
            ctx.check().ok()?;
            let Some(numbered) = name.numbered(n, max) else { break };
            let path = child(numbered.as_bytes())?;
            match LocalBackend.stat(&path, Follow::NoFollow, StatSync::Refresh, ctx.child()).await {
                Ok(_) => continue,
                Err(VfsError::NotFound { .. }) => {
                    candidate = Some(numbered.edit_text().into_owned());
                    break;
                },
                Err(_) => break,
            }
        }
    }
    ctx.check().ok()?;
    Some(json!({"left":left,"right":right,"candidate":candidate}))
}

pub(super) async fn hardlink_destination(
    sources: &str,
    target: &str,
    context: &OpContext,
) -> Option<(Uri, hics_fm_vfs::LocalIdentity)> {
    context.check().ok()?;
    let (items, dir) = parse_request(sources, target).ok()?;
    local_pair(&items, &dir, context).await?;
    if items.is_empty() {
        return None;
    }
    let observed =
        LocalBackend.stat(&dir, Follow::NoFollow, StatSync::Refresh, context.child()).await.ok()?;
    let parent = observed.local_identity?;
    if observed.kind != EntryKind::Directory
        || LocalBackend.filesystem_space(&dir, context.child()).await.ok()?.read_only
    {
        return None;
    }
    for item in items {
        context.check().ok()?;
        let meta = LocalBackend
            .stat(&item.uri, Follow::NoFollow, StatSync::Refresh, context.child())
            .await
            .ok()?;
        let id = meta.local_identity?;
        if meta.kind != EntryKind::File
            || !item.expected?.matches_observation(id)
            || !hics_fm_backend_local::same_link_volume(id, parent)
        {
            return None;
        }
    }
    Some((dir, parent))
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
        assert!(
            hardlink_destination(&json, &dest, &ctx).await.is_none(),
            "cancelled hardlink scan enabled publication"
        );
        assert_eq!(
            conflicts(&json, &dest, &ctx).await,
            None,
            "cancellation must not imply no conflicts"
        );
        Ok(())
    }
    #[tokio::test]
    async fn comparison_previews_without_mutations_and_preserves_links()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("photo.bmp");
        let target = dir.path().join("folder");
        std::fs::create_dir(&target)?;
        std::fs::write(&source, b"abc")?;
        std::fs::write(target.join("photo.bmp"), b"12345")?;
        symlink("missing", target.join("photo (2).bmp"))?;
        let inputs = copy_sources::encode(&[Source {
            uri: Uri::from_absolute_bytes(source.as_os_str().as_encoded_bytes())?,
            expected: None,
        }])?;
        let ctx = OpContext::new(DirGeneration(0));
        let path = target.to_string_lossy();
        let pair = comparison(&inputs, &path, 0, &ctx).await.ok_or("no comparison")?;
        assert_eq!(pair["left"]["size"], "3");
        assert_eq!(pair["right"]["size"], "5");
        assert_eq!(pair["candidate"], "photo (3).bmp");
        for side in ["left", "right"] {
            assert_eq!(pair[side]["kind"], "file");
            assert!(pair[side]["seconds"].is_string(), "missing timestamp for {side}");
        }
        assert_eq!(std::fs::read_dir(&target)?.count(), 2);
        assert_eq!(std::fs::read(target.join("photo.bmp"))?, b"12345");
        std::fs::remove_file(target.join("photo.bmp"))?;
        symlink("missing", target.join("photo.bmp"))?;
        let pair = comparison(&inputs, &path, 0, &ctx).await.ok_or("dangling link")?;
        assert_eq!(pair["right"]["kind"], "link");
        ctx.cancellation.cancel();
        assert_eq!(comparison(&inputs, &path, 0, &ctx).await, None);
        Ok(())
    }
    mod decisions {
        use super::super::*;
        use crate::copy_job::tests::{capture_sources, engine, uri};
        use std::error::Error;

        #[test]
        fn malformed_policy_cannot_enable_keep_both() {
            for invalid in ["[-1]", "[10000]", "[true]", "null", "{}", "[1.2]"] {
                assert!(
                    ConflictPolicy::decode(false, invalid).is_none(),
                    "invalid policy {invalid}"
                );
            }
            assert!(
                ConflictPolicy::decode(false, &" ".repeat(65537)).is_none(),
                "oversized policy accepted"
            );
        }

        #[test]
        fn reject_ambiguous_or_unbounded_conflict_decisions() {
            for raw in [
                r#"{"action":"replace","indices":[]}"#,
                r#"{"action":"merge","indices":[10000]}"#,
                r#"{"replace":[2],"merge":[2],"both":[]}"#,
                r#"{"replace":[0],"merge":[],"both":[0]}"#,
                r#"{"replace":[],"merge":[],"both":[10000]}"#,
                r#"{"replace":[],"merge":[],"both":[1,1]}"#,
                r#"{"action":"remove","indices":[0]}"#,
                r#"{"action":"replace","indices":[0],"all":true}"#,
            ] {
                assert!(
                    ConflictPolicy::decode(false, raw).is_none(),
                    "accepted invalid decision {raw}"
                );
            }
            assert!(
                ConflictPolicy::decode(true, r#"{"action":"replace","indices":[0]}"#).is_none(),
                "Keep both cannot silently authorize exchange"
            );
        }

        #[tokio::test]
        async fn replace_pair_preserves_neighbour_and_rejects_stale_observation()
        -> Result<(), Box<dyn Error>> {
            use std::fs;
            use std::os::unix::fs::MetadataExt;
            let root = tempfile::tempdir()?;
            let dir = root.path().join("destination");
            fs::create_dir(&dir)?;
            let target = uri(&dir)?;
            let ctx = || OpContext::new(DirGeneration(1));
            let engine = engine(root.path()).await?;
            let mut input = Vec::new();
            for name in ["file", "other"] {
                let file = root.path().join(name);
                fs::write(&file, b"new")?;
                fs::write(dir.join(name), b"previous")?;
                input.push(uri(&file)?);
            }
            let previous = fs::metadata(dir.join("file"))?.ino();
            let sources = capture_sources(input.clone()).await;
            let encoded = copy_sources::encode(&sources)?;
            let mut observed = BTreeMap::new();
            let rows = scan(&encoded, target.as_str(), &ctx(), Some(&mut observed)).await;
            assert_eq!(rows, Some(vec![0, 1]), "expected both original collisions");
            let snapshot = Scan {
                folder: folder_guard(&encoded, target.as_str(), &ctx()).await,
                sources: encoded.clone(),
                target: target.to_string(),
                observed,
            };
            let mixed = ConflictPolicy::decode(false, r#"{"replace":[1],"merge":[],"both":[0]}"#)
                .ok_or("mixed")?;
            assert_eq!(
                mixed.exceptions.iter().copied().collect::<Vec<_>>(),
                [0],
                "keep both applies to source zero only"
            );
            let selection = snapshot
                .resolve(
                    &encoded,
                    target.as_str(),
                    mixed.decision.as_ref().ok_or("missing decision")?,
                )
                .ok_or("resolution")?;
            assert_eq!(
                selection.keys().copied().collect::<Vec<_>>(),
                [1],
                "only source one is replaced"
            );
            let extra =
                Decision::decode(r#"{"replace":[1],"merge":[],"both":[2]}"#).ok_or("extra")?;
            assert!(
                snapshot.resolve(&encoded, target.as_str(), &extra).is_none(),
                "unknown row must not inherit keep both"
            );
            let options = |index: usize| -> Result<BatchOptions, Box<dyn Error>> {
                let raw = json!({"action":"replace","indices":[index]}).to_string();
                let decision = ConflictPolicy::decode(false, &raw)
                    .and_then(|policy| policy.decision)
                    .ok_or("decision")?;
                assert!(
                    snapshot.resolve(&encoded, "/elsewhere", &decision).is_none(),
                    "a changed destination reused the decision"
                );
                let resolutions =
                    snapshot.resolve(&encoded, target.as_str(), &decision).ok_or("scan")?;
                Ok(BatchOptions { resolutions, ..BatchOptions::default() })
            };
            let report = run_batch(
                &engine,
                &LocalBackend,
                sources,
                target.clone(),
                ctx(),
                options(0)?,
                &mut |_| {},
            )
            .await;
            assert_eq!(
                (report.copied, report.skipped),
                (1, 1),
                "unexpected pair result {}",
                report.error
            );
            assert!(
                report.created_targets.is_empty(),
                "a replacement cannot be undone by removing its backup"
            );
            assert_eq!(fs::read(dir.join("file"))?, b"new", "selected destination unchanged");
            assert_eq!(
                fs::metadata(dir.join("file (2)"))?.ino(),
                previous,
                "lost pre-existing inode"
            );
            assert_eq!(fs::read(dir.join("other"))?, b"previous", "another collision was replaced");
            fs::write(dir.join("other"), b"modified since inspection")?;
            let report = run_batch(
                &engine,
                &LocalBackend,
                capture_sources(input).await,
                target.clone(),
                ctx(),
                options(1)?,
                &mut |_| {},
            )
            .await;
            assert_eq!(report.phase, 5, "stale observation was not fatal");
            assert_eq!(
                fs::read(dir.join("other"))?,
                b"modified since inspection",
                "stale selection replaced new data"
            );
            assert_eq!(fs::read_dir(&dir)?.count(), 3, "unexpected staging after refusal");
            Ok(())
        }

        #[tokio::test]
        async fn backup_avoids_later_source_and_merge_reports_the_directory()
        -> Result<(), Box<dyn Error>> {
            use std::fs;
            let root = tempfile::tempdir()?;
            let dir = root.path().join("destination");
            fs::create_dir(&dir)?;
            let target = uri(&dir)?;
            let ctx = || OpContext::new(DirGeneration(1));
            let engine = engine(root.path()).await?;
            let file = root.path().join("a.txt");
            let next = root.path().join("a (2).txt");
            fs::write(&file, b"new")?;
            fs::write(&next, b"second")?;
            fs::write(dir.join("a.txt"), b"original")?;
            let folder = root.path().join("folder");
            let preserved = dir.join("folder");
            fs::create_dir(&folder)?;
            fs::create_dir(&preserved)?;
            fs::write(preserved.join("existing"), b"keep")?;
            fs::write(folder.join("x"), b"abc")?;
            fs::write(folder.join("y"), b"defgh")?;
            for (action, input) in [
                (Resolution::Replace, vec![uri(&file)?, uri(&next)?]),
                (Resolution::Merge, vec![uri(&folder)?]),
            ] {
                let sources = capture_sources(input).await;
                let encoded = copy_sources::encode(&sources)?;
                let mut observed = BTreeMap::new();
                assert_eq!(
                    scan(&encoded, target.as_str(), &ctx(), Some(&mut observed)).await,
                    Some(vec![0]),
                );
                let resolutions =
                    BTreeMap::from([(0, (action, observed.remove(&0).ok_or("no observation")?))]);
                let report = run_batch(
                    &engine,
                    &LocalBackend,
                    sources,
                    target.clone(),
                    ctx(),
                    BatchOptions { resolutions, ..BatchOptions::default() },
                    &mut |_| {},
                )
                .await;
                assert_eq!(report.failed, 0, "{}", report.error);
                if action == Resolution::Replace {
                    assert_eq!(report.copied, 2);
                    assert_eq!(fs::read(dir.join("a.txt"))?, b"new");
                    assert_eq!(fs::read(dir.join("a (2).txt"))?, b"second");
                    assert_eq!(fs::read(dir.join("a (3).txt"))?, b"original");
                } else {
                    let row = report.rows.first().ok_or("missing folder row")?;
                    assert_eq!(row["targetUri"], uri(&preserved)?.as_str());
                    assert_eq!(row["logicalBytes"], "8");
                    assert!(row.get("operationId").is_none(), "child id leaked into folder");
                    assert_eq!(report.created_targets.len(), 2);
                    assert_eq!(fs::read(preserved.join("existing"))?, b"keep");
                    assert_eq!(fs::read(preserved.join("x"))?, b"abc");
                    assert_eq!(fs::read(preserved.join("y"))?, b"defgh");
                }
            }
            Ok(())
        }

        #[tokio::test]
        async fn hundred_conflicts_preserve_originals_and_undo_mixed_batch()
        -> Result<(), Box<dyn Error>> {
            let root = tempfile::tempdir()?;
            let target = root.path().join("target");
            std::fs::create_dir(&target)?;
            let mut input = Vec::new();
            for index in 0..=100 {
                let name = format!("entry-{index}.txt");
                let file = root.path().join(&name);
                std::fs::write(&file, format!("source-{index}"))?;
                input.push(uri(&file)?);
                if index != 0 {
                    std::fs::write(target.join(name), format!("existing-{index}"))?;
                }
            }
            let engine = engine(root.path()).await?;
            let ctx = || OpContext::new(DirGeneration(1));
            let sources = capture_sources(input).await;
            let encoded = copy_sources::encode(&sources)?;
            assert_eq!(
                conflicts::conflicts(&encoded, uri(&target)?.as_str(), &ctx()).await,
                Some((1..=100).collect())
            );
            let report = run_batch(
                &engine,
                &LocalBackend,
                sources,
                uri(&target)?,
                ctx(),
                BatchOptions {
                    keep_both: true,
                    exceptions: (1..=100).step_by(2).collect(),
                    ..BatchOptions::default()
                },
                &mut |_| {},
            )
            .await;
            assert_eq!(
                (report.processed, report.copied, report.skipped, report.created_targets.len()),
                (101, 51, 50, 51),
                "{}",
                report.error
            );
            assert_eq!(std::fs::read_dir(&target)?.count(), 151);
            for i in 1..=100 {
                let numbered = target.join(format!("entry-{i} (2).txt"));
                if i % 2 == 0 {
                    assert_eq!(std::fs::read_to_string(numbered)?, format!("source-{i}"));
                } else {
                    assert_eq!(
                        std::fs::symlink_metadata(numbered).err().map(|e| e.kind()),
                        Some(std::io::ErrorKind::NotFound)
                    );
                }
            }
            let entries = report
                .created_targets
                .into_iter()
                .map(|(target, id)| hics_fm_ops::CopyBatchEntry { target, identity: id.into() })
                .collect();
            let op = engine.remember_copy_batch(entries, ctx()).await?;
            engine.undo_copy_batch(op, ctx()).await?;
            assert_eq!(std::fs::read_dir(&target)?.count(), 100);
            for i in 1..=100 {
                let name = format!("entry-{i}.txt");
                assert_eq!(std::fs::read_to_string(target.join(&name))?, format!("existing-{i}"));
                assert_eq!(std::fs::read_to_string(root.path().join(name))?, format!("source-{i}"));
            }
            Ok(())
        }

        #[tokio::test]
        async fn pair_override_numbers_past_newcomer_and_skips_directory()
        -> Result<(), Box<dyn Error>> {
            let root = tempfile::tempdir()?;
            let target = root.path().join("target");
            let a = root.path().join("a.txt");
            let b = root.path().join("b");
            std::fs::create_dir(&target)?;
            std::fs::write(&a, b"first")?;
            std::fs::write(&b, b"second")?;
            std::fs::write(target.join("a.txt"), b"occupied")?;
            std::fs::create_dir(target.join("b"))?;
            std::fs::write(target.join("b/keep"), b"intact")?;
            let sources = capture_sources(vec![uri(&a)?, uri(&b)?]).await;
            let ctx = OpContext::new(DirGeneration(1));
            let conflicts = conflicts::conflicts(
                &copy_sources::encode(&sources)?,
                uri(&target)?.as_str(),
                &ctx,
            )
            .await;
            assert_eq!(conflicts, Some(vec![0, 1]));
            std::fs::write(target.join("a (2).txt"), b"newcomer")?;
            let policy = ConflictPolicy::decode(false, "[0]").ok_or("rejected policy")?;
            let report = run_batch(
                &engine(root.path()).await?,
                &LocalBackend,
                sources,
                uri(&target)?,
                ctx,
                BatchOptions {
                    keep_both: policy.keep_both,
                    exceptions: policy.exceptions,
                    ..BatchOptions::default()
                },
                &mut |_| {},
            )
            .await;
            assert_eq!((report.copied, report.skipped), (1, 1), "{:?}", report.rows);
            assert_eq!(std::fs::read(target.join("a.txt"))?, b"occupied");
            assert_eq!(std::fs::read(target.join("a (2).txt"))?, b"newcomer");
            assert_eq!(std::fs::read(target.join("a (3).txt"))?, b"first");
            assert_eq!(std::fs::read(target.join("b/keep"))?, b"intact");
            Ok(())
        }
    }
}
