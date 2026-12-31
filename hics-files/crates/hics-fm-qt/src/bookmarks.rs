//! Bounded, versioned bookmark storage. Call only from a blocking worker.
use std::{collections::BTreeSet, fs, io, path::Path};
use toml_edit::{DocumentMut, Item, Table, value};

#[path = "bookmark_import.rs"]
mod import;
mod target;

const MAX_BYTES: usize = 1024 * 1024;
const MAX_BOOKMARKS: usize = 500;

#[derive(Clone, Debug)]
pub(crate) struct Bookmark {
    pub binding: Option<target::Binding>,
    pub id: String,
    pub uri: String,
    pub label: String,
    pub icon: String,
    pub order: i64,
    pub section: String,
}

pub(crate) type Receipt = std::collections::BTreeMap<String, String>;

#[derive(Debug)]
pub(crate) enum Report {
    Preview(String, String),
    Imported(String, Receipt),
    Undone(usize, usize),
}

pub(crate) enum Change {
    Retarget { id: String, previous: String, uri: String, bind: bool },
    Transfer { export: bool },
    Preview,
    Import(String),
    UndoImport(Receipt),
    Bind { id: String, uri: String, label: String, section: String },
    Add { uri: String, label: String },
    Rename { id: String, label: String },
    Remove { id: String },
    Move { id: String, delta: i32 },
}

/// Keep the lock and the document on the same directory through publication.
pub(crate) struct Edit<'a> {
    doc: crate::view_store::pinned::Document<'a>,
    lock: fs::File,
}

impl<'a> Edit<'a> {
    pub(crate) fn begin(path: &'a Path, limit: u64) -> io::Result<Self> {
        use hics_fm_vfs::resolution::{retry, state_directory};
        use rustix::fs::{Mode, OFlags, ResolveFlags, openat2};
        let parent = state_directory(
            path.parent().ok_or_else(|| invalid("missing bookmark parent"))?,
            true,
        )?;
        let lock = fs::File::from(retry(|| {
            openat2(
                &parent,
                "bookmarks.lock",
                OFlags::CREATE | OFlags::RDWR | OFlags::NONBLOCK | OFlags::CLOEXEC,
                Mode::RUSR | Mode::WUSR,
                ResolveFlags::BENEATH
                    | ResolveFlags::NO_MAGICLINKS
                    | ResolveFlags::NO_SYMLINKS
                    | ResolveFlags::NO_XDEV,
            )
        })?);
        if !lock.metadata()?.is_file() {
            return Err(invalid("invalid bookmark lock"));
        }
        hics_fm_backend_local::linux::try_exclusive_lock(&lock)?;
        let doc = crate::view_store::pinned::Document::at(parent, path, limit)?;
        let edit = Self { doc, lock };
        edit.check_lock()?;
        Ok(edit)
    }

    fn check_lock(&self) -> io::Result<()> {
        use std::os::unix::fs::MetadataExt;
        let held = self.lock.metadata()?;
        let current = rustix::fs::statat(
            self.doc.directory(),
            "bookmarks.lock",
            rustix::fs::AtFlags::SYMLINK_NOFOLLOW,
        )?;
        if held.nlink() != 1 || (held.dev(), held.ino()) != (current.st_dev, current.st_ino) {
            return Err(invalid("bookmark lock replaced"));
        }
        Ok(())
    }

    pub(crate) fn read(&self) -> io::Result<Option<Vec<u8>>> {
        self.doc.read()
    }
    pub(crate) fn publish(self, data: &[u8], check: &dyn Fn() -> io::Result<()>) -> io::Result<()> {
        self.check_lock()?;
        self.doc.publish_checked(data, check)
    }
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
    if tail.contains('@') || tail.contains('?') || tail.contains('#') {
        return Err(invalid("bookmark URI must not contain credentials, query or fragment"));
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
    Ok(document)
}
// System destinations have a distinct TOML namespace. A named user group
// called "recent" must never become part of the history or shadow its pins.
fn system_slot(key: &str) -> io::Result<String> {
    match key {
        "recent" | "places" | "devices" => Ok(format!("\x1f{key}")),
        _ => Err(invalid("invalid bookmark slot")),
    }
}

fn write_section(table: &mut Table, section: &str) {
    table.remove("section");
    table.remove("pin_slot");
    if let Some(slot) = section.strip_prefix('\x1f') {
        table.insert("pin_slot", value(slot));
    } else if !section.is_empty() {
        table.insert("section", value(section));
    }
}

fn entries(
    document: &DocumentMut,
    check: &dyn Fn() -> io::Result<()>,
) -> io::Result<Vec<Bookmark>> {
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
        check()?;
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
        let section = match (table.get("section"), table.get("pin_slot")) {
            (Some(_), None) => label(&field(table, "section")?)?.to_owned(),
            (None, Some(_)) => system_slot(&field(table, "pin_slot")?)?,
            (Some(_), Some(_)) => return Err(invalid("ambiguous bookmark slot")),
            (None, None) => String::new(),
        };
        if !uris.insert((section.clone(), uri.clone())) {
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
        let binding = target::Binding::read(table, &uri)?;
        rows.push(Bookmark { binding, id, uri, label: text, icon, order, section });
    }
    check()?;
    rows.sort_by(|a, b| (a.order, &a.id).cmp(&(b.order, &b.id)));
    Ok(rows)
}
fn load_document(input: Option<Vec<u8>>) -> io::Result<DocumentMut> {
    match input {
        Some(bytes) => decode(&bytes),
        None => {
            let mut doc = DocumentMut::new();
            doc.insert("version", value(1));
            Ok(doc)
        },
    }
}
pub(crate) fn load(path: &Path) -> io::Result<Vec<Bookmark>> {
    let document = load_document(crate::view_store::read_bounded(path, MAX_BYTES)?)?;
    entries(&document, &|| Ok(()))
}

#[cfg(test)]
pub(crate) fn change(path: &Path, change: Change) -> io::Result<Option<Report>> {
    change_until(path, change, &|| Ok(()))
}

fn retain_new(
    rows: &[Bookmark],
    candidates: &mut import::Import,
    check: &dyn Fn() -> io::Result<()>,
) -> io::Result<()> {
    let mut seen = BTreeSet::new();
    for row in rows {
        check()?;
        seen.insert(row.uri.clone());
    }
    let mut unique = Vec::new();
    for (uri, text) in candidates.rows.drain(..) {
        check()?;
        if seen.insert(uri.clone()) {
            if rows.len() + unique.len() >= MAX_BOOKMARKS {
                return Err(io::Error::new(
                    io::ErrorKind::QuotaExceeded,
                    "bookmark limit exceeded",
                ));
            }
            unique.push((uri, text));
        }
    }
    // Duplicate-only imports finish here without reaching the publication guard.
    check()?;
    candidates.rows = unique;
    Ok(())
}

fn review(
    config: &Path,
    rows: &[Bookmark],
    check: &dyn Fn() -> io::Result<()>,
) -> io::Result<(import::Import, String, String)> {
    let mut batch = import::read(config, check)?;
    let total = batch.rows.len();
    retain_new(rows, &mut batch, check)?;
    let mut fresh: BTreeSet<_> = batch.rows.iter().map(|(uri, _)| uri.as_str()).collect();
    for row in &mut batch.review {
        check()?;
        if let Some(uri) = row["uri"].as_str() {
            row["kind"] = if fresh.remove(uri) { "new" } else { "duplicate" }.into();
        }
    }
    let added = batch.rows.len();
    let counts = format!("{added},{},{}", total - added, batch.skipped);
    let json = serde_json::json!({"sources":batch.sources, "items":batch.review,"counts":counts})
        .to_string();
    Ok((batch, json, counts))
}

/// Read the latest document under the application lock, mutate only owned fields,
/// then atomically publish. Invalid/unknown versions are never repaired implicitly.
pub(crate) fn change_until(
    path: &Path,
    change: Change,
    check: &dyn Fn() -> io::Result<()>,
) -> io::Result<Option<Report>> {
    check()?;
    let config =
        || path.parent().and_then(Path::parent).ok_or_else(|| invalid("missing config root"));
    if matches!(change, Change::Preview) {
        let document = load_document(crate::view_store::read_bounded(path, MAX_BYTES)?)?;
        let (_, json, counts) = review(config()?, &entries(&document, check)?, check)?;
        return Ok(Some(Report::Preview(json, counts)));
    }
    let edit = Edit::begin(path, MAX_BYTES as u64)?;
    check()?;
    let mut document = load_document(edit.read()?)?;
    check()?;
    let rows = entries(&document, check)?;
    check()?;
    let mut tables =
        document.get("bookmark").and_then(Item::as_array_of_tables).cloned().unwrap_or_default();
    let mut notice = None;
    let explicit = matches!(change, Change::Bind { .. });
    let mut section = String::new();
    let change = match change {
        Change::Bind { id, uri, label: text, section: group } => {
            let checked = |s: &str| {
                label(s)
                    .map(str::to_owned)
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))
            };
            let text = checked(&text)?;
            if let Some(slot) = group.strip_prefix('\x1f') {
                section = system_slot(slot)?;
            } else if !group.trim().is_empty() {
                section = checked(&group)?;
            }
            let uri = canonical_uri(&uri)?;
            if rows.iter().any(|r| r.uri == uri && r.section == section && r.id != id) {
                return Err(io::Error::new(io::ErrorKind::AlreadyExists, "bookmark in section"));
            }
            if id.is_empty() {
                Change::Add { uri, label: text }
            } else {
                if !rows.iter().any(|r| {
                    r.id == id
                        && (r.uri == uri
                            || r.binding.as_ref().and_then(|b| b.resolve(&r.uri)).as_ref()
                                == Some(&uri))
                }) {
                    return Err(invalid("bookmark target changed"));
                }
                Change::Bind { id, uri, label: text, section: group }
            }
        },
        other => other,
    };
    match change {
        Change::Transfer { export } => {
            let path = path.with_file_name("bookmark-groups.toml");
            let bundle = crate::view_store::pinned::Document::at(
                edit.doc.directory().try_clone()?,
                &path,
                MAX_BYTES as u64,
            )?;
            if export {
                if rows.is_empty() || bundle.read()?.is_some() {
                    return Err(invalid("empty bookmarks or export already exists"));
                }
                edit.check_lock()?;
                bundle.publish_checked(document.to_string().as_bytes(), check)?;
                return Ok(None);
            }
            let incoming = entries(
                &decode(&bundle.read()?.ok_or_else(|| invalid("missing bundle"))?)?,
                check,
            )?;
            if incoming.is_empty() || incoming.len() + rows.len() > MAX_BOOKMARKS {
                return Err(invalid("empty or oversized bookmark transfer"));
            }
            // Never replace a local binding, even when the imported profile reuses its id.
            let mut order = rows.last().map_or(0, |row| row.order);
            for item in incoming {
                check()?;
                if rows.iter().any(|r| r.section == item.section && r.uri == item.uri) {
                    return Err(invalid("duplicate bookmark in imported group"));
                }
                order = order.checked_add(10).ok_or_else(|| invalid("order exhausted"))?;
                let mut table = Table::new();
                table.insert(
                    "id",
                    value(hics_fm_ops::OpId::new().map_err(io::Error::other)?.to_string()),
                );
                table.insert("label", value(item.label));
                table.insert("uri", value(item.uri));
                if let Some(binding) = item.binding {
                    binding.write(&mut table);
                }
                table.insert("icon", value(item.icon));
                table.insert("order", value(order));
                write_section(&mut table, &item.section);
                tables.push(table);
            }
        },
        Change::Retarget { id, previous, uri, bind } => {
            let old = rows
                .iter()
                .find(|r| r.id == id && r.uri == previous)
                .ok_or_else(|| invalid("bookmark target changed"))?;
            let uri = canonical_uri(&uri)?;
            if old.binding.is_some() && !bind {
                return Err(invalid("volume binding required"));
            }
            if rows.iter().any(|r| r.id != id && r.section == old.section && r.uri == uri) {
                return Err(io::Error::new(io::ErrorKind::AlreadyExists, "bookmark in section"));
            }
            let binding = target::confirm(&uri, bind)?;
            check()?;
            let table = tables
                .iter_mut()
                .find(|t| t.get("id").and_then(Item::as_str) == Some(id.as_str()))
                .ok_or_else(|| invalid("bookmark no longer exists"))?;
            table.insert("uri", value(uri));
            if let Some(binding) = binding {
                binding.write(table);
            }
        },
        Change::Preview => return Err(invalid("unexpected preview")),
        Change::UndoImport(receipt) => {
            let mut removed = 0;
            for index in (0..tables.len()).rev() {
                check()?;
                let table = tables.get(index).ok_or_else(|| invalid("missing bookmark"))?;
                if let Some(id) = table.get("id").and_then(Item::as_str)
                    && receipt.get(id).is_some_and(|saved| *saved == table.to_string())
                {
                    tables.remove(index);
                    removed += 1;
                }
            }
            notice = Some(Report::Undone(removed, receipt.len() - removed));
            if removed == 0 {
                return Ok(notice);
            }
        },
        Change::Import(_) | Change::Add { .. } => {
            let mut candidates = if let Change::Import(expected) = change {
                let (batch, json, counts) = review(config()?, &rows, check)?;
                if expected != json || batch.rows.is_empty() {
                    return Err(invalid("import changed"));
                }
                notice = Some(Report::Imported(counts, Receipt::new()));
                batch
            } else if let Change::Add { uri, label: text } = change {
                import::Import {
                    rows: vec![(canonical_uri(&uri)?, label(&text)?.to_owned())],
                    ..Default::default()
                }
            } else {
                return Err(invalid("unexpected bookmark operation"));
            };
            if !explicit {
                if notice.is_none() {
                    retain_new(&rows, &mut candidates, check)?;
                }
            } else if rows.len() >= MAX_BOOKMARKS {
                return Err(io::Error::new(
                    io::ErrorKind::QuotaExceeded,
                    "bookmark limit exceeded",
                ));
            }
            let added = candidates.rows.len();
            if added == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "bookmark already exists",
                ));
            }
            let mut order = rows.last().map_or(0, |row| row.order);
            if order.checked_add(i64::try_from(added).map_err(io::Error::other)? * 10).is_none() {
                order = 0;
                for row in &rows {
                    check()?;
                    let existing = tables
                        .iter_mut()
                        .find(|t| t.get("id").and_then(Item::as_str) == Some(row.id.as_str()))
                        .ok_or_else(|| invalid("missing bookmark"))?;
                    existing.insert("order", value(order));
                    order += 10;
                }
            }
            for (uri, text) in candidates.rows {
                check()?;
                let mut table = Table::new();
                table.insert(
                    "id",
                    value(hics_fm_ops::OpId::new().map_err(io::Error::other)?.to_string()),
                );
                table.insert("uri", value(uri));
                table.insert("label", value(text));
                table.insert("icon", value("folder"));
                write_section(&mut table, &section);
                order += 10;
                table.insert("order", value(order));
                tables.push(table);
            }
        },
        Change::Bind { ref id, label: ref text, .. }
        | Change::Rename { ref id, label: ref text } => {
            let table = tables
                .iter_mut()
                .find(|t| t.get("id").and_then(Item::as_str) == Some(id.as_str()))
                .ok_or_else(|| invalid("bookmark no longer exists"))?;
            table.insert("label", value(label(text)?));
            if matches!(change, Change::Bind { .. }) {
                write_section(table, &section);
            }
        },
        Change::Remove { id } => {
            let index = tables
                .iter()
                .position(|t| t.get("id").and_then(Item::as_str) == Some(id.as_str()))
                .ok_or_else(|| invalid("bookmark no longer exists"))?;
            tables.remove(index);
        },
        Change::Move { id, delta } => {
            let source = rows
                .iter()
                .find(|row| row.id == id)
                .ok_or_else(|| invalid("bookmark no longer exists"))?;
            let slots: Vec<_> = rows
                .iter()
                .enumerate()
                .filter_map(|(i, row)| (row.section == source.section).then_some(i))
                .collect();
            let from = slots
                .iter()
                .position(|i| rows[*i].id == id)
                .ok_or_else(|| invalid("bookmark outside section"))?;
            let to = (i64::try_from(from).map_err(io::Error::other)? + i64::from(delta))
                .clamp(0, i64::try_from(slots.len().saturating_sub(1)).map_err(io::Error::other)?);
            let to = usize::try_from(to).map_err(io::Error::other)?;
            let mut ids: Vec<_> = rows.iter().map(|row| row.id.clone()).collect();
            let mut group: Vec<_> = slots.iter().map(|i| ids[*i].clone()).collect();
            let moved = group.remove(from);
            group.insert(to, moved);
            for (slot, key) in slots.into_iter().zip(group) {
                ids[slot] = key;
            }
            for (index, id) in ids.iter().enumerate() {
                check()?;
                if let Some(table) = tables
                    .iter_mut()
                    .find(|t| t.get("id").and_then(Item::as_str) == Some(id.as_str()))
                {
                    table.insert(
                        "order",
                        value(i64::try_from(index).map_err(io::Error::other)? * 10),
                    );
                }
            }
        },
    }
    document.insert("bookmark", Item::ArrayOfTables(tables));
    check()?;
    let encoded = document.to_string();
    if encoded.len() > MAX_BYTES {
        return Err(invalid("bookmark byte limit exceeded"));
    }
    check()?;
    if let Some(Report::Imported(_, receipt)) = &mut notice {
        let saved = load_document(Some(encoded.as_bytes().to_vec()))?;
        for table in saved
            .get("bookmark")
            .and_then(Item::as_array_of_tables)
            .ok_or_else(|| invalid("missing bookmarks"))?
            .iter()
            .skip(rows.len())
        {
            check()?;
            let id = table.get("id").and_then(Item::as_str).ok_or_else(|| invalid("missing id"))?;
            receipt.insert(id.to_owned(), table.to_string());
        }
    }
    edit.publish(encoded.as_bytes(), check)?;
    Ok(notice)
}

#[test]
fn edit_keeps_directory_and_refuses_a_replaced_lock() -> io::Result<()> {
    let tmp = tempfile::tempdir()?;
    let live = tmp.path().join("live");
    let moved = tmp.path().join("old");
    let path = live.join("bookmarks.toml");
    let edit = Edit::begin(&path, 128)?;
    fs::rename(&live, &moved)?;
    fs::create_dir(&live)?;
    fs::write(&path, b"foreign")?;
    edit.publish(b"version=1", &|| Ok(()))?;
    assert_eq!(fs::read(moved.join("bookmarks.toml"))?, b"version=1");
    assert_eq!(fs::read(&path)?, b"foreign");
    let edit = Edit::begin(&path, 128)?;
    fs::rename(live.join("bookmarks.lock"), live.join("old.lock"))?;
    fs::write(live.join("bookmarks.lock"), b"")?;
    assert!(edit.publish(b"bad", &|| Ok(())).is_err(), "replaced lock accepted");
    assert_eq!(fs::read(&path)?, b"foreign");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancelled_bookmark_import_stops_duplicate_only_merge() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("bookmarks.toml");
        change(&path, Change::Add { uri: "file:///one".into(), label: "One".into() })?;
        let rows = load(&path)?;
        let duplicates = || import::Import {
            rows: vec![("file:///one".to_owned(), "Duplicate".to_owned()); 3],
            ..Default::default()
        };
        // One existing row, three duplicates and the final no-op return.
        for stop in 1..=5 {
            let count = std::cell::Cell::new(0);
            let result = retain_new(&rows, &mut duplicates(), &|| {
                count.set(count.get() + 1);
                if count.get() == stop {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                Ok(())
            });
            assert!(
                matches!(result, Err(e) if e.kind() == io::ErrorKind::Interrupted),
                "duplicate import reported success at checkpoint {stop}"
            );
        }
        let mut retry = duplicates();
        retry.rows.push(("file:///two".into(), "First".into()));
        retry.rows.push(("file:///two".into(), "Second".into()));
        retain_new(&rows, &mut retry, &|| Ok(()))?;
        assert_eq!(
            retry.rows,
            [("file:///two".to_owned(), "First".to_owned())],
            "retry lost first label or kept duplicate bookmarks"
        );
        Ok(())
    }

    #[test]
    fn cancelled_synced_bookmark_stage_preserves_old_or_absent_target() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("bookmarks.toml");
        let add = || Change::Add { uri: "file:///new".into(), label: "New".into() };
        let staged = || -> io::Result<bool> {
            for entry in fs::read_dir(root.path())? {
                if entry?.file_name().as_encoded_bytes().starts_with(b".hics-pending-") {
                    return Ok(true);
                }
            }
            Ok(false)
        };
        for existing in [false, true] {
            if existing {
                fs::write(&path, b"version=1\n# retained\n")?;
            }
            let result = change_until(&path, add(), &|| {
                if staged()? {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                Ok(())
            });
            assert!(
                matches!(result, Err(e) if e.kind() == io::ErrorKind::Interrupted),
                "synced stage escaped cancellation, existing={existing}"
            );
            assert!(!staged()?, "cancelled private bookmark stage leaked");
            if existing {
                assert_eq!(
                    fs::read(&path)?,
                    b"version=1\n# retained\n",
                    "old bookmark document changed"
                );
            } else {
                hics_fm_test_fs::assert_absent!(&path, "cancel created a bookmark document");
            }
        }
        change(&path, add())?;
        assert_eq!(load(&path)?.len(), 1, "retry after stage cancellation");
        Ok(())
    }

    #[test]
    fn cancelled_bookmark_change_preserves_file_and_releases_lock() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("bookmarks.toml");
        let initial = b"version=1\n";
        fs::write(&path, initial)?;
        let add = || Change::Add { uri: "file:///new".into(), label: "New".into() };
        for stop in 1..=5 {
            let count = std::cell::Cell::new(0);
            let result = change_until(&path, add(), &|| {
                count.set(count.get() + 1);
                if count.get() == stop {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                Ok(())
            });
            assert!(
                matches!(result, Err(e) if e.kind() == io::ErrorKind::Interrupted),
                "bookmark edit was not interrupted at checkpoint {stop}"
            );
            assert_eq!(fs::read(&path)?, initial);
        }
        change(&path, add())?;
        assert_eq!(load(&path)?.len(), 1);
        Ok(())
    }

    #[test]
    fn personal_pins_preserve_interleaved_sections_and_reject_credentials() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("bookmarks.toml");
        let bind = |section: &str, uri: &str| Change::Bind {
            id: String::new(),
            uri: uri.into(),
            label: "Offline".into(),
            section: section.into(),
        };
        let remote = "sftp://offline.invalid/dir";
        change(&path, bind("\x1frecent", remote))?;
        change(&path, bind("recent", remote))?;
        change(&path, bind("\x1frecent", "smb://offline.invalid/share"))?;
        let before = load(&path)?;
        change(&path, Change::Move { id: before[2].id.clone(), delta: -1 })?;
        let after = load(&path)?;
        assert_eq!(after[0].id, before[2].id);
        assert_eq!(after[1].id, before[1].id);
        assert_eq!(after[2].id, before[0].id);
        let bytes = fs::read(&path)?;
        for rejected in [
            bind("\x1frecent", remote),
            bind("\x1ftags", remote),
            bind("\x1fnetwork", remote),
            bind("\x1fplaces", "sftp://user:secret@offline.invalid/dir"),
        ] {
            assert!(change(&path, rejected).is_err());
            assert_eq!(fs::read(&path)?, bytes);
        }
        Ok(())
    }

    #[test]
    fn explicit_sections_keep_offline_names_and_reject_duplicate_moves() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("bookmarks.toml");
        let bind = |id: &str, section: &str, name: &str| Change::Bind {
            id: id.into(),
            uri: "/offline".into(),
            label: name.into(),
            section: section.into(),
        };
        change(&path, bind("", "", "Initial"))?;
        change(&path, bind("", " Work ", "Project"))?;
        let before = fs::read(&path)?;
        let rows = load(&path)?;
        assert_eq!(rows.len(), 2);
        let id = &rows[1].id;
        for attempt in [bind("", "Work", "Duplicate"), bind(id, "", "Collision")] {
            assert_eq!(
                change(&path, attempt).err().map(|e| e.kind()),
                Some(io::ErrorKind::AlreadyExists)
            );
            assert_eq!(fs::read(&path)?, before);
        }
        change(&path, bind(id, "Home", "Personal"))?;
        let after = load(&path)?;
        assert_eq!(after[0].label, "Initial");
        assert_eq!(after[1].section, "Home");
        assert_eq!(after[1].label, "Personal");
        assert_eq!(after[1].id, *id);
        change(&path, Change::Remove { id: id.clone() })?;
        assert_eq!(load(&path)?.len(), 1);
        Ok(())
    }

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
                && text.contains("future='kept'"),
            "bookmark update lost comment or unrelated field"
        );
        change(&path, Change::Remove { id: new_id })?;
        assert_eq!(load(&path)?.len(), 1);
        Ok(())
    }
    #[test]
    fn cooperating_lock_rejects_mutations_without_changing_bytes()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("bookmarks.toml");
        let bytes =
            b"version=1\n[[bookmark]]\nid='old'\nuri='file:///kept'\nlabel='Kept'\norder=10\n";
        fs::write(&path, bytes)?;
        let lock = fs::File::create(root.path().join("bookmarks.lock"))?;
        // SAFETY: live owned descriptor; the separate open in change must contend.
        hics_fm_backend_local::linux::try_exclusive_lock(&lock)?;
        for mutation in [
            Change::Add { uri: "/new".into(), label: "New".into() },
            Change::Rename { id: "old".into(), label: "Changed".into() },
            Change::Remove { id: "old".into() },
            Change::Move { id: "old".into(), delta: i32::MAX },
        ] {
            assert!(
                matches!(change(&path, mutation), Err(error) if error.kind() == io::ErrorKind::WouldBlock),
                "concurrent writer did not receive WouldBlock"
            );
            assert_eq!(fs::read(&path)?, bytes);
        }
        drop(lock);
        change(&path, Change::Rename { id: "old".into(), label: "Unlocked".into() })?;
        assert_eq!(load(&path)?[0].label, "Unlocked");
        Ok(())
    }

    #[test]
    fn malformed_and_oversized_documents_are_never_clobbered()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("bookmarks.toml");
        let mut oversized = b"version=1\n#".to_vec();
        oversized.resize(MAX_BYTES + 1, b'x');
        for bytes in [
            b"version=1\n[broken".to_vec(),
            b"version=1\n# invalid UTF-8: \xff".to_vec(),
            b"version=1\nbookmark='wrong type'\n".to_vec(),
            b"version=1\n[[bookmark]]\nid='old'\nuri='file:///kept'\nlabel='Kept'\n".to_vec(),
            oversized,
        ] {
            fs::write(&path, &bytes)?;
            assert!(
                matches!(load(&path), Err(error) if error.kind() == io::ErrorKind::InvalidData),
                "malformed bookmark document did not return InvalidData"
            );
            assert!(
                matches!(
                    change(&path, Change::Add { uri: "/new".into(), label: "New".into() }),
                    Err(error) if error.kind() == io::ErrorKind::InvalidData
                ),
                "malformed bookmark data allowed adding /new"
            );
            assert_eq!(fs::read(&path)?, bytes);
        }
        Ok(())
    }

    #[test]
    fn append_after_maximum_order_preserves_existing_identity_and_unknown_fields()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("bookmarks.toml");
        fs::write(
            &path,
            "# retain\nversion=1\nfuture='kept'\n[[bookmark]]\nid='zzzz'\nuri='file:///old'\nlabel='Old'\norder=9223372036854775807\nextra=42\n",
        )?;
        change(&path, Change::Add { uri: "/new".into(), label: "New".into() })?;
        let rows = load(&path)?;
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "zzzz");
        assert_eq!(rows[1].uri, "file:///new");
        assert!(rows[0].order < rows[1].order, "bookmark order not strictly increasing");
        let text = fs::read_to_string(&path)?;
        assert!(
            text.contains("# retain")
                && text.contains("future='kept'")
                && text.contains("extra=42"),
            "reorder discarded unrelated bookmark data"
        );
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
            change(&path, Change::Add { uri: "/valid".into(), label: "Valid".into() }).is_err(),
            "invalid bookmark file accepted insertion of /valid"
        );
        assert_eq!(fs::read(&path)?, bytes);
        assert!(canonical_uri("file:///bad%00").is_err(), "embedded NUL accepted in URI");
        assert!(label("bad\nlabel").is_err(), "multiline label accepted");
        assert_eq!(canonical_uri("file:///a%20b/")?, "file:///a%20b");
        Ok(())
    }
}

#[test]
fn transfer_groups_preserves_order_and_rejects_collisions() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("bookmarks.toml");
    for (name, uri) in [
        ("Server", "smb://offline.invalid/share"),
        ("Offline", "file:///missing"),
        ("Query", "search:///.hics-saved/61"),
    ] {
        change(
            &path,
            Change::Bind {
                id: String::new(),
                uri: uri.into(),
                label: name.into(),
                section: "Team".into(),
            },
        )?;
    }
    let id = load(&path)?[2].id.clone();
    change(&path, Change::Move { id, delta: -1 })?;
    change(&path, Change::Transfer { export: true })?;
    assert!(change(&path, Change::Transfer { export: true }).is_err(), "export overwrote file");
    let other = dir.path().join("other.toml");
    change(&other, Change::Transfer { export: false })?;
    let result = load(&other)?;
    assert_eq!(
        result.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(),
        ["Server", "Query", "Offline"]
    );
    assert!(result.iter().all(|r| r.section == "Team"), "lost section");
    let bytes = fs::read(&other)?;
    assert!(change(&other, Change::Transfer { export: false }).is_err(), "duplicate imported");
    assert_eq!(fs::read(&other)?, bytes);
    Ok(())
}
