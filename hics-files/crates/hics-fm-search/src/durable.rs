//! Only a checkpoint referenced by a committed Tantivy generation may be resumed.
mod directory;
mod quota;
use directory::Catalog;
mod slot;
use super::*;
use hics_fm_vfs::resolution::state_directory;
use rustix::fs::{FlockOperation, flock};
use serde::{Deserialize, Serialize};
use std::os::unix::ffi::OsStringExt;

const RULES: [&str; 3] = [".gitignore", ".ignore", ".git/info/exclude"];
const MARK: &str = ".hics-index";
// Leave time for the worst permitted per-document extraction before the
// five second deadline. An interrupted incremental replacement cannot be
// reused as a complete snapshot, even if its directory timestamp matches.
const CHECKPOINT_INTERVAL: Duration = Duration::from_secs(2);
const RESCAN: &str = ".rescan";

#[derive(Serialize, Deserialize, PartialEq, Eq)]
struct GlobalIgnore {
    path: Vec<u8>,
    stamp: Option<Stamp>,
}

#[derive(Serialize, Deserialize)]
struct Record {
    // Pre-selection versions may contain an automatically chosen HOME.
    #[serde(default)]
    selected: bool,
    version: u64,
    root: Vec<u8>,
    mount: u64,
    #[serde(default)]
    identity: Option<scope::Identity>,
    respect: bool,
    global_ignore: Option<GlobalIgnore>,
    #[serde(default)]
    inherited: Option<Vec<GlobalIgnore>>,
    content: bool,
    entries: usize,
    cursor: Option<Vec<u8>>,
    // Older unfinished generations did not track failures before the cursor.
    #[serde(default)]
    clean_prefix: bool,
    dirs: std::collections::BTreeSet<Vec<u8>>,
    #[serde(default)]
    markers: std::collections::BTreeSet<Vec<u8>>,
    stamps: Vec<(Vec<u8>, Stamp)>,
}

pub(super) struct IndexLock(fs::File);

/// Watches only directories confirmed by the filtered walk. Events are hints.
/// A bounded wakeup suffices because refresh reconciles all stamps on every wake.
pub(super) struct Changes {
    _watcher: notify::RecommendedWatcher,
    scope: Scope,
    respect: bool,
    inherited: Vec<GlobalIgnore>,
    global: Option<GlobalIgnore>,
    markers: Vec<Vec<u8>>,
    cursor: std::cell::Cell<usize>,
    events: std::sync::mpsc::Receiver<()>,
}
impl Record {
    fn binding(&self) -> Result<Scope> {
        let path = Path::new(std::ffi::OsStr::from_bytes(&self.root));
        let scope = Scope::exact(path)?;
        if scope.mount != self.mount || Some(scope.id) != self.identity {
            return Err("catalog root replaced".into());
        }
        Ok(scope)
    }

    fn remember(&mut self, path: &Path, m: &fs::Metadata) {
        self.stamps.push((path.as_os_str().as_bytes().to_vec(), stamp(m)));
    }
    fn rules(&mut self, scope: &Scope, dir: &Path) -> Result<()> {
        if self.respect {
            for name in RULES {
                let p = dir.join(name);
                match scope.metadata(&p) {
                    Ok(m) => self.remember(&p, &m),
                    Err(error) => recovery::check(&error)?,
                }
            }
        }
        Ok(())
    }
    fn valid(&self, params: &Self) -> bool {
        self.selected
            && self.version == VERSION
            && (self.cursor.is_none() || self.clean_prefix)
            && self.root == params.root
            && self.mount == params.mount
            && self.identity == params.identity
            && self.respect == params.respect
            && self.global_ignore == params.global_ignore
            && self.inherited == params.inherited
            && self.content == params.content
            && !self.stamps.is_empty()
            && self.entries <= MAX_DOCS
    }
}

impl Drop for IndexLock {
    fn drop(&mut self) {
        // Closing one fd does not release flock while a forked child still
        // holds the open description. Release it at the transaction boundary.
        // Only a successful acquisition constructs this guard.
        if let Err(error) = flock(&self.0, FlockOperation::Unlock) {
            crate::diagnostics::warn("durable", "hics-fm: index unlock failed", &error);
        }
    }
}

impl Changes {
    /// # Errors: returns an error when the operation fails.
    pub(super) fn attach(base: &Path, full: bool, cancel: &impl Fn() -> bool) -> Result<Self> {
        use notify::{RecursiveMode, Watcher};
        let lock = exclusive(base)?;
        let watched_slot = slot::existing(&lock.0, full)?.ok_or("missing watched slot")?;
        let index = Index::open(Catalog::new(&watched_slot)?)?;
        let record: Record =
            serde_json::from_str(&index.load_metas()?.payload.ok_or("missing payload")?)?;
        if record.version != VERSION || record.cursor.is_some() {
            return Err("incomplete scan".into());
        }
        let scope = record.binding()?;
        let policies = record.inherited.ok_or("missing policy snapshot")?;
        if policies != inherited(&scope.path, record.respect)? || !indexing_allowed(&scope.path)? {
            return Err("scope policy changed".into());
        }
        let (tx, events) = std::sync::mpsc::sync_channel(1);
        let signal = tx.clone();
        let owner = std::thread::current();

        let gap_slot = watched_slot.try_clone()?;
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                if !needs_wake(&watched_slot, event) {
                    return;
                }
                use std::sync::mpsc::TrySendError;
                match signal.try_send(()) {
                    Ok(()) | Err(TrySendError::Full(())) => owner.unpark(), // one pending wake covers this event
                    Err(TrySendError::Disconnected(())) => {}, // owner dropped the subscription
                }
            })?;
        let mut attached = 0;
        for (raw, expected) in &record.stamps {
            if cancel() {
                return Err("cancelled".into());
            }
            if !record.dirs.contains(raw) {
                continue;
            }
            let path = Path::new(std::ffi::OsStr::from_bytes(raw));
            let verify = || -> Result<()> {
                let meta = scope.metadata(path)?;
                if !meta.is_dir() || (meta.dev(), meta.ino()) != (expected.0, expected.1) {
                    return Err("watch directory replaced".into());
                }
                Ok(())
            };
            verify()?;
            watcher.watch(path, RecursiveMode::NonRecursive)?;
            verify()?;
            attached += 1;
        }
        if attached != record.dirs.len() {
            return Err("missing watched directory stamp".into());
        }
        scope.verify()?;
        // Close the gap between snapshot publication and watcher installation.
        let mut reader = scope::StampReader::new(&scope);
        for (raw, expected) in record.stamps {
            if cancel() {
                return Err("cancelled".into());
            }
            let path = Path::new(std::ffi::OsStr::from_bytes(&raw));
            if !reader.read(path).is_ok_and(|(now, _)| now == expected) {
                recovery::pending(&gap_slot)?;
                if let Err(std::sync::mpsc::TrySendError::Disconnected(())) = tx.try_send(()) {
                    return Err("subscription closed".into());
                }
                break;
            }
        }
        Ok(Self {
            _watcher: watcher,
            events,
            scope,
            respect: record.respect,
            inherited: policies,
            global: record.global_ignore,
            markers: record.markers.into_iter().collect(),
            cursor: std::cell::Cell::new(0),
        })
    }
    pub(super) fn policy_changed(&self) -> bool {
        // Bound work per policy tick even for many excluded directories.
        for _ in 0..self.markers.len().min(64) {
            let i = self.cursor.get();
            let Some(marker) = self.markers.get(i) else { return true };
            self.cursor.set((i + 1) % self.markers.len());
            if self.scope.metadata(Path::new(std::ffi::OsStr::from_bytes(marker))).is_err() {
                return true;
            }
        }
        self.scope.verify().is_err()
            || !indexing_allowed(&self.scope.path).unwrap_or(false)
            || global_ignore(self.respect) != self.global
            || !inherited(&self.scope.path, self.respect)
                .is_ok_and(|current| current == self.inherited)
    }
    #[cfg(test)]
    pub(super) fn wait_for_notification(&self) -> Result<()> {
        self.events.recv().map_err(|_| "watcher disconnected before notification")?;
        Ok(())
    }
    pub(super) fn pending(&self) -> bool {
        !matches!(self.events.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty))
    }
    pub(super) fn changed(&self, cancel: &impl Fn() -> bool) -> bool {
        while !cancel() {
            match self.events.recv_timeout(Duration::from_millis(50)) {
                Ok(()) => {
                    let end = Instant::now() + Duration::from_millis(250);
                    while !cancel()
                        && Instant::now() < end
                        && self.events.recv_timeout(Duration::from_millis(35)).is_ok()
                    {
                    }
                    return !cancel();
                },
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {},
                Err(_) => return false,
            }
        }
        false
    }
}
fn global_ignore(respect: bool) -> Option<GlobalIgnore> {
    if !respect {
        return None;
    }
    let path = ignore::gitignore::gitconfig_excludes_path()?;
    Some(GlobalIgnore {
        stamp: path.metadata().ok().map(|m| stamp(&m)),
        path: path.into_os_string().into_vec(),
    })
}

// A new rule above the selected root does not touch any indexed directory.
// Store absence explicitly. A missing field in an old checkpoint forces a rebuild.
fn inherited(root: &Path, respect: bool) -> Result<Vec<GlobalIgnore>> {
    let mut rules = Vec::new();
    if respect {
        for parent in root.ancestors().skip(1) {
            for name in RULES {
                let path = parent.join(name);
                let saved = match path.metadata() {
                    Ok(meta) => Some(stamp(&meta)),
                    Err(error)
                        if matches!(
                            error.kind(),
                            std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                        ) =>
                    {
                        None
                    },
                    Err(error) => return Err(error.into()),
                };
                rules.push(GlobalIgnore { path: path.into_os_string().into_vec(), stamp: saved });
            }
        }
    }
    Ok(rules)
}

/// # Errors: returns an error when the operation fails.
pub(super) fn exclusive(base: &Path) -> Result<IndexLock> {
    let guard = state_directory(base, false)?;
    flock(&guard, FlockOperation::NonBlockingLockExclusive)?;
    Ok(IndexLock(guard))
}

fn schema() -> Schema {
    let mut b = Schema::builder();
    let options = TextOptions::default().set_indexing_options(
        TextFieldIndexing::default()
            .set_tokenizer("name_ngram")
            .set_index_option(IndexRecordOption::Basic),
    );
    b.add_text_field("name_raw", options.clone());
    b.add_text_field("name_ngram", options);
    b.add_text_field("content", tantivy::schema::TEXT);
    b.add_bytes_field("parent", tantivy::schema::INDEXED);
    b.add_bytes_field("file_key", tantivy::schema::INDEXED | STORED);
    b.add_bytes_field("path_bytes", STORED);
    b.add_bytes_field("stamp", STORED);
    b.add_bytes_field("listing", STORED);
    b.add_u64_field("schema_version", STORED);
    b.build()
}

fn reopen(
    directory: &fs::File,
    dir: &Path,
    params: &Record,
    background: bool,
    cancel: &impl Fn() -> bool,
) -> Result<(Index, Record, usize)> {
    match rustix::fs::statat(directory, RESCAN, rustix::fs::AtFlags::SYMLINK_NOFOLLOW) {
        Ok(_) => return Err("event stream lost; rebuild root".into()),
        Err(rustix::io::Errno::NOENT) => {},
        Err(e) => return Err(e.into()),
    }
    if directory.metadata()?.mode() & 0o777 != 0o700 {
        directory.set_permissions(fs::Permissions::from_mode(0o700))?;
    }
    // Reject truncated segments before any mmap or checksum inspection.
    let index = Index::open(Catalog::new(directory)?)?;
    let meta = index.load_metas()?;
    let active = meta.list_segment_files();
    let mut files = Vec::new();
    for (name, meta) in slot::files(directory)? {
        if meta.mode() & 0o777 != 0o600 {
            slot::make_private(directory, &name)?;
        }
        // A killed writer can leave zero-length, uncommitted segment files.
        if !active.contains(Path::new(&name)) {
            continue;
        }
        files.push((dir.join(name), stamp(&meta)));
        if meta.len() < 8 {
            return Err("truncated segment".into());
        }
    }
    if index.schema() != schema() {
        return Err("schema changed".into());
    }
    let payload = meta.payload.ok_or("uncommitted index")?;
    let record: Record = serde_json::from_str(&payload)?;
    if !record.valid(params) || cancel() {
        return Err("stale index".into());
    }
    // Never trust an on-disk flag. Recheck after a restart or segment change.
    type Files = Vec<(PathBuf, Stamp)>;
    static VERIFIED: std::sync::Mutex<Files> = std::sync::Mutex::new(Vec::new());
    files.sort_unstable();
    let mut previous = VERIFIED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    // An interrupted validation must never grant a checksum cache hit.
    if VERIFIED.is_poisoned() || *previous != files {
        if !index.validate_checksum()?.is_empty() {
            return Err("checksum mismatch".into());
        }
        index.reader_builder().reload_policy(tantivy::ReloadPolicy::Manual).try_into()?;
        *previous = files;
        VERIFIED.clear_poison();
    }
    drop(previous);
    let mut record = record;
    index.tokenizers().register("name_ngram", NgramTokenizer::all_ngrams(1, 3)?);
    let replay = recovery::claim(directory)?;
    let changed = refresh(&index, dir, &mut record, background, cancel)?;
    if replay {
        if changed == 0 || record.cursor.is_some() || cancel() {
            return Err("interrupted pending refresh".into());
        }
        recovery::acknowledge(directory)?;
    }
    Ok((index, record, changed))
}

/// # Errors: returns an error when the operation fails.
#[cfg(test)]
pub(super) fn purge(guard: &IndexLock) -> Result<()> {
    purge_until(guard, &|| false)
}

pub(super) fn purge_until(guard: &IndexLock, cancel: &impl Fn() -> bool) -> Result<()> {
    crate::checkpoint(cancel)?;
    slot::purge_staging(&guard.0, cancel)?;
    for full in [false, true] {
        crate::checkpoint(cancel)?;
        recovery::clear_at(&guard.0, full)?;
        if let Some(selected) = slot::existing(&guard.0, full)? {
            slot::retire(&guard.0, slot::name(full), &selected)?;
        }
    }
    Ok(())
}

fn interim(writer: &mut tantivy::IndexWriter, record: &mut Record) -> Result<()> {
    let version = std::mem::replace(&mut record.version, 0);
    let result = commit(writer, record);
    record.version = version;
    result
}

fn commit(writer: &mut tantivy::IndexWriter, record: &Record) -> Result<()> {
    let scope = record.binding()?;
    let payload = serde_json::to_string(record)?;
    let mut commit = writer.prepare_commit()?;
    commit.set_payload(&payload);
    scope.verify()?;
    if record.inherited.as_ref() != Some(&inherited(&scope.path, record.respect)?)
        || record.global_ignore != global_ignore(record.respect)
    {
        return Err("search policies changed during scan".into());
    }
    commit.commit()?;
    Ok(())
}

/// # Errors: returns an error when the operation fails.
pub(super) fn obtain(
    root: &Path,
    base: &Path,
    respect: bool,
    full: bool,
    background: bool,
    cancel: &impl Fn() -> bool,
) -> Result<Snapshot> {
    let scope = Scope::exact(root)?;
    let guard = exclusive(base)?;
    scope.verify()?;
    // A foreground request may have replaced the slot while we waited.
    if background && previous_at(&guard.0, full)? != root {
        return Err("background selection changed".into());
    }
    let result = build(&scope, base, respect, full, background, cancel, &guard);
    match result {
        Err(e) if recovery::is_io_fault(&e) => {
            recovery::save(&guard.0, full, &scope, "error")?;
            Err(e)
        },
        Err(e) => Err(e),
        Ok((index, scan, mount, reused, resumed, refreshed)) => {
            scope.verify()?;
            if !scan.incomplete() {
                recovery::clear_at(&guard.0, full)?;
                if !quota::enforce(full, !background, quota::budget(&guard)?, &guard)? {
                    return Err("index root exceeds quota".into());
                }
            }
            Ok(Snapshot { index, scan, mount, reused, resumed, refreshed, _guard: guard })
        },
    }
}

fn build(
    scope: &Scope,
    base: &Path,
    respect: bool,
    full: bool,
    background: bool,
    cancel: &impl Fn() -> bool,
    guard: &IndexLock,
) -> Result<(Index, Scan, u64, bool, usize, usize)> {
    let dir = base.join(if full { "text-v3" } else { "catalog-v3" });
    let root = scope.path.as_path();
    let mount = scope.mount;
    let params = Record {
        selected: true,
        identity: Some(scope.id),
        version: VERSION,
        root: root.as_os_str().as_bytes().to_vec(),
        mount,
        respect,
        global_ignore: global_ignore(respect),
        inherited: Some(inherited(root, respect)?),
        content: full,
        entries: 0,
        cursor: None,
        clean_prefix: true,
        dirs: Default::default(),
        markers: Default::default(),
        stamps: Vec::new(),
    };
    let allowed = !exclusions().iter().any(|p| root.starts_with(p)) && indexing_allowed(root)?;
    let selected = slot::existing(&guard.0, full)?;
    let previous = if let Some(pin) = selected.as_ref().filter(|_| allowed) {
        match reopen(pin, &dir, &params, background, cancel) {
            Ok(snapshot) => Some(snapshot),
            Err(e) if recovery::is_io_fault(&e) => return Err(e),
            Err(_) => None,
        }
    } else {
        None
    };
    if cancel() {
        return Err("cancelled".into());
    }
    let reused = previous.is_some();
    let (index, mut record, refreshed) = if let Some(pair) = previous {
        pair
    } else {
        if allowed {
            recovery::save(&guard.0, full, scope, "pending")?;
        }
        let parent = state_directory(base, false)?.metadata()?;
        let locked = guard.0.metadata()?;
        if (parent.dev(), parent.ino()) != (locked.dev(), locked.ino()) {
            return Err("index root changed".into());
        }
        if let Some(pin) = selected {
            slot::retire(&guard.0, slot::name(full), &pin)?;
        }
        let created = slot::create(&guard.0, full)?;
        (Index::create(Catalog::new(&created)?, schema(), Default::default())?, params, 0)
    };
    index.tokenizers().register("name_ngram", NgramTokenizer::all_ngrams(1, 3)?);
    if reused && record.cursor.is_none() {
        record.entries = usize::try_from(
            index
                .reader_builder()
                .reload_policy(tantivy::ReloadPolicy::Manual)
                .try_into()?
                .searcher()
                .num_docs(),
        )? + 1;
        let scan = Scan { entries: record.entries, ..Scan::default() };
        for raw in record.markers.iter().take(32) {
            if let Some(folder) = Path::new(std::ffi::OsStr::from_bytes(raw)).parent() {
                scan.coverage.note("excluded", folder);
            }
        }
        return Ok((index, scan, mount, true, 0, refreshed));
    }
    let resumed = record.entries;
    let cursor = record.cursor.take().map(|v| PathBuf::from(std::ffi::OsString::from_vec(v)));

    let mut writer = index.writer_with_num_threads::<TantivyDocument>(1, 20_000_000)?;
    let root_fd = &scope.file;
    let mut last = Instant::now();
    let cache = WalkCache::new(base);
    let mut scan =
        walk(Some(&cache), root, respect, cancel, cursor.as_deref(), 32, |p, m, clean_prefix| {
            if m.is_dir() {
                record.dirs.insert(p.as_os_str().as_bytes().to_vec());
                record.rules(scope, p)?;
            }
            if m.is_dir() || (full && m.is_file()) {
                record.remember(p, m);
            }
            record.entries += 1;
            if p != root {
                if background {
                    std::thread::park_timeout(Duration::from_millis(5));
                }
                let doc = document(&index, root, root_fd, p, m, full.then_some(base), cancel)?;
                writer.add_document(doc)?;
            }
            record.cursor = Some(p.as_os_str().as_bytes().to_vec());
            record.clean_prefix = clean_prefix;
            if last.elapsed() >= CHECKPOINT_INTERVAL
                || (clean_prefix && (record.entries == 1024 || record.entries % 50000 == 0))
            {
                cache.drain(&mut record.markers)?;
                if clean_prefix {
                    commit(&mut writer, &record)?;
                } else {
                    interim(&mut writer, &mut record)?;
                }
                last = Instant::now();
            }
            Ok(record.entries < MAX_DOCS)
        })?;
    if cancel() {
        return Err("cancelled".into());
    }
    cache.drain(&mut record.markers)?;
    scan.entries = record.entries;
    if !scan.limited {
        record.cursor = None;
    }
    if scan.excluded || scan.errors > 0 || record.entries >= MAX_DOCS {
        record.version = 0;
    }
    commit(&mut writer, &record)?;
    writer.wait_merging_threads()?;
    Ok((index, scan, mount, false, resumed, refreshed))
}

// Each catalog is scoped to one root. Keep the two 64-bit components lossless.
pub(super) fn file_key(device: u64, inode: u64) -> [u8; 16] {
    ((u128::from(device) << 64) | u128::from(inode)).to_be_bytes()
}

fn document(
    index: &Index,
    root: &Path,
    root_fd: &fs::File,
    p: &Path,
    m: &fs::Metadata,
    scratch: Option<&Path>,
    cancel: &impl Fn() -> bool,
) -> Result<TantivyDocument> {
    let full = scratch.is_some();
    let schema = index.schema();
    let raw = schema.get_field("name_raw")?;
    let name = schema.get_field("name_ngram")?;
    let path = schema.get_field("path_bytes")?;
    let version = schema.get_field("schema_version")?;
    let body = schema.get_field("content")?;
    let identity = schema.get_field("stamp")?;
    let mut doc = TantivyDocument::default();
    doc.add_text(raw, hex(filename(p)?));
    doc.add_text(name, name_key(p)?);
    doc.add_bytes(schema.get_field("file_key")?, &file_key(m.dev(), m.ino()));
    doc.add_bytes(path, p.as_os_str().as_bytes());
    doc.add_u64(version, VERSION);
    if full {
        doc.add_bytes(identity, &serde_json::to_vec(&stamp(m))?);
    } else {
        doc.add_bytes(schema.get_field("listing")?, &serde_json::to_vec(&Listing::from(m))?);
    }
    if let Some(cache) = scratch.filter(|_| m.is_file())
        && let Some(text) = content::text(cache, root_fd, p.strip_prefix(root)?, m, cancel)?
    {
        doc.add_text(body, text);
    }

    doc.add_bytes(schema.get_field("parent")?, p.parent().ok_or("parent")?.as_os_str().as_bytes());
    Ok(doc)
}

// Replace only direct children of dirty directories. Structural changes and
// changed ignore rules invalidate the subtree contract and require a fresh scan.
fn refresh(
    index: &Index,
    dir: &Path,
    record: &mut Record,
    background: bool,
    cancel: &impl Fn() -> bool,
) -> Result<usize> {
    let scope = record.binding()?;
    let root = scope.path.clone();
    for raw in &record.markers {
        if cancel() {
            return Err(SearchError::Cancelled);
        }
        scope.metadata(Path::new(std::ffi::OsStr::from_bytes(raw)))?;
    }
    let mut reader = scope::StampReader::new(&scope);
    let mut dirty = std::collections::BTreeSet::new();
    for (raw, old) in &record.stamps {
        if cancel() {
            return Err("cancelled".into());
        }
        let path = Path::new(std::ffi::OsStr::from_bytes(raw));
        let current = reader.read(path);
        if let Err(e) = &current {
            recovery::check(e)?;
        }
        // Old ext4 inodes only have whole-second ctime. An unlink and
        // immediate reuse can leave the entire parent stamp unchanged.
        if current.as_ref().is_ok_and(|(now, _)| now == old && now.4 != 0) {
            continue;
        }
        if record.cursor.is_some()
            || !path.starts_with(&root)
            || (path != root && path.file_name().is_some_and(|n| n.as_bytes().starts_with(b".")))
        {
            return Err("policy or checkpoint changed".into());
        }
        if record.dirs.contains(raw) {
            let (meta, is_dir) = current?;
            if !is_dir || (meta.0, meta.1) != (old.0, old.1) {
                return Err("directory removed".into());
            }
            dirty.insert(path.to_owned());
        } else {
            dirty.insert(path.parent().ok_or("parent missing")?.to_owned());
        }
    }
    if dirty.is_empty() {
        return Ok(0);
    }
    if dirty.len() > 64 {
        return Err("rescan".into());
    }
    let fd = &scope.file;
    let parent = index.schema().get_field("parent")?;
    let key = index.schema().get_field("file_key")?;
    let mut writer = index.writer_with_num_threads::<TantivyDocument>(1, 20_000_000)?;
    let mut last = Instant::now();
    let mut delta = Vec::new();
    for folder in &dirty {
        if try_mount_id(folder)? != Some(record.mount) || !indexing_allowed(folder)? {
            return Err("boundary changed".into());
        }
        if record.respect {
            for file in RULES {
                match scope.metadata(&folder.join(file)) {
                    Ok(_) => return Err("ignore rules changed".into()),
                    Err(error)
                        if matches!(
                            error.kind(),
                            std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                        ) => {},
                    Err(error) => return Err(error.into()),
                }
            }
        }
        let before = stamp(&scope.metadata(folder)?);
        writer.delete_term(Term::from_field_bytes(parent, folder.as_os_str().as_bytes()));
        let mut seen = 0;
        let respect = record.respect;
        let cache = WalkCache::new(dir.parent().ok_or("missing cache parent")?);
        let scan = walk(Some(&cache), folder, respect, cancel, None, 1, |p, m, _| {
            if p == folder {
                return Ok(true);
            }
            if m.is_dir() {
                if !record.dirs.contains(p.as_os_str().as_bytes()) {
                    return Err("new directory".into());
                }
                seen += 1;
            } else if record.content && m.is_file() {
                delta.push((p.as_os_str().as_bytes().to_vec(), stamp(m)));
            }
            if background {
                std::thread::park_timeout(Duration::from_millis(5));
            }
            // A fresh build has no old postings. During a refresh remove the
            // old identity before inserting its replacement. With multiple hard
            // links only invalidate the parent above, preserving other aliases.
            if m.nlink() == 1 {
                writer.delete_term(Term::from_field_bytes(key, &file_key(m.dev(), m.ino())));
            }
            writer.add_document(document(
                index,
                &root,
                fd,
                p,
                m,
                record.content.then_some(dir),
                cancel,
            )?)?;
            if last.elapsed() >= CHECKPOINT_INTERVAL {
                interim(&mut writer, record)?;
                last = Instant::now();
            }
            Ok(true)
        })?;
        cache.drain(&mut record.markers)?;
        let expected = record
            .dirs
            .iter()
            .filter(|p| Path::new(std::ffi::OsStr::from_bytes(p)).parent() == Some(folder))
            .count();
        if scan.incomplete() || seen != expected || before != stamp(&scope.metadata(folder)?) {
            return Err("rescan".into());
        }
        delta.push((folder.as_os_str().as_bytes().to_vec(), before));
    }
    record.stamps.retain(|(raw, _)| {
        let p = Path::new(std::ffi::OsStr::from_bytes(raw));
        !dirty.contains(p)
            && (record.dirs.contains(raw) || !p.parent().is_some_and(|d| dirty.contains(d)))
    });
    record.stamps.extend(delta);
    if cancel() {
        return Err("cancelled".into());
    }
    commit(&mut writer, record)?;
    writer.wait_merging_threads()?;
    Ok(dirty.len())
}

/// Persist loss before coalescing wakeups. A stale subscription can only mark
/// the generation it was attached to, never the replacement at the same path.
fn needs_wake(slot: &fs::File, event: notify::Result<notify::Event>) -> bool {
    let result = match event {
        Ok(ev) if !ev.need_rescan() => {
            if matches!(ev.kind, notify::EventKind::Access(_)) {
                return false;
            }
            recovery::pending(slot)
        },
        _ => recovery::enqueue(slot, RESCAN),
    };
    if let Err(e) = result {
        crate::diagnostics::warn("durable", "search pending marker unavailable", &e);
    }
    true
}

/// # Errors: returns an error when the operation fails.
/// Only resume explicit content indexing for an already enrolled local root.
pub(super) fn previous_root(base: &Path, full: bool) -> Result<PathBuf> {
    previous_at(&state_directory(base, false)?, full)
}
fn previous_at(base: &fs::File, full: bool) -> Result<PathBuf> {
    if let Some(path) = recovery::retry(base, full)? {
        return Ok(path);
    }
    let record = root_record(&slot::existing(base, full)?.ok_or("missing slot")?, full)?;
    if !record.selected {
        return Err("root needs explicit selection".into());
    }
    Ok(record.binding()?.path)
}

fn root_record(slot: &fs::File, full: bool) -> Result<Record> {
    let index = Index::open(Catalog::new(slot)?)?;
    let record: Record =
        serde_json::from_str(&index.load_metas()?.payload.ok_or("missing snapshot")?)?;
    if record.content != full {
        return Err("wrong slot".into());
    }
    Ok(record)
}

/// # Errors: refuses unmarked slots and malformed catalog records.
pub(super) fn disk_usage(
    guard: &IndexLock,
    cancel: &impl Fn() -> bool,
) -> Result<std::collections::BTreeMap<PathBuf, u64>> {
    let mut usage = std::collections::BTreeMap::<PathBuf, u64>::new();
    for full in [false, true] {
        if cancel() {
            return Err(SearchError::Cancelled);
        }
        let Some(slot) = slot::existing(&guard.0, full)? else {
            continue;
        };
        let total = usage.entry(stored_root(&slot, full)?).or_default();
        let files = slot::files_until(&slot, cancel)
            .map_err(|error| if cancel() { SearchError::Cancelled } else { error.into() })?;
        for (_, meta) in files {
            if cancel() {
                return Err(SearchError::Cancelled);
            }
            *total = total.saturating_add(meta.len());
        }
    }
    Ok(usage)
}
fn stored_root(base: &fs::File, full: bool) -> Result<PathBuf> {
    let root = PathBuf::from(std::ffi::OsString::from_vec(root_record(base, full)?.root));
    if !root.is_absolute() {
        return Err("invalid stored root".into());
    }
    Ok(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    mod reader_rss {
        //! Read every stored payload in a fresh process, with an opt-in large disk fixture.
        use super::*;
        use std::process::Command;

        #[derive(Clone, Copy)]
        struct Fixture {
            groups: u32,
            rows: u32,
            report: &'static str,
        }

        const SMALL: Fixture = Fixture { groups: 2, rows: 16, report: "catalog_reader_small" };
        const FULL: Fixture = Fixture { groups: 10, rows: 10_000, report: "catalog_reader_rss" };
        const MAX_INDEX: u64 = 192 * 1024 * 1024;
        const CHILD: &str = "HICS_FM_CATALOG_RSS_CHILD";
        const TEST: &str = "durable::tests::reader_rss::large_catalog";

        fn status_kib(key: &str) -> Result<u64> {
            let status = fs::read_to_string("/proc/self/status")?;
            let value =
                status.lines().find_map(|line| line.strip_prefix(key)).ok_or("missing RSS")?;
            value
                .trim()
                .strip_suffix(" kB")
                .ok_or("RSS units")?
                .parse()
                .map_err(|_| "invalid RSS".into())
        }

        // Fixed, poorly compressible stored bytes keep the index large without
        // creating source files. Reconstruct them in the reader to validate each hit.
        fn payload(id: u32) -> [u8; 1024] {
            let mut state = u64::from(id) + 1;
            let mut data = [0; 1024];
            for chunk in data.as_chunks_mut::<8>().0 {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                chunk.copy_from_slice(&state.to_le_bytes());
            }
            data
        }

        fn build_fixture(parent: &fs::File, fixture: Fixture) -> Result<u64> {
            let dir = slot::create(parent, false)?;
            let fields = schema();
            let group = fields.get_field("parent")?;
            let key = fields.get_field("file_key")?;
            let listing = fields.get_field("listing")?;
            let name = fields.get_field("name_ngram")?;
            let index = Index::create(Catalog::new(&dir)?, fields, Default::default())?;
            index.tokenizers().register("name_ngram", NgramTokenizer::all_ngrams(1, 3)?);
            let mut writer = index.writer_with_num_threads::<TantivyDocument>(1, 20_000_000)?;
            // Keep committed segments separate: no transient second copy while merging.
            writer.set_merge_policy(Box::new(tantivy::merge_policy::NoMergePolicy));
            for id in 0..fixture.groups * fixture.rows {
                let mut doc = TantivyDocument::default();
                doc.add_bytes(group, &(id / fixture.rows).to_le_bytes());
                doc.add_bytes(key, &id.to_le_bytes());
                doc.add_bytes(listing, &payload(id));
                doc.add_text(name, format!("item-{id:06}"));
                writer.add_document(doc)?;
                if (id + 1) % fixture.rows == 0 {
                    writer.commit()?;
                    if slot::bytes(&dir)? > MAX_INDEX {
                        return Err("catalog fixture exceeded size limit".into());
                    }
                }
            }
            writer.wait_merging_threads()?;
            slot::bytes(&dir).map_err(Into::into)
        }

        fn measure(parent: &fs::File, fixture: Fixture) -> Result<()> {
            let documents = fixture.groups * fixture.rows;
            let dir = slot::existing(parent, false)?.ok_or("missing fixture")?;
            let bytes = slot::bytes(&dir)?;
            if bytes == 0 || bytes > MAX_INDEX {
                return Err("unexpected catalog size".into());
            }
            let baseline = status_kib("VmRSS:")?;
            let peak_before = status_kib("VmHWM:")?;
            let index = Index::open(Catalog::new(&dir)?)?;
            let fields = index.schema();
            let group = fields.get_field("parent")?;
            let key = fields.get_field("file_key")?;
            let listing = fields.get_field("listing")?;
            let reader =
                index.reader_builder().reload_policy(tantivy::ReloadPolicy::Manual).try_into()?;
            let searcher = reader.searcher();
            assert_eq!(searcher.num_docs(), u64::from(documents));
            let opened = status_kib("VmRSS:")?;
            let mut seen = vec![false; usize::try_from(documents)?];
            for bucket in 0..fixture.groups {
                let term = Term::from_field_bytes(group, &bucket.to_le_bytes());
                let query = TermQuery::new(term, IndexRecordOption::Basic);
                let rows = usize::try_from(fixture.rows)?;
                let hits =
                    searcher.search(&query, &TopDocs::with_limit(rows + 1).order_by_score())?;
                assert_eq!(hits.len(), rows);
                for (_, address) in hits {
                    let doc: TantivyDocument = searcher.doc(address)?;
                    let raw = doc.get_first(key).and_then(|v| v.as_bytes()).ok_or("missing key")?;
                    let id = u32::from_le_bytes(raw.try_into().map_err(|_| "invalid key")?);
                    assert_eq!(id / fixture.rows, bucket);
                    assert!(
                        !std::mem::replace(&mut seen[usize::try_from(id)?], true),
                        "duplicate hit"
                    );
                    let data =
                        doc.get_first(listing).and_then(|v| v.as_bytes()).ok_or("missing data")?;
                    if data != payload(id) {
                        return Err("wrong stored bytes".into());
                    }
                }
            }
            assert!(seen.iter().all(|hit| *hit), "incomplete result set");
            let end = status_kib("VmRSS:")?;
            let peak = status_kib("VmHWM:")?;
            let segments = searcher.segment_readers().len();
            assert!(segments >= usize::try_from(fixture.groups)?, "missing committed segments");
            if fixture.groups == SMALL.groups {
                assert_eq!(segments, usize::try_from(SMALL.groups)?);
            }
            let report = fixture.report;
            println!(
                "\n{report} docs={documents} bytes={bytes} segments={segments} baseline_kib={baseline} \
                 opened_kib={opened} end_kib={end} peak_before_kib={peak_before} peak_kib={peak}"
            );
            Ok(())
        }

        #[test]
        fn large_catalog() -> Result<()> {
            let base = std::path::absolute(env::temp_dir())?;
            let fixture = match env::var_os("HICS_FM_CATALOG_RSS_FULL").as_deref() {
                None => SMALL,
                Some(value) if value == "1" => {
                    let disk = state_directory(&base, false)?;
                    if !matches!(
                        rustix::fs::fstatfs(&disk)?.f_type,
                        libc::BTRFS_SUPER_MAGIC | libc::EXT4_SUPER_MAGIC | libc::XFS_SUPER_MAGIC
                    ) {
                        return Err("catalog measurement requires a local disk".into());
                    }
                    FULL
                },
                Some(_) => return Err("set HICS_FM_CATALOG_RSS_FULL=1 or unset it".into()),
            };
            if let Some(path) = env::var_os(CHILD) {
                let path = PathBuf::from(path);
                if path.parent() != Some(base.as_path()) {
                    return Err("invalid measurement directory".into());
                }
                return measure(&state_directory(&path, false)?, fixture);
            }
            let temp = tempfile::Builder::new()
                .prefix("catalog-rss-")
                .permissions(fs::Permissions::from_mode(0o700))
                .tempdir_in(base)?;
            let bytes = build_fixture(&state_directory(temp.path(), false)?, fixture)?;
            if bytes == 0 || bytes > MAX_INDEX {
                return Err("unexpected finished index size".into());
            }
            let result = Command::new(env::current_exe()?)
                .args(["--exact", TEST, "--nocapture"])
                .env(CHILD, temp.path())
                .output()?;
            let stdout = String::from_utf8_lossy(&result.stdout);
            assert!(result.status.success(), "{result:?}");
            let marker =
                format!("{} docs={} bytes={bytes} ", fixture.report, fixture.groups * fixture.rows);
            let report =
                stdout.lines().find(|line| line.starts_with(&marker)).ok_or("no reader report")?;
            temp.close()?;
            println!("\n{report}");
            Ok(())
        }
    }

    #[test]
    fn quota_recovery_and_purge_stay_with_owner_after_cache_swap() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("original");
        let cache = temp.path().join("cache");
        let saved = temp.path().join("saved");
        let other = temp.path().join("replacement");
        for path in [&root, &cache, &other] {
            fs::create_dir(path)?;
        }
        drop(obtain(&root, &cache, false, false, false, &|| false)?);
        let lock = exclusive(&cache)?;
        let usage = disk_usage(&lock, &|| false)?;
        assert!(usage.contains_key(&root), "missing original usage");
        fs::rename(&cache, &saved)?;
        fs::create_dir(&cache)?;
        drop(obtain(&other, &cache, false, false, false, &|| false)?);
        let replacement = exclusive(&cache)?;
        let intact = disk_usage(&replacement, &|| false)?;
        assert!(intact.contains_key(&other), "missing replacement usage");
        assert_eq!(disk_usage(&lock, &|| false)?, usage);
        recovery::save(&lock.0, false, &Scope::exact(&root)?, "error")?;
        recovery::save(&replacement.0, false, &Scope::exact(&other)?, "pending")?;
        assert_eq!(previous_at(&lock.0, false)?, root);
        assert!(!quota::enforce(false, false, 0, &lock)?, "quota retained the old generation");
        assert_eq!(recovery::retry(&lock.0, false)?, None);
        let stage = saved.join(".catalog-123");
        fs::create_dir(&stage)?;
        fs::write(stage.join(MARK), b"")?;
        let unrelated = saved.join(".catalog-foreign");
        fs::create_dir(&unrelated)?;
        fs::write(unrelated.join("keep"), b"private")?;
        fs::create_dir(cache.join(".catalog-123"))?;
        fs::write(cache.join(".catalog-123").join(MARK), b"")?;
        purge(&lock)?;
        assert_eq!(fs::read(unrelated.join("keep"))?, b"private");
        assert_eq!(fs::read_dir(&saved)?.count(), 1);
        assert_eq!(disk_usage(&replacement, &|| false)?, intact);
        assert_eq!(recovery::retry(&replacement.0, false)?, Some(other));
        assert_eq!(fs::read(cache.join(".catalog-123").join(MARK))?, b"");
        Ok(())
    }
    mod boundaries {
        //! boundaries module for durable.
        use super::super::*;
        use std::os::unix::fs::symlink;

        fn query(root: &Path, cache: &Path, full: bool, respect: bool) -> Result<Json> {
            let text = if full { "content:scopeword" } else { "scopeword" };
            Ok(serde_json::from_str(&run(root, text, Some(cache), respect, || false)?)?)
        }

        fn count(value: &Json) -> Option<usize> {
            value["rows"].as_array().map(Vec::len)
        }

        #[test]
        fn newly_inherited_ignore_restricts_both_slots() -> Result<()> {
            let outer = tempfile::tempdir()?;
            let cache = tempfile::tempdir()?;
            let root = outer.path().join("selected");
            fs::create_dir(&root)?;
            fs::write(root.join("scopeword.txt"), b"scopeword")?;
            for full in [false, true] {
                assert_eq!(count(&query(&root, cache.path(), full, true)?), Some(1));
            }
            let rule = outer.path().join(".gitignore");
            fs::write(&rule, b"scopeword.txt\n")?;
            let fresh: Json =
                serde_json::from_str(&run(&root, "scopeword", None, true, || false)?)?;
            assert_eq!(count(&fresh), Some(0));
            for full in [false, true] {
                assert_eq!(count(&query(&root, cache.path(), full, true)?), Some(0));
            }
            fs::remove_file(rule)?;
            for full in [false, true] {
                assert_eq!(count(&query(&root, cache.path(), full, true)?), Some(1));
            }
            Ok(())
        }

        #[test]
        fn swapped_directory_cannot_receive_watches() -> Result<()> {
            let root = tempfile::tempdir()?;
            let cache = tempfile::tempdir()?;
            let dir = root.path().join("folder");
            fs::create_dir(&dir)?;
            fs::write(dir.join("scopeword.txt"), b"file")?;
            query(root.path(), cache.path(), false, true)?;
            fs::rename(&dir, root.path().join("away"))?;
            fs::create_dir(&dir)?;
            assert!(
                Changes::attach(cache.path(), false, &|| false).is_err(),
                "attached to another directory with the same name"
            );
            Ok(())
        }

        #[test]
        fn intermediate_redirect_cannot_authorize_refresh() -> Result<()> {
            let root = tempfile::tempdir()?;
            let cache = tempfile::tempdir()?;
            let dir = root.path().join("inner");
            fs::create_dir_all(dir.join("leaf"))?;
            fs::write(dir.join("leaf/scopeword"), b"scopeword")?;
            assert_eq!(count(&query(root.path(), cache.path(), false, true)?), Some(1));
            let other = tempfile::tempdir()?;
            fs::rename(&dir, other.path().join("outside"))?;
            symlink(other.path().join("outside"), dir)?;
            assert!(
                Changes::attach(cache.path(), false, &|| false).is_err(),
                "followed intermediate link"
            );
            assert_eq!(count(&query(root.path(), cache.path(), false, true)?), Some(0));
            Ok(())
        }

        #[test]
        fn initially_hidden_subtree_returns_when_marker_removed() -> Result<()> {
            let root = tempfile::tempdir()?;
            let cache = tempfile::tempdir()?;
            let child = root.path().join("child");
            fs::create_dir(&child)?;
            fs::write(child.join("scopeword.txt"), b"scopeword")?;
            let marker = child.join(".hics-noindex");
            symlink("dangling", &marker)?;
            for full in [false, true] {
                assert_eq!(count(&query(root.path(), cache.path(), full, false)?), Some(0));
            }
            fs::remove_file(marker)?;
            for full in [false, true] {
                assert_eq!(count(&query(root.path(), cache.path(), full, false)?), Some(1));
            }
            Ok(())
        }

        #[test]
        fn ancestor_policy_wakes_background_without_child_event() -> Result<()> {
            let outer = tempfile::tempdir()?;
            let cache = tempfile::tempdir()?;
            let root = outer.path().join("selected");
            fs::create_dir(&root)?;
            fs::write(root.join("scopeword.txt"), b"scopeword")?;
            query(&root, cache.path(), false, true)?;
            let changes = Changes::attach(cache.path(), false, &|| false)?;
            assert!(!changes.policy_changed(), "unexpected initial invalidation");
            fs::write(outer.path().join(".ignore"), b"scopeword.txt\n")?;
            assert!(changes.policy_changed(), "new inherited ignore not detected");
            assert!(
                Changes::attach(cache.path(), false, &|| false).is_err(),
                "attached despite changed rules"
            );
            assert_eq!(count(&query(&root, cache.path(), false, true)?), Some(0));
            Ok(())
        }

        #[test]
        fn disabled_patterns_do_not_suppress_marker() -> Result<()> {
            let outer = tempfile::tempdir()?;
            let cache = tempfile::tempdir()?;
            let root = outer.path().join("selected");
            fs::create_dir(&root)?;
            fs::write(root.join("scopeword.txt"), b"scopeword")?;
            query(&root, cache.path(), false, false)?;
            let changes = Changes::attach(cache.path(), false, &|| false)?;
            fs::write(outer.path().join(".gitignore"), b"*")?;
            assert!(!changes.policy_changed(), "disabled optional rules woke the worker");
            symlink("missing", outer.path().join(".hics-noindex"))?;
            assert!(changes.policy_changed(), "mandatory marker did not wake worker");
            assert_eq!(count(&query(&root, cache.path(), false, false)?), Some(0));
            Ok(())
        }

        #[test]
        fn replacement_is_a_rebuild_even_with_same_children() -> Result<()> {
            let root = tempfile::tempdir()?;
            let cache = tempfile::tempdir()?;
            let old = tempfile::tempdir()?;
            let dir = root.path().join("child");
            fs::create_dir(&dir)?;
            fs::write(dir.join("scopeword.txt"), b"scopeword")?;
            query(root.path(), cache.path(), false, true)?;
            fs::rename(&dir, old.path().join("old"))?;
            fs::create_dir(&dir)?;
            fs::write(dir.join("scopeword.txt"), b"other")?;
            let report = query(root.path(), cache.path(), false, true)?;
            assert_eq!(report["reused"], false);
            assert_eq!(count(&report), Some(1));
            Ok(())
        }

        #[test]
        fn removed_marker_wakes_worker_without_watching_private_tree() -> Result<()> {
            let root = tempfile::tempdir()?;
            let cache = tempfile::tempdir()?;
            let child = root.path().join("private");
            fs::create_dir(&child)?;
            let marker = child.join(".hics-noindex");
            fs::write(&marker, b"")?;
            fs::write(child.join("scopeword.txt"), b"scopeword")?;
            assert_eq!(count(&query(root.path(), cache.path(), false, true)?), Some(0));
            let record = root_record(&fs::File::open(cache.path().join("catalog-v3"))?, false)?;
            assert!(!record.dirs.contains(child.as_os_str().as_bytes()), "private folder enrolled");
            assert_eq!(record.markers.len(), 1);
            assert_eq!(record.entries, 1);
            let changes = Changes::attach(cache.path(), false, &|| false)?;
            assert!(!changes.policy_changed(), "intact marker invalidated");
            fs::remove_file(marker)?;
            assert!(changes.policy_changed(), "marker removal did not wake worker");
            Ok(())
        }

        #[test]
        fn renamed_subtree_keeps_only_new_paths() -> Result<()> {
            let root = tempfile::tempdir()?;
            let cache = tempfile::tempdir()?;
            let from = root.path().join("from");
            let to = root.path().join("to");
            fs::create_dir_all(from.join("deep"))?;
            fs::write(from.join("deep/scopeword.txt"), b"scopeword")?;
            for full in [false, true] {
                assert_eq!(count(&query(root.path(), cache.path(), full, true)?), Some(1));
            }
            fs::rename(from, &to)?;
            for full in [false, true] {
                let result = query(root.path(), cache.path(), full, true)?;
                assert_eq!(count(&result), Some(1));
                let rows = result["rows"].to_string();
                assert!(
                    rows.contains("/to/deep/") && !rows.contains("/from/"),
                    "stale row after rename: {rows}"
                );
            }
            Ok(())
        }

        #[test]
        fn missing_policy_history_cannot_resume() -> Result<()> {
            let root = tempfile::tempdir()?;
            let cache = tempfile::tempdir()?;
            fs::write(root.path().join("scopeword"), b"file")?;
            query(root.path(), cache.path(), false, true)?;
            let current = root_record(&fs::File::open(cache.path().join("catalog-v3"))?, false)?;
            let mut payload = serde_json::to_value(&current)?;
            payload.as_object_mut().ok_or("missing object")?.remove("inherited");
            let old: Record = serde_json::from_value(payload)?;
            assert!(
                !old.valid(&current),
                "legacy checkpoint accepted despite unknown ancestor rules"
            );
            assert!(current.valid(&current), "positive control cannot reuse current checkpoint");
            Ok(())
        }
    }

    #[test]
    fn lost_events_invalidate_only_the_affected_generation() -> Result<()> {
        use notify::{Event, EventKind, event::Flag};
        let root = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        fs::write(root.path().join("entry"), b"data")?;
        let scan = || obtain(root.path(), cache.path(), false, false, false, &|| false);
        assert!(!scan()?.reused, "cold index generation unexpectedly reused");
        let slot = fs::File::open(cache.path().join("catalog-v3"))?;
        assert!(
            !needs_wake(&slot, Ok(Event::new(EventKind::Access(notify::event::AccessKind::Any)))),
            "access-only event invalidated the index"
        );
        assert!(scan()?.reused, "access-only event prevented index reuse");
        for event in [
            Ok(Event::new(EventKind::Other).set_flag(Flag::Rescan)),
            Err(notify::Error::generic("queue lost")),
        ] {
            let current = fs::File::open(cache.path().join("catalog-v3"))?;
            assert!(
                needs_wake(&current, event),
                "lost events failed to wake the current generation"
            );
            assert!(!scan()?.reused, "invalidated generation was reused after lost events");
            assert!(scan()?.reused, "rebuilt index was not reusable");
        }
        Ok(())
    }

    #[test]
    fn inherited_descriptor_does_not_extend_completed_index_transaction() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let guard = exclusive(dir.path())?;
        // A concurrent process launch can inherit the open description until exec.
        let inherited = guard.0.try_clone()?;
        assert!(
            exclusive(dir.path()).is_err(),
            "an active transaction must exclude a second writer"
        );
        drop(guard);
        let next = exclusive(dir.path())?;
        drop(inherited);
        assert!(
            exclusive(dir.path()).is_err(),
            "closing an old descriptor must not unlock a new transaction"
        );
        drop(next);
        Ok(())
    }

    #[test]
    fn explicit_scope_survives_disconnect_without_widening() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let cache = tmp.path().join("cache");
        let a = tmp.path().join("one");
        let b = tmp.path().join("two");
        for path in [&cache, &a, &b] {
            fs::create_dir(path)?;
        }
        let scan = |root: &Path, bg| obtain(root, &cache, true, false, bg, &|| false);
        assert!(scan(tmp.path(), true).is_err(), "startup must not implicitly scan HOME");
        drop(scan(&a, false)?);
        fs::rename(&a, tmp.path().join("offline"))?;
        assert!(scan(tmp.path(), true).is_err(), "missing root widened the scope");
        fs::rename(tmp.path().join("offline"), &a)?;
        drop(scan(&a, true)?);
        drop(scan(&b, false)?);
        assert!(scan(&a, true).is_err(), "late background task replaced selection");
        assert_eq!(previous_root(&cache, false)?, b, "the selected root must survive");
        assert!(previous_root(&cache, true).is_err(), "name search authorized content scan");
        Ok(())
    }
}
