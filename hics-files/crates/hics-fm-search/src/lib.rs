//! Local, cancellable filename search. File contents never enter the name index.
use hics_fm_core::{EntryName, Uri};
use ignore::WalkBuilder;
use serde_json::{Value as Json, json};
use std::{
    env, fs,
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    },
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};
use tantivy::{
    Index, TantivyDocument, Term,
    collector::TopDocs,
    query::{BooleanQuery, Occur, Query, TermQuery},
    schema::{IndexRecordOption, STORED, Schema, TextFieldIndexing, TextOptions, Value},
    tokenizer::NgramTokenizer,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const MAX_ROWS: usize = 10_000;
const MAX_DOCS: usize = 2_000_000;
const VERSION: u64 = 1;
struct Snapshot {
    root: PathBuf,
    dirs: Vec<(PathBuf, (u64, i64, i64))>,
    rules: Vec<(PathBuf, (u64, i64, i64))>,
    index: Index,
    _directory: tempfile::TempDir,
    partial: bool,
    respect_ignore: bool,
}
static ACTIVE: Mutex<Option<Snapshot>> = Mutex::new(None);
fn stamp(m: &fs::Metadata) -> (u64, i64, i64) {
    (m.ino(), m.ctime(), m.ctime_nsec())
}
fn folded(s: &str) -> Result<String> {
    Ok(hics_fm_unicode::prepare(s)?.folded)
}
fn display(path: &Path) -> Result<String> {
    Ok(EntryName::new(path.file_name().ok_or("missing name")?.as_bytes().to_vec())?
        .display_one_line()
        .into_owned())
}
fn settings() -> Result<(bool, bool)> {
    let home = PathBuf::from(env::var_os("HOME").ok_or("HOME unavailable")?);
    let cfg = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".config"))
        .join("hics-fm/config.toml");
    let text = match fs::metadata(&cfg) {
        Ok(m) if m.is_file() && m.len() <= 1024 * 1024 => fs::read_to_string(cfg)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((true, true)),
        _ => return Err("invalid config".into()),
    };
    let doc = text.parse::<toml_edit::DocumentMut>()?;
    let search = doc.get("search");
    let enabled = search
        .and_then(|s| s.get("index"))
        .and_then(|i| i.get("enabled"))
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let ignore =
        search.and_then(|s| s.get("respect_gitignore")).and_then(|v| v.as_bool()).unwrap_or(true);
    Ok((enabled, ignore))
}
fn private_cache() -> Result<PathBuf> {
    let base = env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".cache"));
    if !base.is_absolute() {
        return Err("invalid cache".into());
    }
    let path = base.join("hics-fm/index");
    for dir in [base.join("hics-fm"), path.clone()] {
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
        let meta = fs::symlink_metadata(&dir)?;
        // SAFETY: geteuid reads only the effective id of this process.
        if !meta.is_dir() || meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o022 != 0 {
            return Err("unsafe cache directory".into());
        }
    }
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
    Ok(path)
}
fn allowed_root(path: &Path) -> bool {
    if path == Path::new("/") || ["/proc", "/sys", "/dev"].iter().any(|p| path.starts_with(p)) {
        return false;
    }
    let Ok(cpath) = std::ffi::CString::new(path.as_os_str().as_bytes()) else { return false };
    let mut stat = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: cpath is NUL terminated and statfs initializes stat on success.
    if unsafe { libc::statfs(cpath.as_ptr(), stat.as_mut_ptr()) } != 0 {
        return false;
    }
    // SAFETY: statfs succeeded. Only known local filesystems are eligible.
    matches!(
        unsafe { stat.assume_init() }.f_type,
        0xef53
            | 0x9123683e
            | 0x58465342
            | 0x01021994
            | 0x794c7630
            | 0x2fc12fc1
            | 0x4d44
            | 0x2011bab0
            | 0xf2f52010
    )
}
fn exclusions() -> Vec<PathBuf> {
    let mut paths: Vec<_> = ["XDG_CACHE_HOME", "XDG_RUNTIME_DIR"]
        .iter()
        .filter_map(env::var_os)
        .map(PathBuf::from)
        .collect();
    if let Some(home) = env::var_os("HOME") {
        paths.push(PathBuf::from(&home).join(".cache"));
        paths.push(PathBuf::from(home).join(".local/share/Trash"));
    }
    if let Some(data) = env::var_os("XDG_DATA_HOME") {
        paths.push(PathBuf::from(data).join("Trash"));
    }
    paths
}
fn walk(
    root: &Path,
    respect: bool,
    cancel: &impl Fn() -> bool,
    mut visit: impl FnMut(&Path, &fs::Metadata) -> Result<bool>,
) -> Result<bool> {
    let excluded = exclusions();
    if excluded.iter().any(|p| root.starts_with(p))
        || root.ancestors().any(|p| p.join(".hics-noindex").symlink_metadata().is_ok())
    {
        return Ok(true);
    }
    let start = Instant::now();
    let mut partial = false;
    let walker = WalkBuilder::new(root)
        .follow_links(false)
        .same_file_system(true)
        .max_depth(Some(32))
        .hidden(true)
        .require_git(false)
        .git_ignore(respect)
        .git_global(respect)
        .git_exclude(respect)
        .ignore(respect)
        .filter_entry(move |entry| {
            let path = entry.path();
            !excluded.iter().any(|d| path.starts_with(d))
                && !matches!(
                    entry.file_name().to_str(),
                    Some(
                        "target"
                            | "dist"
                            | "node_modules"
                            | "build"
                            | "__pycache__"
                            | ".git"
                            | ".hg"
                            | ".svn"
                            | ".venv"
                            | ".tox"
                    )
                )
                && (!entry.file_type().is_some_and(|t| t.is_dir())
                    || path.join(".hics-noindex").symlink_metadata().is_err())
        })
        .build();
    for (n, result) in walker.enumerate() {
        if cancel() {
            return Err("cancelled".into());
        }
        if n >= MAX_DOCS || start.elapsed() > Duration::from_secs(30) {
            return Ok(true);
        }
        let Ok(entry) = result else {
            partial = true;
            continue;
        };
        let Ok(meta) = entry.path().symlink_metadata() else {
            partial = true;
            continue;
        };
        if !visit(entry.path(), &meta)? {
            return Ok(true);
        }
    }
    Ok(partial)
}
fn build(root: &Path, base: &Path, respect: bool, cancel: &impl Fn() -> bool) -> Result<Snapshot> {
    let directory = tempfile::Builder::new().prefix("names-").tempdir_in(base)?;
    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700))?;
    let mut schema = Schema::builder();
    let options = TextOptions::default().set_indexing_options(
        TextFieldIndexing::default()
            .set_tokenizer("name_ngram")
            .set_index_option(IndexRecordOption::Basic),
    );
    let name = schema.add_text_field("name_ngram", options);
    let path = schema.add_bytes_field("path_bytes", STORED);
    let version = schema.add_u64_field("schema_version", STORED);
    let index = Index::create_in_dir(directory.path(), schema.build())?;
    index.tokenizers().register("name_ngram", NgramTokenizer::all_ngrams(1, 3)?);
    let mut writer = index.writer_with_num_threads::<TantivyDocument>(1, 20_000_000)?;
    // Editing an existing ignore file need not touch the parent directory.
    let mut rules = Vec::new();
    let mut remember_rules = |dir: &Path| {
        if respect {
            for name in [".gitignore", ".ignore", ".git/info/exclude"] {
                let path = dir.join(name);
                if let Ok(meta) = path.symlink_metadata() {
                    rules.push((path, stamp(&meta)));
                }
            }
        }
    };
    for ancestor in root.ancestors().skip(1) {
        remember_rules(ancestor);
    }
    let mut dirs = Vec::new();
    let partial = walk(root, respect, cancel, |p, m| {
        if m.is_dir() {
            remember_rules(p);
            dirs.push((p.to_owned(), stamp(m)));
        }
        if p != root {
            let mut doc = TantivyDocument::default();
            doc.add_text(name, folded(&display(p)?)?);
            doc.add_bytes(path, p.as_os_str().as_bytes());
            doc.add_u64(version, VERSION);
            writer.add_document(doc)?;
        }
        Ok(true)
    })?;
    if cancel() {
        return Err("cancelled".into());
    }
    writer.commit()?;
    writer.wait_merging_threads()?;
    for file in fs::read_dir(directory.path())? {
        fs::set_permissions(file?.path(), fs::Permissions::from_mode(0o600))?;
    }
    Ok(Snapshot {
        root: root.to_owned(),
        dirs,
        rules,
        index,
        _directory: directory,
        partial,
        respect_ignore: respect,
    })
}
fn hit(path: &Path, m: &fs::Metadata) -> Result<Json> {
    let parent = path.parent().ok_or("missing parent")?;
    let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
    Ok(
        json!({"name":display(path)?,"uri":uri.as_str(),"parentUri":Uri::from_absolute_bytes(parent.as_os_str().as_bytes())?.as_str(),
        "folder":parent.to_string_lossy(),"directory":m.is_dir(),"size":m.len().to_string(),
        "identity":{"deviceMajor":libc::major(m.dev()),"deviceMinor":libc::minor(m.dev()),"inode":m.ino().to_string(),"mount":null,"birth":null}}),
    )
}
fn run(
    root: &Path,
    text: &str,
    base: Option<&Path>,
    respect: bool,
    cancel: impl Fn() -> bool,
) -> Result<String> {
    let needle = folded(text.trim())?;
    if needle.is_empty() || needle.len() > 4096 {
        return Err("invalid query".into());
    }
    let mut rows = Vec::new();
    let mut partial;
    let mut reused = false;
    if let Some(cache) = base {
        let mut active = ACTIVE.lock().map_err(|_| "index unavailable")?;
        reused = active.as_ref().is_some_and(|s| {
            s.root == root
                && s.respect_ignore == respect
                && !s.partial
                && !s.dirs.is_empty()
                && root.ancestors().all(|p| p.join(".hics-noindex").symlink_metadata().is_err())
                && s.rules.iter().all(|(p, expected)| {
                    !cancel() && p.symlink_metadata().is_ok_and(|m| stamp(&m) == *expected)
                })
                && s.dirs.iter().all(|(p, expected)| {
                    !cancel()
                        && p.symlink_metadata().is_ok_and(|m| m.is_dir() && stamp(&m) == *expected)
                })
        });
        if cancel() {
            return Err("cancelled".into());
        }
        if !reused {
            *active = Some(build(root, cache, respect, &cancel)?);
        }
        let snap = active.as_ref().ok_or("missing snapshot")?;
        let schema = snap.index.schema();
        let name = schema.get_field("name_ngram")?;
        let path = schema.get_field("path_bytes")?;
        let reader = snap.index.reader()?;
        let searcher = reader.searcher();
        let chars: Vec<char> = needle.chars().collect();
        let terms: Vec<(Occur, Box<dyn Query>)> = chars
            .windows(chars.len().min(3))
            .take(64)
            .map(|w| {
                let term = Term::from_field_text(name, &w.iter().collect::<String>());
                (
                    Occur::Must,
                    Box::new(TermQuery::new(term, IndexRecordOption::Basic)) as Box<dyn Query>,
                )
            })
            .collect();
        let docs =
            searcher.search(&BooleanQuery::new(terms), &TopDocs::with_limit(MAX_ROWS + 1))?;
        partial = snap.partial || docs.len() > MAX_ROWS;
        for (_, address) in docs.into_iter().take(MAX_ROWS) {
            if cancel() {
                return Err("cancelled".into());
            }
            let doc: TantivyDocument = searcher.doc(address)?;
            let bytes = doc.get_first(path).and_then(|v| v.as_bytes()).ok_or("missing path")?;
            let p = Path::new(std::ffi::OsStr::from_bytes(bytes));
            if !p.starts_with(root) || !folded(&display(p)?)?.contains(&needle) {
                continue;
            }
            if let Ok(m) = p.symlink_metadata() {
                rows.push(hit(p, &m)?);
            } else {
                partial = true;
            }
        }
    } else {
        partial = walk(root, respect, &cancel, |p, m| {
            if p != root && folded(&display(p)?)?.contains(&needle) {
                rows.push(hit(p, m)?);
            }
            Ok(rows.len() < MAX_ROWS)
        })?;
    }
    rows.sort_by(|a, b| a["uri"].as_str().cmp(&b["uri"].as_str()));
    Ok(json!({"rows":rows,"partial":partial,"indexed":base.is_some(),"reused":reused}).to_string())
}
/// Release the process-owned index after GUI shutdown, on a blocking worker.
pub fn release() {
    if let Ok(mut active) = ACTIVE.lock() {
        *active = None;
    }
}

/// Run on a dedicated worker. Use a fresh traversal when explicitly requested.
pub fn search(uri: &str, text: &str, walk_only: bool, cancel: impl Fn() -> bool) -> Result<String> {
    // SAFETY: zero selects only this dedicated Linux thread.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 10);
        libc::syscall(libc::SYS_ioprio_set, 1, 0, 3 << 13);
    }
    let location = Uri::parse(uri)?;
    let root = Path::new(std::ffi::OsStr::from_bytes(location.local_bytes())).canonicalize()?;
    if !allowed_root(&root) {
        return Err("unsupported search root".into());
    }
    let (enabled, respect) = settings()?;
    if !enabled {
        *ACTIVE.lock().map_err(|_| "index unavailable")? = None;
    }
    let cache = if enabled && !walk_only { Some(private_cache()?) } else { None };
    run(&root, text, cache.as_deref(), respect, cancel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::{ffi::OsStringExt, fs::symlink};
    #[test]
    fn index_and_walk_agree_across_changes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        let root = dir.path();
        fs::create_dir(root.join("sub"))?;
        fs::write(root.join("sub/Квартальный.txt"), b"payload")?;
        fs::write(root.join(".gitignore"), "ignored/\n")?;
        for name in ["target", "ignored", "private"] {
            fs::create_dir(root.join(name))?;
            fs::write(root.join(name).join("квартальный.txt"), b"excluded")?;
        }
        fs::write(root.join("private/.hics-noindex"), b"")?;
        symlink(root.join("sub"), root.join("link"))?;
        let query = |q: &str, index: bool| -> Result<Json> {
            Ok(serde_json::from_str(&run(root, q, index.then_some(cache.path()), true, || false)?)?)
        };
        let a = query("АРТаЛ", true)?;
        assert_eq!(a["rows"].as_array().map(Vec::len), Some(1));
        assert_eq!(a["rows"], query("АРТаЛ", false)?["rows"]);
        assert_eq!(query("кв", true)?["reused"], true);
        fs::write(root.join(".gitignore"), "ignored/\nsub/\n")?;
        assert_eq!(query("кв", true)?["rows"], json!([]));
        fs::write(root.join(".gitignore"), "ignored/\n")?;
        assert_eq!(query("кв", true)?["rows"], a["rows"]);
        fs::rename(root.join("sub"), root.join("moved"))?;
        let b = query("кв", true)?;
        assert_eq!(b["reused"], false);
        assert!(b["rows"][0]["folder"].as_str().is_some_and(|s| s.ends_with("/moved")));
        fs::remove_file(root.join("moved/Квартальный.txt"))?;
        assert_eq!(query("кв", true)?["rows"], json!([]));
        fs::write(root.join(std::ffi::OsString::from_vec(b"raw-\xff".to_vec())), b"raw")?;
        assert!(query("raw", true)?["rows"][0]["uri"].as_str().is_some_and(|s| s.ends_with("%FF")));
        assert!(run(root, "raw", Some(cache.path()), true, || true).is_err());
        Ok(())
    }
}
