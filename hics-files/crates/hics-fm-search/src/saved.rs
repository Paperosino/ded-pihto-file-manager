//! Saved local searches. Reading definitions never executes a query or visits a scope.
use hics_fm_core::Uri;
use rustix::fs::{FlockOperation, flock};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};
use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, value};

const MAX: u64 = 1024 * 1024;
type Result<T> = super::Result<T>;

/// Persisted query and display metadata. Scope is an absolute subtree, never a command.
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SavedSearch {
    /// Stable identifier independent of display name.
    pub id: String,
    /// User-visible title.
    pub name: String,
    /// Raw query as accepted by the search engine.
    pub query: String,
    /// Subtree location.
    pub scope: String,
    /// Symbolic icon.
    pub icon: String,
    /// User preference for the places sidebar.
    pub show_in_places: bool,
}
impl SavedSearch {
    /// # Errors: returns an error when the operation fails.
    /// Validate the local scope without filesystem access.
    pub fn location(&self) -> Result<Uri> {
        let raw = self.scope.strip_prefix("subtree:").ok_or("expected subtree scope")?;
        if raw.split('/').any(|s| matches!(s, "." | "..")) || raw == "/" {
            return Err("invalid scope".into());
        }
        Ok(Uri::from_absolute_bytes(raw.as_bytes())?)
    }
    fn parse(t: &Table) -> Result<Self> {
        let get = |key: &str| -> Result<String> {
            let v = t.get(key).and_then(Item::as_str).ok_or("missing saved search field")?;
            if v.trim().is_empty() || v.len() > 4096 || v.chars().any(char::is_control) {
                return Err("invalid saved search field".into());
            }
            Ok(v.to_owned())
        };
        let row = Self {
            id: get("id")?,
            name: get("name")?,
            query: get("query")?,
            scope: get("scope")?,
            icon: get("icon")?,
            show_in_places: t
                .get("show_in_places")
                .and_then(Item::as_bool)
                .ok_or("missing visibility")?,
        };
        row.location()?;
        if row.name.len() > 256 || !valid_identifier(&row.icon) || !valid_identifier(&row.id) {
            return Err("invalid saved search identifier, name or icon".into());
        }
        Ok(row)
    }
    fn table(&self) -> Table {
        let mut t = Table::new();
        for (k, v) in [
            ("id", &self.id),
            ("name", &self.name),
            ("query", &self.query),
            ("scope", &self.scope),
            ("icon", &self.icon),
        ] {
            t.insert(k, value(v.as_str()));
        }
        t.insert("show_in_places", value(self.show_in_places));
        t
    }
    /// Export one record as portable TOML.
    pub fn export(&self) -> String {
        let mut doc = DocumentMut::new();
        let mut rows = ArrayOfTables::new();
        rows.push(self.table());
        doc.as_table_mut().insert("search", Item::ArrayOfTables(rows));
        doc.to_string()
    }
}

fn valid_identifier(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
}

/// Address a saved search in the active profile without embedding its query or root.
///
/// # Errors
/// Rejects identifiers outside the saved-search schema.
pub fn saved_uri(id: &str) -> Result<Uri> {
    if !valid_identifier(id) {
        return Err("invalid saved search identifier".into());
    }
    Ok(Uri::parse(&format!("search:///.hics-saved/{}", crate::hex(id.as_bytes())))?)
}

/// Decode only canonical sidebar addresses. Portable queries use ordinary absolute paths.
#[must_use]
pub fn saved_id(uri: &Uri) -> Option<String> {
    let encoded = uri.as_str().strip_prefix("search:///.hics-saved/")?;
    if encoded.len() > 256 || encoded.len() % 2 != 0 || !encoded.is_ascii() {
        return None;
    }
    let bytes = encoded
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect::<Option<Vec<_>>>()?;
    let id = String::from_utf8(bytes).ok()?;
    (valid_identifier(&id) && crate::hex(id.as_bytes()) == encoded).then_some(id)
}

/// Load a portable definition through the supervised file backend.
/// # Errors
/// Returns I/O, cancellation, deadline or definition validation errors.
pub async fn portable_checked(
    path: &Path,
    cx: hics_fm_vfs::OpContext,
) -> std::result::Result<SavedSearch, hics_fm_vfs::VfsError> {
    let bytes = definition(path, cx.child()).await?;
    hics_fm_vfs::blocking::run(cx, move |_| decode(&bytes, None)).await
}

pub(super) async fn definition(
    path: &Path,
    mut cx: hics_fm_vfs::OpContext,
) -> std::result::Result<Vec<u8>, hics_fm_vfs::VfsError> {
    use hics_fm_vfs::{VfsBackend, VfsError};
    use std::os::unix::ffi::OsStrExt;
    cx.check()?;
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    cx.deadline = Some(cx.deadline.map_or(until, |d| d.min(until)));
    let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())
        .map_err(|e| VfsError::InvalidInput(e.to_string()))?;
    let file = hics_fm_backend_local::LocalBackend.open_read(&uri, cx.child()).await?;
    let mut bytes = Vec::new();
    loop {
        let offset = bytes.len() as u64;
        if offset > MAX {
            return Err(VfsError::InvalidInput("saved searches exceed size limit".into()));
        }
        let count = u32::try_from((MAX + 1 - offset).min(MAX))
            .map_err(|_| VfsError::InvalidInput("invalid search size".into()))?;
        let chunk = file.read_at(offset, count, cx.child()).await?;
        if chunk.is_empty() {
            return Ok(bytes);
        }
        bytes.extend(chunk);
    }
}

pub(super) fn decode(
    bytes: &[u8],
    sidebar: Option<(&str, &Uri)>,
) -> std::result::Result<SavedSearch, hics_fm_vfs::VfsError> {
    use hics_fm_vfs::VfsError;
    let invalid = || VfsError::InvalidInput("invalid saved search TOML".into());
    let doc = std::str::from_utf8(bytes).map_err(|_| invalid())?.parse().map_err(|_| invalid())?;
    let mut entries = rows(&doc).map_err(|e| VfsError::InvalidInput(e.to_string()))?;
    if let Some((id, uri)) = sidebar {
        return entries
            .into_iter()
            .find(|row| row.id == id && row.show_in_places)
            .ok_or_else(|| VfsError::NotFound { uri: uri.clone() });
    }
    if entries.len() != 1 {
        return Err(VfsError::InvalidInput("expected one saved search".into()));
    }
    entries.pop().ok_or_else(invalid)
}

fn read(path: &Path) -> Result<DocumentMut> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err("expected regular saved search file".into());
    }
    let mut text = String::new();
    file.take(MAX + 1).read_to_string(&mut text)?;
    if text.len() as u64 > MAX {
        return Err("saved searches exceed size limit".into());
    }
    text.parse().map_err(|_| "invalid saved search TOML".into())
}
fn load(dir: &Path) -> Result<DocumentMut> {
    match read(&dir.join("searches.toml")) {
        Err(super::SearchError::Io(e)) if e.kind() == io::ErrorKind::NotFound => {
            Ok(DocumentMut::new())
        },
        other => other,
    }
}
fn rows(doc: &DocumentMut) -> Result<Vec<SavedSearch>> {
    rows_until(doc, &|| false)
}
fn rows_until(doc: &DocumentMut, cancel: &impl Fn() -> bool) -> Result<Vec<SavedSearch>> {
    let Some(item) = doc.get("search") else { return Ok(Vec::new()) };
    let tables = item.as_array_of_tables().ok_or("invalid search list")?;
    if tables.len() > 500 {
        return Err("too many searches".into());
    }
    let mut ids = std::collections::BTreeSet::new();
    let mut result = Vec::new();
    for t in tables {
        crate::checkpoint(cancel)?;
        let row = SavedSearch::parse(t)?;
        if !ids.insert(row.id.clone()) {
            return Err("duplicate saved search ID".into());
        }
        result.push(row);
    }
    Ok(result)
}
/// # Errors: returns an error when the operation fails.
/// Read saved search metadata without starting the index.
pub fn list(paths: &super::SearchPaths) -> Result<Vec<SavedSearch>> {
    rows(&load(&paths.config.join("hics-fm"))?)
}
/// # Errors: returns an error when the operation fails.
/// Read one portable definition. Callers must explicitly request execution.
pub fn portable(path: &Path) -> Result<SavedSearch> {
    let mut entries = rows(&read(path)?)?;
    if entries.len() != 1 {
        return Err("expected one saved search".into());
    }
    entries.pop().ok_or_else(|| "missing search".into())
}
/// # Errors: returns an error when the operation fails.
/// Add a validated definition or remove a single ID under a directory lock.
pub fn update(paths: &super::SearchPaths, id: &str, add: Option<&SavedSearch>) -> Result<()> {
    update_until(paths, id, add, || false)
}

/// Stop before publication while keeping any committed update visible.
///
/// # Errors
/// Returns cancellation, invalid definition, lock or persistence errors.
pub fn update_until(
    paths: &super::SearchPaths,
    id: &str,
    add: Option<&SavedSearch>,
    cancel: impl Fn() -> bool,
) -> Result<()> {
    publish(paths, id, add, None, cancel)
}

/// Replace, duplicate (new ID) or remove the displayed definition atomically.
/// # Errors
/// Reject stale editor state, invalid data, cancellation and persistence failures.
pub fn edit_until(
    paths: &super::SearchPaths,
    displayed: &SavedSearch,
    replacement: Option<&SavedSearch>,
    cancel: impl Fn() -> bool,
) -> Result<()> {
    let id = replacement.unwrap_or(displayed).id.as_str();
    publish(paths, id, replacement, Some(displayed), cancel)
}

fn publish(
    paths: &super::SearchPaths,
    id: &str,
    add: Option<&SavedSearch>,
    displayed: Option<&SavedSearch>,
    cancel: impl Fn() -> bool,
) -> Result<()> {
    crate::checkpoint(&cancel)?;
    let dir = paths.config.join("hics-fm");
    if add.is_some() {
        fs::create_dir_all(&dir)?;
    }
    if !dir.symlink_metadata()?.is_dir() {
        return Err("invalid saved search directory".into());
    }
    let guard = File::open(&dir)?;
    flock(&guard, FlockOperation::NonBlockingLockExclusive)?;
    crate::checkpoint(&cancel)?;
    let mut doc = load(&dir)?;
    crate::checkpoint(&cancel)?;
    let existing = rows_until(&doc, &cancel)?;
    if displayed.is_some_and(|row| !existing.contains(row)) {
        return Err("saved search changed since opening".into());
    }
    let pos = existing.iter().position(|row| row.id == id);
    let tables = doc
        .entry("search")
        .or_insert(Item::ArrayOfTables(ArrayOfTables::new()))
        .as_array_of_tables_mut()
        .ok_or("invalid search table")?;
    match (add, pos) {
        (Some(row), Some(i)) if displayed.is_some_and(|old| old.id == id) => {
            let table = tables.get_mut(i).ok_or("missing saved search")?;
            for (key, field) in &row.table() {
                table.insert(key, field.clone());
            }
        },
        (Some(row), None) if row.id == id => tables.push(row.table()),
        (None, Some(i)) => {
            tables.remove(i);
        },
        _ => return Err("duplicate or unknown saved search ID".into()),
    }
    rows_until(&doc, &cancel)?;
    let data = doc.to_string();
    if data.len() as u64 > MAX {
        return Err("saved searches exceed size limit".into());
    }
    crate::checkpoint(&cancel)?;
    let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
    for block in data.as_bytes().chunks(64 * 1024) {
        crate::checkpoint(&cancel)?;
        tmp.write_all(block)?;
    }
    crate::checkpoint(&cancel)?;
    tmp.as_file().sync_all()?;
    crate::checkpoint(&cancel)?;
    tmp.persist(dir.join("searches.toml"))?;
    guard.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_preserves_identity_visibility_and_rejects_stale_writes() -> Result<()> {
        let root = tempfile::tempdir()?;
        let paths = crate::SearchPaths::new(root.path().join("config"), root.path().join("cache"))?;
        let first = SavedSearch {
            id: "original".into(),
            name: "Original".into(),
            query: "needle".into(),
            scope: "subtree:/work".into(),
            icon: "folder-search".into(),
            show_in_places: true,
        };
        update(&paths, &first.id, Some(&first))?;
        let hidden = SavedSearch {
            name: "Private".into(),
            query: "next".into(),
            scope: "subtree:/tmp".into(),
            show_in_places: false,
            ..first.clone()
        };
        edit_until(&paths, &first, Some(&hidden), || false)?;
        let copy = SavedSearch { id: "copy".into(), ..hidden.clone() };
        edit_until(&paths, &hidden, Some(&copy), || false)?;
        assert!(edit_until(&paths, &first, None, || false).is_err(), "stale delete");
        assert!(edit_until(&paths, &first, Some(&first), || false).is_err(), "stale edit");
        assert!(edit_until(&paths, &hidden, Some(&copy), || false).is_err(), "duplicate ID");
        assert!(edit_until(&paths, &hidden, None, || true).is_err(), "cancelled delete");
        let bad = SavedSearch { scope: "subtree:/../work".into(), ..hidden.clone() };
        assert!(edit_until(&paths, &hidden, Some(&bad), || false).is_err(), "invalid scope");
        assert!(list(&paths)? == [hidden.clone(), copy.clone()], "unexpected overwrite");
        edit_until(&paths, &hidden, None, || false)?;
        assert!(list(&paths)? == [copy], "independent copy lost");
        Ok(())
    }

    #[test]
    fn cancelled_saved_search_preserves_definition_until_publish() -> Result<()> {
        let root = tempfile::tempdir()?;
        let paths = crate::SearchPaths::new(root.path().join("config"), root.path().join("cache"))?;
        let row = SavedSearch {
            id: "probe".into(),
            name: "Test".into(),
            query: "needle".into(),
            scope: format!("subtree:{}", root.path().display()),
            icon: "folder-search".into(),
            show_in_places: false,
        };
        update(&paths, "probe", Some(&row))?;
        let other = SavedSearch { id: "other".into(), ..row };
        update(&paths, "other", Some(&other))?;
        let file = paths.config.join("hics-fm/searches.toml");
        let original = fs::read(&file)?;
        for stop in 1..=10 {
            let count = std::cell::Cell::new(0);
            let result = update_until(&paths, "probe", None, || {
                count.set(count.get() + 1);
                count.get() == stop
            });
            assert!(matches!(result, Err(crate::SearchError::Cancelled)), "deleted at {stop}");
            assert_eq!(fs::read(&file)?, original);
        }
        update(&paths, "probe", None)?;
        let rows = list(&paths)?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "other");
        Ok(())
    }
}
