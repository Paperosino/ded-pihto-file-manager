//! Bounded, versioned bookmark storage. Call only from a blocking worker.
use std::{collections::BTreeSet, fs, io, path::Path};
use toml_edit::{DocumentMut, Item, Table, value};

const MAX_BYTES: usize = 1024 * 1024;
const MAX_BOOKMARKS: usize = 500;

#[derive(Clone, Debug)]
pub(crate) struct Bookmark {
    pub id: String,
    pub uri: String,
    pub label: String,
    pub icon: String,
    pub order: i64,
}

pub(crate) enum Change {
    Add { uri: String, label: String },
    Rename { id: String, label: String },
    Remove { id: String },
    Move { id: String, delta: i32 },
}
fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
fn label(text: &str) -> io::Result<&str> {
    let text = text.trim();
    if text.is_empty() || text.len() > 256 || text.chars().any(char::is_control) {
        return Err(invalid("invalid bookmark label"));
    }
    Ok(text)
}
/// Local URI normalization preserves every Linux path byte. Unknown backend URIs
/// remain stored and unavailable; no plugin or network is contacted by this store.
pub(crate) fn canonical_uri(text: &str) -> io::Result<String> {
    if text.len() > 16 * 1024 || text.chars().any(char::is_control) {
        return Err(invalid("invalid bookmark URI"));
    }
    if text.starts_with('/') || text.starts_with("file:") {
        return crate::model::canonical_location_uri(text)
            .map(|uri| uri.to_string())
            .map_err(|_| invalid("invalid local URI"));
    }
    let Some((scheme, tail)) = text.split_once("://") else {
        return Err(invalid("expected an absolute path or URI"));
    };
    if scheme.is_empty()
        || tail.is_empty()
        || !scheme.bytes().enumerate().all(|(i, b)| {
            b.is_ascii_alphabetic() || (i > 0 && (b.is_ascii_digit() || b"+.-".contains(&b)))
        })
    {
        return Err(invalid("invalid URI scheme"));
    }
    Ok(text.to_owned())
}
fn field(table: &Table, name: &str) -> io::Result<String> {
    table
        .get(name)
        .and_then(Item::as_str)
        .map(str::to_owned)
        .ok_or_else(|| invalid("missing bookmark field"))
}
fn decode(bytes: &[u8]) -> io::Result<DocumentMut> {
    let text = std::str::from_utf8(bytes).map_err(|_| invalid("bookmarks must be UTF-8"))?;
    let document = text.parse::<DocumentMut>().map_err(|_| invalid("invalid bookmarks TOML"))?;
    if document.get("version").and_then(Item::as_integer) != Some(1) {
        return Err(invalid("unsupported bookmarks version"));
    }
    entries(&document)?;
    Ok(document)
}
fn entries(document: &DocumentMut) -> io::Result<Vec<Bookmark>> {
    let Some(item) = document.get("bookmark") else { return Ok(Vec::new()) };
    let tables =
        item.as_array_of_tables().ok_or_else(|| invalid("bookmark must be an array of tables"))?;
    if tables.len() > MAX_BOOKMARKS {
        return Err(invalid("bookmark limit exceeded"));
    }
    let mut ids = BTreeSet::new();
    let mut uris = BTreeSet::new();
    let mut rows = Vec::new();
    for table in tables {
        let id = field(table, "id")?;
        // Accept historical short stable ids from the published format example;
        // all newly generated identities are canonical ULIDs.
        if id.is_empty()
            || id.len() > 128
            || id.chars().any(char::is_control)
            || !ids.insert(id.clone())
        {
            return Err(invalid("invalid or duplicate bookmark id"));
        }
        let uri = canonical_uri(&field(table, "uri")?)?;
        if !uris.insert(uri.clone()) {
            return Err(invalid("duplicate bookmark URI"));
        }
        let text = field(table, "label")?;
        let text = label(&text)?.to_owned();
        let icon = match table.get("icon") {
            None => String::new(),
            Some(item) => item
                .as_str()
                .filter(|text| text.len() <= 128 && !text.chars().any(char::is_control))
                .ok_or_else(|| invalid("invalid bookmark icon"))?
                .to_owned(),
        };
        let order = table
            .get("order")
            .and_then(Item::as_integer)
            .ok_or_else(|| invalid("invalid bookmark order"))?;
        rows.push(Bookmark { id, uri, label: text, icon, order });
    }
    rows.sort_by(|a, b| (a.order, &a.id).cmp(&(b.order, &b.id)));
    Ok(rows)
}
fn load_document(path: &Path) -> io::Result<DocumentMut> {
    match crate::view_store::read_bounded(path, MAX_BYTES)? {
        Some(bytes) => decode(&bytes),
        None => {
            let mut doc = DocumentMut::new();
            doc["version"] = value(1);
            Ok(doc)
        },
    }
}
pub(crate) fn load(path: &Path) -> io::Result<Vec<Bookmark>> {
    entries(&load_document(path)?)
}

/// Read the latest document under the application lock, mutate only owned fields,
/// then atomically publish. Invalid/unknown versions are never repaired implicitly.
pub(crate) fn change(path: &Path, change: Change) -> io::Result<()> {
    use std::os::{fd::AsRawFd, unix::fs::OpenOptionsExt};
    let parent = path.parent().ok_or_else(|| invalid("missing bookmark parent"))?;
    fs::create_dir_all(parent)?;
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(parent.join("bookmarks.lock"))?;
    if !lock.metadata()?.is_file() {
        return Err(invalid("invalid bookmark lock"));
    }
    // SAFETY: borrowed live descriptor, nonblocking advisory lock; closing releases it.
    if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let mut document = load_document(path)?;
    let rows = entries(&document)?;
    let mut tables =
        document.get("bookmark").and_then(Item::as_array_of_tables).cloned().unwrap_or_default();
    match change {
        Change::Add { uri, label: text } => {
            if rows.len() >= MAX_BOOKMARKS {
                return Err(invalid("bookmark limit exceeded"));
            }
            let uri = canonical_uri(&uri)?;
            if rows.iter().any(|row| row.uri == uri) {
                return Err(invalid("bookmark already exists"));
            }
            let mut table = Table::new();
            table["id"] = value(hics_fm_ops::OpId::new().map_err(io::Error::other)?.to_string());
            table["uri"] = value(uri);
            table["label"] = value(label(&text)?);
            table["icon"] = value("folder");
            table["order"] = value(rows.last().map_or(0, |row| row.order).saturating_add(10));
            tables.push(table);
        },
        Change::Rename { id, label: text } => {
            let table = tables
                .iter_mut()
                .find(|t| t.get("id").and_then(Item::as_str) == Some(id.as_str()))
                .ok_or_else(|| invalid("bookmark no longer exists"))?;
            table["label"] = value(label(&text)?);
        },
        Change::Remove { id } => {
            let index = tables
                .iter()
                .position(|t| t.get("id").and_then(Item::as_str) == Some(id.as_str()))
                .ok_or_else(|| invalid("bookmark no longer exists"))?;
            tables.remove(index);
        },
        Change::Move { id, delta } => {
            let from = rows
                .iter()
                .position(|row| row.id == id)
                .ok_or_else(|| invalid("bookmark no longer exists"))?;
            let to = (i64::try_from(from).map_err(io::Error::other)? + i64::from(delta))
                .clamp(0, i64::try_from(rows.len().saturating_sub(1)).map_err(io::Error::other)?);
            let to = usize::try_from(to).map_err(io::Error::other)?;
            let mut ids: Vec<_> = rows.iter().map(|row| row.id.clone()).collect();
            let moved = ids.remove(from);
            ids.insert(to, moved);
            for (index, id) in ids.iter().enumerate() {
                if let Some(table) = tables
                    .iter_mut()
                    .find(|t| t.get("id").and_then(Item::as_str) == Some(id.as_str()))
                {
                    table["order"] = value(i64::try_from(index).map_err(io::Error::other)? * 10);
                }
            }
        },
    }
    document["bookmark"] = Item::ArrayOfTables(tables);
    let encoded = document.to_string();
    if encoded.len() > MAX_BYTES {
        return Err(invalid("bookmark byte limit exceeded"));
    }
    crate::preferences::write_atomic(path, encoded.as_bytes())?;
    fs::File::open(parent)?.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip_crud_order_unknown_fields_and_missing_raw_path()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("bookmarks.toml");
        fs::write(
            &path,
            "# retain\nversion=1\nfuture='kept'\n[[bookmark]]\nid='old'\nuri='file:///missing/%FF'\nlabel='Missing'\norder=10\nextra=42\n",
        )?;
        change(&path, Change::Add { uri: "file:///other".into(), label: "Other".into() })?;
        let rows = load(&path)?;
        let new_id = rows[1].id.clone();
        assert_eq!(new_id.len(), 26);
        change(&path, Change::Move { id: new_id.clone(), delta: -1 })?;
        change(&path, Change::Rename { id: "old".into(), label: "Renamed".into() })?;
        let rows = load(&path)?;
        assert_eq!(rows[0].id, new_id);
        assert_eq!(rows[1].uri, "file:///missing/%FF");
        assert_eq!(rows[1].label, "Renamed");
        let text = fs::read_to_string(&path)?;
        assert!(
            text.contains("# retain")
                && text.contains("extra=42")
                && text.contains("future='kept'")
        );
        change(&path, Change::Remove { id: new_id })?;
        assert_eq!(load(&path)?.len(), 1);
        Ok(())
    }
    #[test]
    fn invalid_version_and_bad_labels_never_destroy_document()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("bookmarks.toml");
        let bytes = b"version=9\nfuture='keep'\n";
        fs::write(&path, bytes)?;
        assert!(
            change(&path, Change::Add { uri: "/valid".into(), label: "Valid".into() }).is_err()
        );
        assert_eq!(fs::read(&path)?, bytes);
        assert!(canonical_uri("file:///bad%00").is_err());
        assert!(label("bad\nlabel").is_err());
        assert_eq!(canonical_uri("file:///a%20b/")?, "file:///a%20b");
        Ok(())
    }
}
