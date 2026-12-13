//! Only a checkpoint referenced by a committed Tantivy generation may be resumed.
use super::*;
use rustix::fs::{FlockOperation, flock};
use serde::{Deserialize, Serialize};
use std::os::unix::ffi::OsStringExt;

#[derive(Serialize, Deserialize)]
struct Record {
    version: u64,
    root: Vec<u8>,
    mount: u64,
    respect: bool,
    content: bool,
    entries: usize,
    cursor: Option<Vec<u8>>,
    stamps: Vec<(Vec<u8>, (u64, i64, i64))>,
}
impl Record {
    fn remember(&mut self, path: &Path, m: &fs::Metadata) {
        self.stamps.push((path.as_os_str().as_bytes().to_vec(), stamp(m)));
    }
    fn rules(&mut self, dir: &Path) {
        if self.respect {
            for name in [".gitignore", ".ignore", ".git/info/exclude"] {
                let p = dir.join(name);
                if let Ok(m) = p.symlink_metadata() {
                    self.remember(&p, &m);
                }
            }
        }
    }
    fn valid(&self, params: &Self, cancel: &impl Fn() -> bool) -> bool {
        self.version == VERSION
            && self.root == params.root
            && self.mount == params.mount
            && self.respect == params.respect
            && self.content == params.content
            && !self.stamps.is_empty()
            && self.entries <= MAX_DOCS
            && self.stamps.iter().all(|(p, old)| {
                let path = Path::new(std::ffi::OsStr::from_bytes(p));
                !cancel() && path.symlink_metadata().is_ok_and(|m| stamp(&m) == *old)
            })
    }
}

pub(super) fn exclusive(base: &Path) -> Result<fs::File> {
    let guard = fs::File::open(base)?;
    flock(&guard, FlockOperation::NonBlockingLockExclusive)?;
    Ok(guard)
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
    b.add_bytes_field("path_bytes", STORED);
    b.add_bytes_field("stamp", STORED);
    b.add_u64_field("schema_version", STORED);
    b.build()
}

fn reopen(dir: &Path, params: &Record, cancel: &impl Fn() -> bool) -> Result<(Index, Record)> {
    if !dir.symlink_metadata()?.is_dir() || !owned(dir) {
        return Err("unsafe index".into());
    }
    // Tantivy 0.22 reads the final eight bytes before checking the footer.
    // Reject truncated segments before any mmap or checksum inspection.
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            return Err("unexpected segment".into());
        }
        if !entry.file_name().as_bytes().starts_with(b".") && entry.metadata()?.len() < 8 {
            return Err("truncated segment".into());
        }
    }
    let index = Index::open_in_dir(dir)?;
    if index.schema() != schema() {
        return Err("schema changed".into());
    }
    let meta = index.load_metas()?;
    let payload = meta.payload.ok_or("uncommitted index")?;
    let record: Record = serde_json::from_str(&payload)?;
    if !record.valid(params, cancel) || !index.validate_checksum()?.is_empty() {
        return Err("stale index".into());
    }
    index.reader()?;
    Ok((index, record))
}

pub(super) fn purge(base: &Path) -> Result<()> {
    for slot in ["catalog-v3", "text-v3"] {
        remove_slot(&base.join(slot))?;
    }
    Ok(())
}
const MARK: &str = ".hics-index";
fn owned(dir: &Path) -> bool {
    let marker = dir.join(MARK);
    marker.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() == 0)
}
fn remove_slot(dir: &Path) -> Result<()> {
    match dir.symlink_metadata() {
        Ok(m) if m.is_dir() && owned(dir) => fs::remove_dir_all(dir)?,
        Ok(_) => return Err("unexpected cache entry".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {},
        Err(e) => return Err(e.into()),
    }
    Ok(())
}

fn commit(writer: &mut tantivy::IndexWriter, record: &Record, dir: &Path) -> Result<()> {
    let payload = serde_json::to_string(record)?;
    let mut commit = writer.prepare_commit()?;
    commit.set_payload(&payload);
    commit.commit()?;
    protect(dir)
}
fn protect(dir: &Path) -> Result<()> {
    for file in fs::read_dir(dir)? {
        let file = file?;
        if file.file_type()?.is_file() {
            let result = fs::set_permissions(file.path(), fs::Permissions::from_mode(0o600));
            if let Err(e) = result {
                if e.kind() != std::io::ErrorKind::NotFound {
                    return Err(e.into());
                }
            }
        }
    }
    Ok(())
}

pub(super) fn obtain(
    root: &Path,
    base: &Path,
    respect: bool,
    full: bool,
    cancel: &impl Fn() -> bool,
) -> Result<Snapshot> {
    let guard = exclusive(base)?;
    let dir = base.join(if full { "text-v3" } else { "catalog-v3" });
    let mount = mount_id(root).ok_or("missing root")?;
    let params = Record {
        version: VERSION,
        root: root.as_os_str().as_bytes().to_vec(),
        mount,
        respect,
        content: full,
        entries: 0,
        cursor: None,
        stamps: Vec::new(),
    };
    let allowed = !exclusions().iter().any(|p| root.starts_with(p))
        && !root.ancestors().any(|p| p.join(".hics-noindex").symlink_metadata().is_ok());
    let previous = allowed.then(|| reopen(&dir, &params, cancel).ok()).flatten();
    if cancel() {
        return Err("cancelled".into());
    }
    let reused = previous.is_some();
    let (index, mut record) = if let Some(pair) = previous {
        pair
    } else {
        remove_slot(&dir)?;
        let temp = tempfile::Builder::new().prefix(".catalog-").tempdir_in(base)?;
        fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o700))?;
        fs::File::create_new(temp.path().join(MARK))?;
        fs::rename(temp.path(), &dir)?;
        (Index::create_in_dir(&dir, schema())?, params)
    };
    index.tokenizers().register("name_ngram", NgramTokenizer::all_ngrams(1, 3)?);
    if reused && record.cursor.is_none() {
        return Ok(Snapshot {
            index,
            scan: Scan { entries: record.entries, ..Scan::default() },
            mount,
            reused: true,
            resumed: 0,
            _guard: guard,
        });
    }
    let resumed = record.entries;
    let cursor = record.cursor.take().map(|v| PathBuf::from(std::ffi::OsString::from_vec(v)));
    if !reused {
        for ancestor in root.ancestors().skip(1) {
            record.rules(ancestor);
        }
    }
    let schema = index.schema();
    let raw = schema.get_field("name_raw")?;
    let name = schema.get_field("name_ngram")?;
    let path = schema.get_field("path_bytes")?;
    let version = schema.get_field("schema_version")?;
    let body = schema.get_field("content")?;
    let identity = schema.get_field("stamp")?;
    let mut writer = index.writer_with_num_threads::<TantivyDocument>(1, 20_000_000)?;
    let root_fd = fs::File::open(root)?;
    let mut last = Instant::now();
    let mut scan = walk(root, respect, cancel, cursor.as_deref(), |p, m| {
        if m.is_dir() {
            record.rules(p);
        }
        if m.is_dir() || (full && m.is_file()) {
            record.remember(p, m);
        }
        record.entries += 1;
        if p != root {
            let mut doc = TantivyDocument::default();
            doc.add_text(raw, hex(filename(p)?));
            doc.add_text(name, folded(&display(p)?)?);
            doc.add_bytes(path, p.as_os_str().as_bytes());
            doc.add_u64(version, VERSION);
            if full {
                doc.add_bytes(identity, serde_json::to_vec(&stamp(m))?);
            }
            if full && m.is_file() {
                if let Some(text) = content::text(&root_fd, p.strip_prefix(root)?, m, cancel)? {
                    doc.add_text(body, text);
                }
            }
            writer.add_document(doc)?;
        }
        record.cursor = Some(p.as_os_str().as_bytes().to_vec());
        if record.entries % 1024 == 0 || last.elapsed() >= Duration::from_secs(4) {
            commit(&mut writer, &record, &dir)?;
            last = Instant::now();
        }
        Ok(record.entries < MAX_DOCS)
    })?;
    if cancel() {
        return Err("cancelled".into());
    }
    scan.entries = record.entries;
    if !scan.limited {
        record.cursor = None;
    }
    if scan.excluded || scan.errors > 0 || record.entries >= MAX_DOCS {
        record.version = 0;
    }
    commit(&mut writer, &record, &dir)?;
    writer.wait_merging_threads()?;
    protect(&dir)?;
    Ok(Snapshot { index, scan, mount, reused: false, resumed, _guard: guard })
}
