//! A saved connection contains routing data only. Snapshots never accept file bodies.
use super::{Result, Value, json};
use rustix::fs::{FlockOperation, flock};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
const BUDGET: usize = 20 * 1024 * 1024;
const MAX_ITEMS: usize = 5000;
const HEADER: &[u8] = b"HICS-LIST\x02";
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Book {
    version: u8,
    connection: Vec<Profile>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    id: String,
    address: String,
    user: String,
    auth: String,
    implicit: bool,
}
#[derive(Serialize, Deserialize)]
struct Item {
    label: String,
    folder: bool,
}
#[derive(Serialize, Deserialize)]
struct Snapshot {
    path: String,
    date: u64,
    items: Vec<Item>,
}
struct Store {
    dir: PathBuf,
    cache: PathBuf,
    _lock: fs::File,
}
fn private(path: &Path) -> Result<()> {
    if !path.is_absolute() {
        return Err(crate::StorageError::Profile);
    }
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .map_err(|_| crate::StorageError::Profile)?;
    let meta = fs::symlink_metadata(path).map_err(|_| crate::StorageError::Profile)?;
    if !meta.is_dir() || meta.uid() != rustix::process::geteuid().as_raw() {
        return Err(crate::StorageError::Profile);
    }
    if meta.mode() & 0o077 != 0 {
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
            .map_err(|_| crate::StorageError::Profile)?;
    }
    Ok(())
}
fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().ok_or(crate::StorageError::Profile)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|_| crate::StorageError::Profile)?;
    tmp.write_all(bytes)
        .and_then(|()| tmp.as_file().sync_all())
        .map_err(|_| crate::StorageError::Profile)?;
    tmp.persist(path).map_err(|_| crate::StorageError::Profile)?;
    fs::File::open(dir).and_then(|f| f.sync_all()).map_err(|_| crate::StorageError::Profile)
}
/// # Errors: returns an error when the operation fails.
pub(crate) fn bytes(path: &Path, max: usize) -> Result<Option<Vec<u8>>> {
    let meta = match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Ok(m) if m.is_file() && m.mode() & 0o077 == 0 => m,
        _ => return Err(crate::StorageError::Profile),
    };
    if meta.len() > max as u64 {
        return Err(crate::StorageError::Limit);
    }
    let fd = rustix::fs::open(
        path,
        rustix::fs::OFlags::RDONLY
            | rustix::fs::OFlags::CLOEXEC
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::NONBLOCK,
        rustix::fs::Mode::empty(),
    )
    .map_err(|_| crate::StorageError::Profile)?;
    let mut data = Vec::new();
    fs::File::from(fd)
        .take(max as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| crate::StorageError::Profile)?;
    if data.len() > max {
        return Err(crate::StorageError::Limit);
    }
    Ok(Some(data))
}
fn valid(profile: &Profile) -> bool {
    profile.id.parse::<ulid::Ulid>().is_ok()
        && profile.user.len() <= 512
        && !profile.user.contains(':')
        && !profile.user.chars().any(char::is_control)
        && matches!(profile.auth.as_str(), "agent" | "password" | "anonymous")
        && super::address(&profile.address).is_ok()
}
fn read_book(dir: &Path) -> Result<Book> {
    let Some(data) = bytes(&dir.join("connections.toml"), 1024 * 1024)? else {
        return Ok(Book { version: 1, connection: vec![] });
    };
    let book: Book =
        toml::from_str(std::str::from_utf8(&data).map_err(|_| crate::StorageError::Profile)?)
            .map_err(|_| crate::StorageError::Profile)?;
    if book.version != 1 || book.connection.len() > 128 || !book.connection.iter().all(valid) {
        return Err(crate::StorageError::Profile);
    }
    Ok(book)
}
impl Store {
    fn new(dir: PathBuf, cache: PathBuf) -> Result<Self> {
        private(&dir)?;
        private(&cache)?;
        let lock = fs::File::open(&dir).map_err(|_| crate::StorageError::Profile)?;
        flock(&lock, FlockOperation::NonBlockingLockExclusive)
            .map_err(|_| crate::StorageError::Busy)?;
        Ok(Self { dir, cache, _lock: lock })
    }
    fn user() -> Result<Self> {
        Self::new(
            crate::profile::paths()?.config.join("hics-files"),
            crate::profile::paths()?.cache.join("hics-files/offline"),
        )
    }
    fn book(&self) -> Result<Book> {
        read_book(&self.dir)
    }
    fn save(&self, book: &Book) -> Result<()> {
        let data = toml::to_string(book).map_err(|_| crate::StorageError::Profile)?;
        if data.len() > 1024 * 1024 {
            return Err(crate::StorageError::Limit);
        }
        atomic(&self.dir.join("connections.toml"), data.as_bytes())
    }
    fn path(&self, p: &Profile) -> PathBuf {
        self.cache.join(format!("{}.bin", p.id))
    }
    fn clear(&self, p: &Profile) -> Result<()> {
        match fs::remove_file(self.path(p)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            _ => Err(crate::StorageError::Profile),
        }
    }
    fn load(&self, p: &Profile) -> Result<Vec<Snapshot>> {
        let data = match bytes(&self.path(p), BUDGET) {
            Ok(Some(data)) => data,
            Err(crate::StorageError::Limit) => {
                self.clear(p)?;
                return Err(crate::StorageError::NoSnapshot);
            },
            Ok(None) => return Err(crate::StorageError::NoSnapshot),
            Err(e) => return Err(e),
        };
        if let Some(snapshot) =
            data.strip_prefix(HEADER).and_then(|v| postcard::from_bytes::<Vec<Snapshot>>(v).ok())
        {
            if snapshot.len() <= 8
                && snapshot.iter().all(|dir| {
                    dir.items.len() <= MAX_ITEMS
                        && dir.items.iter().all(|i| super::native::component("file", &i.label))
                })
            {
                return Ok(snapshot);
            }
        }
        self.clear(p)?;
        Err(crate::StorageError::NoSnapshot)
    }
    fn record(&self, p: &Profile, path: &str, listing: &Value) -> Result<()> {
        let rows =
            listing.get("items").and_then(Value::as_array).ok_or(crate::StorageError::Profile)?;
        if rows.len() > MAX_ITEMS {
            return self.clear(p);
        }
        let mut items = Vec::new();
        let mut size = HEADER.len() + 16;
        for r in rows {
            let label =
                r.get("label").and_then(Value::as_str).ok_or(crate::StorageError::Profile)?;
            size += label.len() + 12;
            if size > BUDGET {
                return self.clear(p);
            }
            items.push(Item {
                label: label.to_owned(),
                folder: r
                    .get("folder")
                    .and_then(Value::as_bool)
                    .ok_or(crate::StorageError::Profile)?,
            });
        }
        let date = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| crate::StorageError::Profile)?
            .as_secs();
        let mut dirs = match self.load(p) {
            Ok(dirs) => dirs,
            Err(crate::StorageError::NoSnapshot) => Vec::new(),
            Err(e) => return Err(e),
        };
        dirs.retain(|entry| entry.path != path);
        dirs.insert(0, Snapshot { date, items, path: path.to_owned() });
        dirs.truncate(8);
        self.persist(p, dirs)
    }
    fn persist(&self, p: &Profile, mut dirs: Vec<Snapshot>) -> Result<()> {
        loop {
            let mut data = HEADER.to_vec();
            data.extend(postcard::to_allocvec(&dirs).map_err(|_| crate::StorageError::Profile)?);
            if data.len() <= BUDGET {
                return atomic(&self.path(p), &data);
            }
            if dirs.len() <= 1 {
                return self.clear(p);
            }
            dirs.pop();
        }
    }
    fn action(&self, action: &str, input: &str) -> Result<Value> {
        let mut book = self.book()?;
        match action {
            "savePlace" => {
                let req: Value =
                    serde_json::from_str(input).map_err(|_| crate::StorageError::Invalid)?;
                let field = |key: &str| {
                    req.get(key)
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .ok_or(crate::StorageError::Invalid)
                };
                let mut p = Profile {
                    id: ulid::Ulid::new().to_string(),
                    address: field("address")?,
                    user: field("user")?,
                    auth: field("auth")?,
                    implicit: req.get("implicit").and_then(Value::as_bool) == Some(true),
                };
                if !valid(&p) {
                    return Err(crate::StorageError::Invalid);
                }
                if let Some(old) =
                    book.connection.iter_mut().find(|v| v.address == p.address && v.user == p.user)
                {
                    p.id.clone_from(&old.id);
                    if p.auth != old.auth || p.implicit != old.implicit {
                        self.clear(old)?;
                    }
                    *old = p;
                } else if book.connection.len() < 128 {
                    book.connection.push(p);
                } else {
                    return Err(crate::StorageError::Limit);
                }
                self.save(&book)?;
            },
            "removePlace" => {
                let i = book
                    .connection
                    .iter()
                    .position(|p| p.id == input)
                    .ok_or(crate::StorageError::Changed)?;
                self.clear(&book.connection.remove(i))?;
                self.save(&book)?;
            },
            "snapshot" => {
                let (id, path) =
                    input.split_once('/').map_or((input, None), |(id, path)| (id, Some(path)));
                let p = book
                    .connection
                    .iter()
                    .find(|p| p.id == id)
                    .ok_or(crate::StorageError::Changed)?;
                let mut dirs = self.load(p)?;
                let pos = dirs
                    .iter()
                    .position(|item| path.is_none_or(|v| v == item.path))
                    .ok_or(crate::StorageError::NoSnapshot)?;
                let snap = dirs.remove(pos);
                let parent = snap.path.rsplit_once('/').map_or("", |(v, _)| v);
                let back = !snap.path.is_empty() && dirs.iter().any(|v| v.path == parent);
                let items = snap
                    .items
                    .iter()
                    .map(|item| {
                        let child = if snap.path.is_empty() {
                            item.label.clone()
                        } else {
                            format!("{}/{}", snap.path, item.label)
                        };
                        let cached = item.folder && dirs.iter().any(|v| v.path == child);
                        json!({"label":item.label,"folder":item.folder,"cached":cached})
                    })
                    .collect::<Vec<_>>();
                let response = json!({"offline":{"items":items,"id":id,"path":snap.path,"parent":parent,"back":back,"saved":snap.date,"offline":true,"scheme":p.address.split(':').next()}});
                dirs.insert(0, snap);
                self.persist(p, dirs)?;
                crate::metrics::cache_hit(&p.address);
                return Ok(response);
            },
            "places" => {},
            _ => return Err(crate::StorageError::Invalid),
        }
        Ok(json!({"places":book.connection}))
    }
}
/// # Errors: returns an error when the operation fails.
pub(super) fn action(action: &str, input: &str) -> Result<Value> {
    if action == "places" {
        let Ok(profile) = crate::profile::paths() else {
            return Ok(json!({"places":[]}));
        };
        let dir = profile.config.join("hics-files");
        let meta = match fs::symlink_metadata(&dir) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(json!({"places":[]})),
            Ok(m) if m.is_dir() && m.uid() == rustix::process::geteuid().as_raw() => m,
            _ => return Err(crate::StorageError::Profile),
        };
        if meta.mode() & 0o022 != 0 {
            return Err(crate::StorageError::Profile);
        }
        // Connections are published by atomic rename. A reader needs no writable store.
        return Ok(json!({"places":read_book(&dir)?.connection}));
    }
    Store::user()?.action(action, input)
}
/// # Errors: returns an error when the operation fails.
/// Store the most recent directory metadata of a previously saved account.
pub(super) fn record(address: &str, user: &str, path: &str, listing: &Value) -> Result<()> {
    let Ok(profile) = crate::profile::paths() else {
        return Ok(());
    };
    if !profile
        .config
        .join("hics-files/connections.toml")
        .try_exists()
        .map_err(|_| crate::StorageError::Profile)?
    {
        return Ok(());
    }
    let store = Store::user()?;
    let book = store.book()?;
    if let Some(p) = book.connection.iter().find(|p| p.address == address && p.user == user) {
        store.record(p, path, listing)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_place_survives_restart_without_credentials_or_payload() -> Result<()> {
        let temp = tempfile::tempdir().map_err(|_| crate::StorageError::Invalid)?;
        let open = || Store::new(temp.path().join("config"), temp.path().join("cache"));
        let request = json!({"address":"davs://server/docs/","user":"viewer","auth":"password","password":"NOT-STORED","token":"NOT-STORED"});
        let store = open()?;
        store.action("savePlace", &request.to_string())?;
        let p = &store.book()?.connection[0];
        let id = p.id.clone();
        let path = store.path(p);
        let listing = json!({"items":[{"label":"Notes","folder":true,"body":"NOT-STORED"}],"preview":"NOT-STORED"});
        store.record(p, "", &listing)?;
        for f in [store.dir.join("connections.toml"), path.clone()] {
            let data = fs::read(&f).map_err(|_| crate::StorageError::Invalid)?;
            assert!(
                !String::from_utf8_lossy(&data).contains("NOT-STORED"),
                "place storage serialized the forbidden credential sentinel"
            );
            assert_eq!(
                fs::metadata(f).map_err(|_| crate::StorageError::Invalid)?.mode() & 0o777,
                0o600
            );
        }
        drop(store);
        let store = open()?;
        let offline = store.action("snapshot", &id)?;
        assert_eq!(offline["offline"]["items"][0]["label"], "Notes");
        assert_eq!(store.action("upload", &id), Err(crate::StorageError::Invalid));
        let book = store.book()?;
        let place = &book.connection[0];
        for n in 0..12 {
            store.record(place, &format!("sub-{n}"), &listing)?;
        }
        assert_eq!(store.load(place)?.len(), 8);
        assert_eq!(
            store.action("snapshot", &format!("{id}/sub-0")),
            Err(crate::StorageError::NoSnapshot)
        );
        assert_eq!(store.action("snapshot", &id)?["offline"]["path"], "sub-11");
        store.action("removePlace", &id)?;
        hics_fm_test_fs::assert_absent!(path);
        assert!(
            store.book()?.connection.is_empty(),
            "removePlace left a connection after deleting snapshot {id:?}"
        );
        Ok(())
    }
    #[test]
    fn invalid_or_oversized_snapshots_are_discarded() -> Result<()> {
        let temp = tempfile::tempdir().map_err(|_| crate::StorageError::Invalid)?;
        let store = Store::new(temp.path().join("config"), temp.path().join("cache"))?;
        let p = Profile {
            id: ulid::Ulid::new().to_string(),
            address: "sftp://host/".into(),
            user: "x".into(),
            auth: "agent".into(),
            implicit: false,
        };
        let path = store.path(&p);
        for invalid in [b"HICS-LIST\x00".as_slice(), HEADER, b"bad"] {
            atomic(&path, invalid)?;
            assert_eq!(store.load(&p).err().map(crate::StorageError::code), Some("noSnapshot"));
            hics_fm_test_fs::assert_absent!(path);
        }
        let rows = vec![json!({"label":"a","folder":false}); MAX_ITEMS];
        store.record(&p, "", &json!({"items":rows}))?;
        assert_eq!(store.load(&p)?[0].items.len(), MAX_ITEMS);
        let f = fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .map_err(|_| crate::StorageError::Invalid)?;
        f.set_len(BUDGET as u64 + 1).map_err(|_| crate::StorageError::Limit)?;
        assert_eq!(store.load(&p).err().map(crate::StorageError::code), Some("noSnapshot"));
        hics_fm_test_fs::assert_absent!(path);
        let mut rows = rows;
        rows.push(json!({"label":"b","folder":false}));
        store.record(&p, "", &json!({"items":rows}))?;
        hics_fm_test_fs::assert_absent!(path);
        Ok(())
    }
}
