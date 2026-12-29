//! Speculative directory previews. Never consult this cache for file operations.
use crate::{DirEntry, EntryKind, LocalIdentity};
use hics_fm_core::Uri;
use std::sync::atomic::{AtomicU64, Ordering};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};
static POLICY: LazyLock<Policy> = LazyLock::new(|| Policy::read(|n| std::env::var(n).ok()));
static EPOCH: AtomicU64 = AtomicU64::new(0);
static CACHE: Mutex<Cache> = Mutex::new(Cache {
    generation: 0,
    views: VecDeque::new(),
    attributes: BTreeMap::new(),
    used: 0,
    space: None,
});
type Key = (u32, u32, u64);

#[derive(Debug, PartialEq)]
struct Policy {
    limit: usize,
    seconds: [u64; 6],
}
struct Snapshot {
    at: Instant,
    uri: String,
    order: String,
    rows: Arc<[DirEntry]>,
    cost: usize,
}
struct Attribute {
    // Immutable snapshots. Removing any view invalidates the entire index.
    view: usize,
    index: usize,
}
#[derive(Default)]
struct Cache {
    generation: u64,
    views: VecDeque<Snapshot>,
    attributes: BTreeMap<Key, Attribute>,
    used: usize,
    space: Option<(String, Instant, crate::FilesystemSpace)>,
}
impl Policy {
    fn read(get: impl Fn(&str) -> Option<String>) -> Self {
        let read = |name: &str, fallback: u64| {
            get(name).and_then(|v| v.parse::<u64>().ok()).unwrap_or(fallback)
        };
        let limit = usize::try_from(read("HICS_FM_VIEW_CACHE_MIB", 16).min(16)).unwrap_or_default()
            * 1024
            * 1024;
        let seconds = [
            ("DIR", 1),
            ("FILE", 2),
            ("BACKGROUND", 30),
            ("NETWORK", 5),
            ("NETWORK_BACKGROUND", 30),
            ("SPACE", 60),
        ]
        .map(|(suffix, d)| read(&format!("HICS_FM_TTL_{suffix}"), d).min(86400));
        Self { limit, seconds }
    }
}
impl Cache {
    fn clear(&mut self) {
        *self = Self { generation: self.generation.wrapping_add(1), ..Self::default() };
    }
    fn put(&mut self, generation: u64, uri: &Uri, order: &str, rows: &[DirEntry], limit: usize) {
        if generation != self.generation || rows.is_empty() || rows.len() > 8192 {
            return;
        }
        let cost = rows.iter().fold(1024 + uri.as_str().len() + order.len(), |n, r| {
            n.saturating_add(1024 + 2 * r.name.as_bytes().len())
        });
        if cost > limit {
            return;
        }
        if self.used + cost > limit || self.views.len() >= 32 {
            self.views.clear();
            self.attributes.clear();
            self.used = 0;
        }
        let at = Instant::now();
        if let Some(i) = self.views.iter().position(|v| v.uri == uri.as_str()) {
            if let Some(old) = self.views.remove(i) {
                self.used -= old.cost;
            }
            self.attributes.clear();
        }
        let view = self.views.len();
        self.views.push_back(Snapshot {
            at,
            uri: uri.as_str().to_owned(),
            order: order.to_owned(),
            rows: Arc::from(rows),
            cost,
        });
        self.used += cost;
        for (index, row) in rows.iter().enumerate() {
            if let Some(id) = row.local_identity {
                self.attributes.insert(key(id), Attribute { view, index });
            }
        }
    }
    fn get(
        &self,
        uri: &Uri,
        order: &str,
        now: Instant,
        remote: bool,
        background: bool,
    ) -> Option<(Vec<DirEntry>, usize, usize)> {
        let (mut hits, mut attempts) = (0, 0);
        let view = self.views.iter().find(|v| v.uri == uri.as_str() && v.order == order)?;
        let mut rows = view.rows.to_vec();
        for row in &mut rows {
            let Some(id) = row.local_identity else { continue };
            attempts += 1;
            let Some(a) = self.attributes.get(&key(id)) else { continue };
            let [directory, file, background_local, network, background_network, _] =
                POLICY.seconds;
            let ttl = match (remote, background, row.kind) {
                (true, true, _) => background_network,
                (true, false, _) => network,
                (false, true, _) => background_local,
                (_, _, EntryKind::Directory) => directory,
                _ => file,
            };
            let Some(snapshot) = self.views.get(a.view) else { continue };
            let Some(source) = snapshot.rows.get(a.index) else { continue };
            if now.saturating_duration_since(snapshot.at) < Duration::from_secs(ttl)
                && source.local_identity == Some(id)
            {
                hits += 1;
                row.size = source.size;
                row.allocated = source.allocated;
                row.modified = source.modified;
                row.nlink = source.nlink;
                row.uid = source.uid;
                row.gid = source.gid;
            }
        }
        Some((rows, hits, attempts))
    }
}
fn key(id: LocalIdentity) -> Key {
    (id.device_major, id.device_minor, id.inode)
}
fn cache() -> std::sync::MutexGuard<'static, Cache> {
    let mut guard = CACHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let epoch = generation();
    if guard.generation != epoch {
        guard.clear();
        guard.generation = epoch;
    }
    guard
}
/// Discard all aliases and reject in-flight results predating the event.
pub fn invalidate() {
    EPOCH.fetch_add(1, Ordering::AcqRel);
}
/// Capture before starting I/O.
pub fn generation() -> u64 {
    EPOCH.load(Ordering::Acquire)
}
/// Store only a complete successful listing.
pub fn publish(ticket: u64, uri: &Uri, order: &str, rows: &[DirEntry]) {
    if !uri.is_archive() {
        cache().put(ticket, uri, order, rows, POLICY.limit);
    }
}
/// A hit is provisional and must always be revalidated asynchronously.
pub fn preview(uri: &Uri, order: &str, remote: bool, background: bool) -> Option<Vec<DirEntry>> {
    let ticket = generation();
    let rows = cache().get(uri, order, Instant::now(), remote, background);
    let result = rows.filter(|_| ticket == generation());
    crate::telemetry::cache("listing", result.is_some());
    let (rows, hits, attempts) = result?;
    if attempts != 0 {
        let attr = metrics::histogram!("vfs_cache_hit_ratio","cache"=>"attr");
        attr.record_many(1_u32, hits);
        attr.record_many(0_u32, attempts - hits);
    }
    Some(rows)
}
/// # Errors: returns an error when the operation fails.
/// Last space observation for the status bar only. Never used for write admission.
pub async fn display_space(
    uri: &Uri,
    read: impl std::future::Future<Output = Result<crate::FilesystemSpace, crate::VfsError>>,
) -> Result<crate::FilesystemSpace, crate::VfsError> {
    let ticket = generation();
    let cached = cache().space.as_ref().and_then(|(path, at, value)| {
        (path == uri.as_str() && at.elapsed() < Duration::from_secs(*POLICY.seconds.last()?))
            .then_some(*value)
    });
    let cached = cached.filter(|_| ticket == generation());
    crate::telemetry::cache("space", cached.is_some());
    if let Some(value) = cached {
        return Ok(value);
    }
    let value = read.await?;
    let mut guard = cache();
    if guard.generation == ticket && uri.as_str().len() < 4096 {
        guard.space = Some((uri.as_str().to_owned(), Instant::now(), value));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::{EntryId, EntryName};
    #[test]
    fn cache_lifetimes_follow_volume_class_and_overrides() {
        let default = Policy::read(|_| None);
        assert_eq!(default.seconds, [1, 2, 30, 5, 30, 60]);
        let custom = Policy::read(|n| match n {
            "HICS_FM_TTL_NETWORK" => Some("9".into()),
            "HICS_FM_TTL_BACKGROUND" => Some("0".into()),
            "HICS_FM_TTL_FILE" => Some("-1".into()),
            "HICS_FM_VIEW_CACHE_MIB" => Some("200".into()),
            _ => None,
        });
        assert_eq!(custom.seconds, [1, 2, 0, 9, 30, 60]);
        assert_eq!(custom.limit, 16 * 1024 * 1024);
    }
    #[test]
    fn aliases_share_attributes_and_stale_generations_cannot_repopulate_views()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut c = Cache::default();
        let mut row =
            DirEntry::new(EntryId(1), EntryName::new(b"before".to_vec())?, EntryKind::File);
        row.local_identity = Some(LocalIdentity {
            device_major: 1,
            device_minor: 2,
            inode: 3,
            mount_id: None,
            birth: None,
        });
        row.size = Some(1);
        let a = Uri::parse("file:///a")?;
        let b = Uri::parse("file:///b")?;
        c.put(0, &a, "name", &[row.clone()], 4096);
        row.name = EntryName::new(b"after".to_vec())?;
        row.size = Some(2);
        c.put(0, &b, "name", &[row.clone()], 8192);
        assert_eq!(c.attributes.len(), 1);
        let (rows, hits, attempts) =
            c.get(&a, "name", Instant::now(), false, false).ok_or("lost alias")?;
        assert_eq!((hits, attempts), (1, 1));
        assert_eq!(rows[0].name.as_bytes(), b"before");
        assert_eq!(rows[0].size, Some(2));
        assert!(c.get(&a, "size", Instant::now(), false, false).is_none(), "sort mismatch");
        let old = Instant::now() + Duration::from_secs(86401);
        assert_eq!(
            c.get(&a, "name", old, false, false).ok_or("lost stale view")?.0[0].size,
            Some(1)
        );
        // Replacing the first snapshot shifts the second one. The last alias wins.
        row.size = Some(3);
        let mut alias = row.clone();
        alias.size = Some(4);
        c.put(0, &a, "name", &[row.clone(), alias], 8192);
        let (updated, hits, _) =
            c.get(&b, "name", Instant::now(), false, false).ok_or("lost shifted view")?;
        assert_eq!((updated[0].size, hits), (Some(4), 1));
        c.clear();
        c.put(0, &b, "name", &[row.clone()], 8192);
        assert!(
            c.views.is_empty() && c.attributes.is_empty(),
            "stale generation repopulated cache"
        );
        for i in 0..100 {
            c.put(
                1,
                &Uri::parse(&format!("file:///dir{i}"))?,
                "name",
                std::slice::from_ref(&row),
                8192,
            );
            assert!(c.used <= 8192 && c.views.len() <= 32, "cache exceeded budget");
        }
        Ok(())
    }
}
