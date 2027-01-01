//! Paired directory walk. A failed enumeration never proves absence.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::Uri;
use hics_fm_vfs::{
    EntryKind, Follow, ListOptions, LocalIdentity, OpContext, StatSync, Timestamp, VfsBackend,
    VfsError,
};
use std::collections::{BTreeMap, VecDeque};

const LIMIT: usize = 50000;
const PATH_BUDGET: usize = 16 * 1024 * 1024;
#[path = "duplicates.rs"]
pub(crate) mod duplicates;
#[path = "update.rs"]
pub(crate) mod update;
#[path = "usage.rs"]
pub(crate) mod usage;
type Children = BTreeMap<Vec<u8>, Node>;

#[derive(Debug)]
struct Node {
    uri: Uri,
    label: String,
    identity: Option<LocalIdentity>,
    kind: EntryKind,
    size: Option<u64>,
    modified: Option<Timestamp>,
    links: Option<u32>,
    allocated: Option<u64>,
}

impl Node {
    async fn stable(&self, cx: &OpContext) -> Result<bool, VfsError> {
        let stat =
            LocalBackend.stat(&self.uri, Follow::NoFollow, StatSync::Refresh, cx.child()).await?;
        Ok(self.identity.is_some_and(|id| {
            stat.dev == (id.device_major, id.device_minor) && stat.ino == Some(id.inode)
        }) && stat.kind == self.kind
            && stat.size == self.size
            && stat.mtime == self.modified)
    }
}

fn invalid(reason: &str) -> VfsError {
    VfsError::InvalidInput(reason.into())
}

async fn children(dir: &Uri, cx: &OpContext, budget: &mut usize) -> Result<Children, VfsError> {
    let mut options = ListOptions::default();
    options.include_hidden = true;
    options.stat_all = true;
    options.persistent_identity = true;
    options.allow_missing_metadata = true;
    options.stat_sync = StatSync::Refresh;
    let mounted = hics_fm_vfs::mounts::listing_kind(dir).await.is_some();
    let mut stream =
        crate::network_runtime::listing(mounted, || LocalBackend.list(dir, options, cx.child()))?;
    let result = async {
        let mut rows = Children::new();
        while let Some(batch) = stream.next().await {
            cx.check()?;
            let batch = batch?;
            for entry in batch.entries {
                let uri = entry.resolve_uri(dir).map_err(|_| invalid("invalid child"))?;
                *budget = budget
                    .checked_sub(uri.as_str().len() + 128)
                    .ok_or_else(|| invalid("comparison limit"))?;
                let label = entry.name.display_one_line().into_owned();
                let key = entry.name.as_bytes().to_vec();
                let node = Node {
                    uri,
                    label,
                    kind: entry.kind,
                    size: entry.size,
                    modified: entry.modified,
                    links: entry.nlink,
                    allocated: entry.allocated,
                    identity: entry.local_identity,
                };
                if rows.insert(key, node).is_some() {
                    return Err(invalid("duplicate path"));
                }
            }
            if batch.complete {
                return Ok(rows);
            }
        }
        Err(invalid("incomplete directory"))
    }
    .await;
    stream.close().await.map_err(|e| VfsError::worker_failure("compare.close", e))?;
    result
}

async fn same_bytes(a: &Node, b: &Node, cx: &OpContext) -> Result<bool, VfsError> {
    let size = a.size.ok_or_else(|| invalid("unknown size"))?;
    if !a.stable(cx).await? || !b.stable(cx).await? {
        return Err(invalid("changed file"));
    }
    let left = LocalBackend.open_read(&a.uri, cx.child()).await?;
    let right = LocalBackend.open_read(&b.uri, cx.child()).await?;
    let mut offset = 0;
    let mut equal = true;
    while offset < size {
        cx.copy_step().await?;
        let n = u32::try_from((size - offset).min(256 * 1024)).map_err(|_| invalid("range"))?;
        let x = left.read_at(offset, n, cx.child()).await?;
        let y = right.read_at(offset, n, cx.child()).await?;
        let used = x.len().min(y.len());
        if used == 0 {
            return Err(invalid("short file"));
        }
        if x[..used] != y[..used] {
            equal = false;
            break;
        }
        offset += used as u64;
    }
    if !a.stable(cx).await? || !b.stable(cx).await? {
        return Err(invalid("changed file"));
    }
    Ok(equal)
}

async fn classify(a: Option<&Node>, b: Option<&Node>, bytes: bool, cx: &OpContext) -> &'static str {
    let (a, b) = match (a, b) {
        (Some(a), Some(b)) => (a, b),
        (Some(_), None) => return "left",
        (None, Some(_)) => return "right",
        _ => return "unknown",
    };
    if a.kind == EntryKind::Unknown || b.kind == EntryKind::Unknown {
        return "unknown";
    }
    if a.kind != b.kind {
        return "type";
    }
    if a.size.is_none() || b.size.is_none() || a.modified.is_none() || b.modified.is_none() {
        return "unknown";
    }
    if a.size != b.size {
        return "size";
    }
    if bytes && a.kind == EntryKind::File {
        match same_bytes(a, b, cx).await {
            Ok(false) => return "bytes",
            Err(_) => return "unknown",
            Ok(true) => {},
        }
    }
    if a.modified != b.modified {
        return "time";
    }
    if bytes && a.kind == EntryKind::File {
        "equal"
    } else if bytes && a.kind != EntryKind::Directory {
        "unknown"
    } else {
        "metadata"
    }
}

#[derive(Default)]
pub(super) struct Report {
    pub update: update::Update,
    pub usage: usage::Tree,
    pub groups: [Vec<String>; 5],
    pub duplicates: Vec<duplicates::Group>,
    pub sets: usize,
    pub savings: u64,
    pub skipped: usize,
}

impl Report {
    fn push(&mut self, path: &str, state: &str, choice: Option<usize>) {
        let index = match state {
            "left" => 1,
            "right" => 2,
            "unknown" => 4,
            "metadata" | "equal" => 0,
            _ => 3,
        };
        let row = serde_json::json!({"path":path,"state":state,"choice":choice}).to_string();
        if index != 0 {
            self.groups[index].push(row.clone());
        }
        self.groups[0].push(row);
    }
}

struct Pair {
    outer: Option<usize>,
    path: String,
    dirs: [Option<Uri>; 2],
    depth: usize,
}

pub(super) async fn compare(
    left: Uri,
    right: Uri,
    bytes: bool,
    cx: OpContext,
) -> Result<Report, VfsError> {
    let mut rows = Report::default();
    rows.update.roots(&left, &right);
    rows.update.observe(&right, &cx).await;
    let mut queue = VecDeque::from([Pair {
        outer: None,
        path: String::new(),
        dirs: [Some(left), Some(right)],
        depth: 0,
    }]);
    let mut budget = PATH_BUDGET;
    while let Some(pair) = queue.pop_front() {
        cx.copy_step().await?;
        let mut sides = [Children::new(), Children::new()];
        let mut failed = false;
        for (dir, side) in pair.dirs.iter().zip(&mut sides) {
            if let Some(dir) = dir {
                let result = children(dir, &cx, &mut budget).await;
                cx.check()?;
                match result {
                    Ok(entries) => *side = entries,
                    Err(_) => {
                        failed = true;
                        break;
                    },
                }
            }
        }
        if failed {
            rows.update.block();
            rows.push(&format!("{}/", pair.path), "unknown", None);
            continue;
        }
        let [mut a, mut b] = sides;
        while !a.is_empty() || !b.is_empty() {
            cx.check()?;
            if rows.groups[0].len() >= LIMIT {
                return Err(invalid("comparison limit"));
            }
            let key = a
                .keys()
                .next()
                .into_iter()
                .chain(b.keys().next())
                .min()
                .cloned()
                .ok_or_else(|| invalid("missing entry"))?;
            let l = a.remove(&key);
            let r = b.remove(&key);
            let entry = l.as_ref().or(r.as_ref()).ok_or_else(|| invalid("missing entry"))?;
            let path = if pair.path.is_empty() {
                entry.label.clone()
            } else {
                format!("{}/{}", pair.path, entry.label)
            };
            let state = classify(l.as_ref(), r.as_ref(), bytes, &cx).await;
            cx.check()?;
            if let Some(dir) = r.as_ref().filter(|n| n.kind == EntryKind::Directory) {
                rows.update.directory(dir);
            }
            let outer = rows.update.record(
                pair.dirs[1].as_ref(),
                pair.outer,
                l.as_ref(),
                r.as_ref(),
                state,
            );
            let choice = outer.filter(|_| r.is_some() && pair.outer.is_none());
            rows.push(&path, state, choice);
            let dirs =
                [l, r].map(|node| node.filter(|n| n.kind == EntryKind::Directory).map(|n| n.uri));
            if dirs.iter().any(Option::is_some) {
                if pair.depth >= 128 {
                    return Err(invalid("comparison depth"));
                }
                queue.push_back(Pair { outer, path, dirs, depth: pair.depth + 1 });
            }
        }
    }
    cx.check()?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::DirGeneration;
    use std::{
        fs,
        os::unix::{
            ffi::OsStrExt,
            fs::{PermissionsExt, symlink},
        },
    };

    #[tokio::test]
    async fn paired_walk_is_read_only_and_reports_unknowns()
    -> Result<(), Box<dyn std::error::Error>> {
        let a = tempfile::tempdir()?;
        let b = tempfile::tempdir()?;
        let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(12345);
        for (dir, byte) in [(a.path(), 1), (b.path(), 2)] {
            fs::create_dir(dir.join("nested"))?;
            for (name, data) in [("nested/x", byte), (".hidden", 3), ("denied", 4)] {
                let path = dir.join(name);
                fs::write(&path, [data])?;
                fs::File::options().write(true).open(path)?.set_modified(time)?;
            }
        }
        symlink("..", a.path().join("nested/loop"))?;
        fs::hard_link(a.path().join("nested/loop"), b.path().join("nested/loop"))?;
        fs::set_permissions(b.path().join("denied"), fs::Permissions::from_mode(0))?;
        fs::write(a.path().join("only-a"), b"")?;
        fs::write(b.path().join("only-b"), b"")?;
        fs::write(a.path().join("kind"), b"")?;
        fs::create_dir(b.path().join("kind"))?;
        let left = Uri::from_absolute_bytes(a.path().as_os_str().as_bytes())?;
        let right = Uri::from_absolute_bytes(b.path().as_os_str().as_bytes())?;
        let cx = OpContext::new(DirGeneration(1));
        let quick = compare(left.clone(), right.clone(), false, cx.child()).await?;
        let full = compare(left.clone(), right.clone(), true, cx.child()).await?;
        let has = |report: &Report, i: usize, path: &str, state: &str| {
            report.groups[i].iter().any(|encoded| {
                serde_json::from_str::<serde_json::Value>(encoded)
                    .is_ok_and(|v| v["path"] == path && v["state"] == state)
            })
        };
        assert!(has(&quick, 0, "nested/x", "metadata"), "same size/time");
        assert!(has(&full, 3, "nested/x", "bytes"), "different bytes");
        assert!(
            has(&full, 1, "only-a", "left") && has(&full, 2, "only-b", "right"),
            "missing siblings"
        );
        assert!(has(&full, 3, "kind", "type"), "type mismatch");
        assert!(has(&full, 0, ".hidden", "equal"), "hidden file");
        assert!(has(&full, 4, "nested/loop", "unknown"), "do not follow cycles");
        assert!(has(&full, 4, "denied", "unknown"), "unreadable file");
        assert_eq!(fs::read(a.path().join("nested/x"))?, [1], "unchanged source");
        cx.cancellation.cancel();
        assert!(
            matches!(compare(left, right, true, cx).await, Err(VfsError::Cancelled)),
            "cancelled walk"
        );
        Ok(())
    }
}
