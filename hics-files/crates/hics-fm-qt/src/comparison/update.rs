//! Left-to-right plans never contain a deletion or a directory replacement.
//! Only the outermost missing directory becomes a recursive CopyJob input.
use super::*;
use crate::copy_sources::{Source, encode};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Version {
    uri: String,
    identity: LocalIdentity,
    size: Option<u64>,
    modified: Option<Timestamp>,
    kind: u8,
}

fn kind(k: EntryKind) -> Option<u8> {
    match k {
        EntryKind::File => Some(1),
        EntryKind::Directory => Some(2),
        EntryKind::Symlink => Some(3),
        _ => None,
    }
}

impl Version {
    fn from(file: &Node) -> Option<Self> {
        Some(Self {
            uri: file.uri.to_string(),
            identity: file.identity?,
            size: file.size,
            modified: file.modified,
            kind: kind(file.kind)?,
        })
    }
    async fn check(&self, cx: &OpContext) -> Result<Uri, VfsError> {
        cx.copy_step().await?;
        let uri = Uri::parse(&self.uri).map_err(|_| invalid("update URI"))?;
        let stat = LocalBackend.stat(&uri, Follow::NoFollow, StatSync::Refresh, cx.child()).await?;
        if !stat.local_identity.is_some_and(|id| self.identity.matches_observation(id))
            || kind(stat.kind) != Some(self.kind)
            || self.modified.is_none()
            || self.modified != stat.mtime
            || self.size != stat.size
        {
            return Err(VfsError::SourceChanged { uri });
        }
        Ok(uri)
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Item {
    source: Version,
    previous: Option<Version>,
    nested: Vec<Version>,
}

#[derive(Default)]
pub(in crate::comparison) struct Update {
    items: Vec<(String, Item)>,
    blocked: bool,
    directories: BTreeMap<String, LocalIdentity>,
    missing: usize,
    candidates: usize,
    bytes: u64,
}

impl Update {
    pub(super) async fn observe(&mut self, root: &Uri, cx: &OpContext) {
        match LocalBackend.stat(root, Follow::NoFollow, StatSync::Refresh, cx.child()).await {
            Ok(info) if info.kind == EntryKind::Directory => {
                if let Some(id) = info.local_identity {
                    self.directories.insert(root.to_string(), id);
                } else {
                    self.block();
                }
            },
            _ => self.block(),
        }
    }
    pub(super) fn directory(&mut self, node: &Node) {
        if let Some(id) = node.identity {
            self.directories.insert(node.uri.to_string(), id);
        }
    }
    pub(super) fn block(&mut self) {
        self.blocked = true;
    }
    pub(super) fn roots(&mut self, a: &Uri, b: &Uri) {
        self.blocked = match (a.to_local_path(), b.to_local_path()) {
            (Ok(l), Ok(r)) => l.starts_with(&r) || r.starts_with(&l),
            _ => true,
        };
    }
    pub(super) fn record(
        &mut self,
        parent: Option<&Uri>,
        outer: Option<usize>,
        left: Option<&Node>,
        right: Option<&Node>,
        state: &str,
    ) -> Option<usize> {
        let file = left?;
        if state == "unknown" {
            self.block();
            return None;
        }
        if let Some(index) = outer {
            let Some(source) = Version::from(file) else {
                self.block();
                return None;
            };
            self.items[index].1.nested.push(source);
            self.count(file);
            return Some(index);
        }
        if file.kind == EntryKind::Directory
            && right.is_some_and(|r| r.kind == EntryKind::Directory)
        {
            return None;
        }
        if !matches!(state, "left" | "size" | "bytes" | "time" | "type") {
            return None;
        }
        if right.is_some() {
            self.candidates += 1;
        }
        if state == "type" || right.is_some() && file.kind != EntryKind::File {
            // A type conflict requires a separate decision outside this non-deleting plan.
            return None;
        }
        let (Some(parent), Some(source)) = (parent, Version::from(file)) else {
            self.block();
            return None;
        };
        let previous = right.and_then(Version::from);
        if right.is_some() && previous.is_none() {
            self.block();
            return None;
        }
        if previous.is_none() {
            self.count(file);
        }
        self.items.push((parent.to_string(), Item { source, previous, nested: Vec::new() }));
        Some(self.items.len() - 1)
    }
    fn count(&mut self, node: &Node) {
        self.missing += 1;
        if node.kind == EntryKind::File {
            if let Some(n) = node.size.and_then(|n| self.bytes.checked_add(n)) {
                self.bytes = n;
            } else {
                self.block();
            }
        }
    }
    pub(in crate::comparison) fn summary(&self, choice: &str) -> Option<serde_json::Value> {
        let ids = self.selection(choice)?;
        let mut bytes = self.bytes;
        for i in &ids {
            bytes = bytes.checked_add(self.items[*i].1.source.size?)?;
        }
        Some(
            serde_json::json!({"missing":self.missing,"bytes":bytes.to_string(),"updates":ids.len(),"excluded":self.candidates.checked_sub(ids.len())?,"blocked":self.blocked}),
        )
    }
    fn selection(&self, choice: &str) -> Option<BTreeSet<usize>> {
        let ids: BTreeSet<usize> = serde_json::from_str(choice).ok()?;
        ids.iter()
            .all(|i| self.items.get(*i).is_some_and(|(_, it)| it.previous.is_some()))
            .then_some(ids)
    }
    pub(in crate::comparison) async fn prepare(
        self,
        choice: String,
        cx: OpContext,
    ) -> Result<String, VfsError> {
        let selected = self.selection(&choice).ok_or_else(|| invalid("update selection"))?;
        if self.blocked || self.summary(&choice).is_none() {
            return Err(invalid("incomplete comparison"));
        }
        let mut groups = BTreeMap::<String, Vec<Item>>::new();
        for (i, (target, item)) in self.items.into_iter().enumerate() {
            if item.previous.is_none() || selected.contains(&i) {
                groups.entry(target).or_default().push(item);
            }
        }
        let mut requests = Vec::new();
        let mut total = 0;
        for (target, items) in groups {
            cx.copy_step().await?;
            let dir = Uri::parse(&target).map_err(|_| invalid("update destination"))?;
            let stat =
                LocalBackend.stat(&dir, Follow::NoFollow, StatSync::Refresh, cx.child()).await?;
            if stat.kind != EntryKind::Directory {
                return Err(invalid("changed destination"));
            }
            let id = stat.local_identity.ok_or_else(|| invalid("missing destination identity"))?;
            if !self
                .directories
                .get(&target)
                .is_some_and(|expected| expected.matches_observation(id))
            {
                return Err(invalid("replaced directory"));
            }
            let frozen = encode(&[Source { uri: dir.clone(), expected: Some(id) }])
                .map_err(|_| invalid("destination snapshot"))?;
            let sources = check_items(&items, &dir, &cx).await?;
            let guard = serde_json::to_string(&items).map_err(|_| invalid("update guard"))?;
            total += guard.len() + sources.len() + frozen.len();
            if total > PATH_BUDGET {
                return Err(invalid("update plan too large"));
            }
            requests.push(serde_json::json!({"target":target,"sources":sources,"frozen":frozen,"guard":guard}));
        }
        if requests.is_empty() {
            return Err(invalid("empty plan"));
        }
        Ok(serde_json::Value::Array(requests).to_string())
    }
}

async fn check_items(items: &[Item], target: &Uri, cx: &OpContext) -> Result<String, VfsError> {
    let mut sources = Vec::new();
    for item in items {
        let uri = item.source.check(cx).await?;
        let name = uri
            .local_bytes()
            .rsplit(|b| *b == b'/')
            .next()
            .ok_or_else(|| invalid("missing name"))?;
        let destination = target.join(name).map_err(|_| invalid("update destination"))?;
        if let Some(old) = &item.previous {
            if old.check(cx).await? != destination {
                return Err(invalid("target mismatch"));
            }
        } else if !matches!(
            LocalBackend.stat(&destination, Follow::NoFollow, StatSync::Refresh, cx.child()).await,
            Err(VfsError::NotFound { .. })
        ) {
            return Err(VfsError::DestinationChanged { uri: destination });
        }
        for descendant in &item.nested {
            descendant.check(cx).await?;
        }
        sources.push(Source { uri, expected: Some(item.source.identity) });
    }
    encode(&sources).map_err(|_| invalid("update source snapshot"))
}

pub(crate) async fn validate(guard: &str, sources: &str, target: &str, cx: &OpContext) -> bool {
    let (Ok(items), Ok(dir)) = (serde_json::from_str::<Vec<Item>>(guard), Uri::parse(target))
    else {
        return false;
    };
    check_items(&items, &dir, cx).await.is_ok_and(|value| value == sources)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::DirGeneration;
    use std::{fs, os::unix::ffi::OsStrExt};

    #[tokio::test]
    async fn update_groups_are_frozen_and_reject_changes_on_both_sides()
    -> Result<(), Box<dyn std::error::Error>> {
        let a = tempfile::tempdir()?;
        let b = tempfile::tempdir()?;
        let left = Uri::from_absolute_bytes(a.path().as_os_str().as_bytes())?;
        let right = Uri::from_absolute_bytes(b.path().as_os_str().as_bytes())?;
        for root in [a.path(), b.path()] {
            fs::create_dir(root.join("shared"))?;
        }
        fs::create_dir(a.path().join("new"))?;
        fs::write(a.path().join("new/child"), b"abc")?;
        fs::write(a.path().join("shared/fresh"), b"new")?;
        fs::write(a.path().join("replace"), b"larger")?;
        fs::write(b.path().join("replace"), b"old")?;
        fs::write(b.path().join("untouched"), b"keep")?;
        let cx = OpContext::new(DirGeneration(1));
        let report = compare(left.clone(), right.clone(), false, cx.child()).await?;
        let summary = report.update.summary("[]").ok_or("summary")?;
        assert_eq!(summary["missing"], 3, "one directory and two files");
        assert_eq!(summary["bytes"], "6", "missing volume");
        let idx =
            report.update.items.iter().position(|(_, it)| it.previous.is_some()).ok_or("update")?;
        let choice = format!("[{idx}]");
        assert_eq!(
            report.update.summary(&choice).ok_or("selection")?["bytes"],
            "12",
            "selected replacement"
        );
        let jobs: Vec<serde_json::Value> =
            serde_json::from_str(&report.update.prepare(choice.clone(), cx.child()).await?)?;
        assert_eq!(jobs.len(), 2, "one request per destination");
        let root = jobs.iter().find(|job| job["target"] == right.as_str()).ok_or("root")?;
        let guard = root["guard"].as_str().ok_or("guard")?;
        let sources = root["sources"].as_str().ok_or("sources")?;
        assert_eq!(crate::copy_sources::decode(sources)?.len(), 2, "no duplicate nested copy");
        assert!(validate(guard, sources, right.as_str(), &cx).await, "initial guard");
        fs::write(a.path().join("new/child"), b"changed")?;
        assert!(!validate(guard, sources, right.as_str(), &cx).await, "stale descendant");
        let report = compare(left.clone(), right.clone(), false, cx.child()).await?;
        fs::write(b.path().join("replace"), b"late change")?;
        assert!(report.update.prepare(choice, cx.child()).await.is_err(), "changed target");
        let report = compare(left.clone(), right.clone(), false, cx.child()).await?;
        fs::write(b.path().join("shared/fresh"), b"unexpected")?;
        assert!(report.update.prepare("[]".into(), cx.child()).await.is_err(), "new conflict");
        assert_eq!(fs::read(b.path().join("untouched"))?, b"keep", "right-only file intact");
        let nested = compare(left.clone(), left.join(b"shared")?, false, cx.child()).await?;
        assert!(nested.update.blocked, "nested destination refused");
        Ok(())
    }
}
