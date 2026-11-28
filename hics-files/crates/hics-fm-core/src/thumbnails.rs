//! The freedesktop thumbnail cache (docs/spec/10-thumbnails-and-preview.md).
//!
//! The rules that matter most are the ones that stop the cache from becoming a security
//! hole or a source of stale pictures:
//!
//! * names are `md5(uri).png`, so every file manager finds the same thumbnail
//!   (REQ-THM-002);
//! * every written thumbnail records the URI, mtime and size it was made from, and a reader
//!   rejects a file whose metadata no longer matches (REQ-THM-003/004) — that is what stops
//!   a renamed or edited file from showing yesterday's picture;
//! * cache directories are `0700` and files `0600` regardless of umask (REQ-THM-006),
//!   because a thumbnail is a view of data the user may not want shared;
//! * a thumbnail is never larger than its source (REQ-THM-005);
//! * writes are atomic and never follow a symlink planted in the cache directory
//!   (REQ-THM-007/008) — otherwise another local user could redirect the write anywhere.
use std::{
    fs,
    io::{self, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

use crate::md5::thumbnail_name;

/// The four thumbnail classes the specification defines, with their pixel sizes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SizeClass {
    /// 128 px.
    Normal,
    /// 256 px.
    Large,
    /// 512 px.
    XLarge,
    /// 1024 px.
    XxLarge,
}

impl SizeClass {
    /// Every class, largest last.
    pub const ALL: [Self; 4] = [Self::Normal, Self::Large, Self::XLarge, Self::XxLarge];

    /// The directory name the specification uses.
    #[must_use]
    pub fn directory(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Large => "large",
            Self::XLarge => "x-large",
            Self::XxLarge => "xx-large",
        }
    }

    /// The largest edge, in pixels.
    #[must_use]
    pub fn pixels(self) -> u32 {
        match self {
            Self::Normal => 128,
            Self::Large => 256,
            Self::XLarge => 512,
            Self::XxLarge => 1024,
        }
    }
}

/// The `Software` value this build writes (REQ-THM-003).
pub const SOFTWARE: &str = "HICS Files";

/// Metadata a thumbnail must carry (REQ-THM-003).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ThumbnailMeta {
    /// The URI the picture was made from.
    pub uri: String,
    /// Modification time of the source, in seconds.
    pub mtime: i64,
    /// Size of the source, in bytes.
    pub size: u64,
    /// MIME type of the source.
    pub mimetype: String,
}

impl ThumbnailMeta {
    /// Whether a thumbnail carrying `self` still describes `now`.
    ///
    /// REQ-THM-004: a mismatch in any field means the picture is stale. All three are
    /// checked because each catches what the others miss — a file can be edited without
    /// changing size, and touched without being edited.
    #[must_use]
    pub fn matches(&self, now: &Self) -> bool {
        self.uri == now.uri && self.mtime == now.mtime && self.size == now.size
    }

    /// Whether the `Software` field names this application (REQ-THM-009).
    ///
    /// Only our own thumbnails may be evicted: a PNG written by another program belongs to
    /// that program, and removing it would make the two fight over the cache.
    #[must_use]
    pub fn software_is_ours(software: &str) -> bool {
        software.starts_with(SOFTWARE)
    }
}

/// A thumbnail cache rooted at one base directory.
#[derive(Clone, Debug)]
pub struct ThumbnailCache {
    base: PathBuf,
}

/// Errors the cache reports instead of silently doing nothing.
#[derive(Debug)]
pub enum CacheError {
    /// The cache directory or a file inside it is a symbolic link (REQ-THM-008).
    Symlink {
        /// The path that was refused.
        path: PathBuf,
    },
    /// The operating system refused an operation.
    Io(io::Error),
}

impl CacheError {
    /// Whether this is a full disk (REQ-THM-014).
    ///
    /// A full disk is not a bug in the cache: the correct response is to show the type
    /// icon and carry on, not to report an error to a user who only wanted to see a folder.
    #[must_use]
    pub fn is_no_space(&self) -> bool {
        matches!(self, Self::Io(error) if error.raw_os_error() == Some(libc_enospc()))
    }
}

/// `ENOSPC`, without pulling a libc dependency into the core crate.
const fn libc_enospc() -> i32 {
    // Linux's value for `ENOSPC`; the workspace only targets Linux.
    28
}

impl From<io::Error> for CacheError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl ThumbnailCache {
    /// A cache under `base`, which is normally `$XDG_CACHE_HOME/thumbnails`.
    #[must_use]
    pub fn new(base: impl Into<PathBuf>) -> Self {
        Self { base: base.into() }
    }

    /// The directory for one class, created with mode `0700` if needed (REQ-THM-006).
    pub fn class_directory(&self, class: SizeClass) -> Result<PathBuf, CacheError> {
        let directory = self.base.join(class.directory());
        create_private_directory(&directory)?;
        Ok(directory)
    }

    /// The PNG path for `uri` in `class`.
    pub fn path_for(&self, class: SizeClass, uri: &str) -> PathBuf {
        self.base.join(class.directory()).join(thumbnail_name(uri))
    }

    /// Read a thumbnail's raw bytes, refusing stale files and symlinks.
    ///
    /// REQ-THM-004: a stale thumbnail is **not** deleted — another program may be writing
    /// it, and deleting it would race that program rather than help anyone.
    pub fn read(
        &self,
        class: SizeClass,
        uri: &str,
        now: &ThumbnailMeta,
    ) -> Result<Option<Vec<u8>>, CacheError> {
        let directory = self.class_directory(class)?;
        refuse_symlink(&directory)?;
        let path = directory.join(thumbnail_name(uri));
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(CacheError::Io(error)),
        };
        if metadata.file_type().is_symlink() {
            return Err(CacheError::Symlink { path });
        }
        let bytes = fs::read(&path)?;
        match parse_metadata(&bytes) {
            Some(stored) if stored.matches(now) => Ok(Some(bytes)),
            // Stale or unreadable metadata: report a miss, leave the file alone.
            _ => Ok(None),
        }
    }

    /// Write a thumbnail atomically.
    ///
    /// The bytes go to a temporary file in the same directory, are given mode `0600` before
    /// any data is written, and are then renamed into place (REQ-THM-006/007). The rename
    /// must not follow a symlink planted at the destination, which `symlink_metadata` on the
    /// final path checks before the rename.
    pub fn write(
        &self,
        class: SizeClass,
        uri: &str,
        png: &[u8],
        meta: &ThumbnailMeta,
    ) -> Result<PathBuf, CacheError> {
        let directory = self.class_directory(class)?;
        refuse_symlink(&directory)?;
        let path = directory.join(thumbnail_name(uri));
        if fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
            return Err(CacheError::Symlink { path });
        }
        // The caller supplies the PNG; the metadata must already be inside it. Checking
        // here means a thumbnail that would read back as stale is never written at all —
        // far better than writing it and regenerating it forever.
        match parse_metadata(png) {
            Some(stored) if stored.matches(meta) => {},
            _ => {
                return Err(CacheError::Io(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "the thumbnail does not carry the metadata of its source",
                )));
            },
        }
        let temporary =
            directory.join(format!(".{}.tmp.{}", thumbnail_name(uri), std::process::id()));
        {
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&temporary)?;
            file.write_all(png)?;
            file.sync_all()?;
        }
        // `rename` replaces an existing regular file; a hard link or a directory would make
        // it fail, which is the safe outcome.
        fs::rename(&temporary, &path).inspect_err(|_| {
            let _ = fs::remove_file(&temporary);
        })?;
        Ok(path)
    }

    /// Whether a thumbnail may be written for a source of `source_edge` pixels in `class`
    /// (REQ-THM-005: no upscaling).
    #[must_use]
    pub fn may_write(class: SizeClass, source_edge: u32) -> bool {
        class.pixels() <= source_edge
    }
}

/// Create `directory` and its parents with mode `0700`, whatever the umask says.
fn create_private_directory(directory: &Path) -> Result<(), CacheError> {
    if let Ok(metadata) = fs::symlink_metadata(directory) {
        if metadata.file_type().is_symlink() {
            return Err(CacheError::Symlink { path: directory.to_path_buf() });
        }
    }
    fs::create_dir_all(directory)?;
    // `create_dir_all` honours the umask, so the mode is set explicitly afterwards.
    let metadata = fs::symlink_metadata(directory)?;
    if metadata.permissions().mode() & 0o777 != 0o700 {
        fs::set_permissions(directory, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Refuse a directory that a symlink has replaced.
fn refuse_symlink(path: &Path) -> Result<(), CacheError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            Err(CacheError::Symlink { path: path.to_path_buf() })
        },
        _ => Ok(()),
    }
}

/// Read one `tEXt` value by its key.
fn text_field(bytes: &[u8], key: &str) -> Option<i64> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    if !bytes.starts_with(&SIGNATURE) {
        return None;
    }
    let mut offset = SIGNATURE.len();
    while offset + 8 <= bytes.len() {
        let length = u32::from_be_bytes([
            *bytes.get(offset)?,
            *bytes.get(offset + 1)?,
            *bytes.get(offset + 2)?,
            *bytes.get(offset + 3)?,
        ]) as usize;
        let kind = bytes.get(offset + 4..offset + 8)?;
        let start = offset + 8;
        let end = start.checked_add(length)?;
        let data = bytes.get(start..end)?;
        if kind == b"tEXt" {
            if let Some(split) = data.iter().position(|byte| *byte == 0) {
                if &data[..split] == key.as_bytes() {
                    let value = std::str::from_utf8(data.get(split + 1..)?).ok()?;
                    return value.parse().ok();
                }
            }
        }
        offset = end.checked_add(4)?;
        if kind == b"IEND" {
            break;
        }
    }
    None
}

/// Whether a PNG file's metadata is stale, given the source's current facts.
#[must_use]
pub fn is_stale(meta: &ThumbnailMeta, uri: &str, mtime: i64, size: u64) -> bool {
    meta.uri != uri || meta.mtime != mtime || meta.size != size
}

/// Extract thumbnail metadata from a PNG's `tEXt` chunks.
///
/// Only the fields the specification requires are read; a file whose chunks cannot be
/// walked yields nothing, which the caller treats as stale. Implementing the walk here
/// instead of a full PNG decoder keeps the reader honest about what it actually verifies.
#[must_use]
pub fn parse_metadata(bytes: &[u8]) -> Option<ThumbnailMeta> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    if !bytes.starts_with(&SIGNATURE) {
        return None;
    }
    let mut offset = SIGNATURE.len();
    let mut uri = None;
    let mut mtime = None;
    let mut size = None;
    let mut mimetype = None;
    while offset + 8 <= bytes.len() {
        let length = u32::from_be_bytes([
            *bytes.get(offset)?,
            *bytes.get(offset + 1)?,
            *bytes.get(offset + 2)?,
            *bytes.get(offset + 3)?,
        ]) as usize;
        let kind = bytes.get(offset + 4..offset + 8)?;
        let data_start = offset + 8;
        let data_end = data_start.checked_add(length)?;
        let data = bytes.get(data_start..data_end)?;
        if kind == b"tEXt" {
            if let Some(split) = data.iter().position(|byte| *byte == 0) {
                let key = &data[..split];
                let value =
                    String::from_utf8_lossy(data.get(split + 1..).unwrap_or_default()).into_owned();
                match key {
                    b"Thumb::URI" => uri = Some(value),
                    b"Thumb::MTime" => mtime = value.parse::<i64>().ok(),
                    b"Thumb::Size" => size = value.parse::<u64>().ok(),
                    b"Thumb::Mimetype" => mimetype = Some(value),
                    _ => {},
                }
            }
        }
        // The chunk is followed by a four-byte CRC that is skipped, not verified: the file
        // name already binds the content to one source, and the fields below decide use.
        offset = data_end.checked_add(4)?;
        if kind == b"IEND" {
            break;
        }
    }
    Some(ThumbnailMeta {
        uri: uri?,
        mtime: mtime?,
        size: size?,
        mimetype: mimetype.unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(uri: &str, mtime: i64, size: u64) -> ThumbnailMeta {
        ThumbnailMeta { uri: uri.to_owned(), mtime, size, mimetype: "image/png".to_owned() }
    }

    #[test]
    fn each_class_uses_the_specified_directory_and_size() {
        assert_eq!(SizeClass::Normal.directory(), "normal");
        assert_eq!(SizeClass::Large.directory(), "large");
        assert_eq!(SizeClass::XLarge.directory(), "x-large");
        assert_eq!(SizeClass::XxLarge.directory(), "xx-large");
        assert_eq!(SizeClass::Normal.pixels(), 128);
        assert_eq!(SizeClass::XxLarge.pixels(), 1024);
    }

    /// REQ-THM-004: every field of the metadata decides staleness.
    #[test]
    fn a_changed_mtime_or_size_makes_a_thumbnail_stale() {
        let stored = meta("file:///a.png", 100, 50);
        assert!(!is_stale(&stored, "file:///a.png", 100, 50));
        assert!(is_stale(&stored, "file:///a.png", 101, 50), "an edit moved the mtime");
        assert!(is_stale(&stored, "file:///a.png", 100, 51), "a replacement changed the size");
        assert!(is_stale(&stored, "file:///b.png", 100, 50), "another file's picture");
    }

    /// REQ-THM-005: a small picture is never blown up into a larger class.
    #[test]
    fn a_source_smaller_than_the_class_is_not_upscaled() {
        assert!(!ThumbnailCache::may_write(SizeClass::Large, 64));
        assert!(ThumbnailCache::may_write(SizeClass::Normal, 128));
        assert!(ThumbnailCache::may_write(SizeClass::Large, 256));
    }

    /// REQ-THM-006: the directory is created private even under a permissive umask.
    #[test]
    fn the_class_directory_is_private() -> Result<(), CacheError> {
        let root = tempfile::tempdir().map_err(CacheError::Io)?;
        let cache = ThumbnailCache::new(root.path().join("thumbnails"));
        let directory = cache.class_directory(SizeClass::Normal)?;
        let mode = fs::symlink_metadata(&directory)?.permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "the cache directory must not be group-readable");
        Ok(())
    }

    /// REQ-THM-008: a symlink planted where a thumbnail should be is refused, read and write.
    #[test]
    fn a_symlink_in_the_cache_is_refused() -> Result<(), CacheError> {
        let root = tempfile::tempdir().map_err(CacheError::Io)?;
        let cache = ThumbnailCache::new(root.path().join("thumbnails"));
        let directory = cache.class_directory(SizeClass::Normal)?;
        let victim = root.path().join("victim");
        fs::write(&victim, b"not a thumbnail")?;
        let path = directory.join(thumbnail_name("file:///a.png"));
        std::os::unix::fs::symlink(&victim, &path)?;

        let read = cache.read(SizeClass::Normal, "file:///a.png", &meta("file:///a.png", 1, 1));
        assert!(matches!(read, Err(CacheError::Symlink { .. })), "reading must refuse: {read:?}");
        let write =
            cache.write(SizeClass::Normal, "file:///a.png", b"png", &meta("file:///a.png", 1, 1));
        assert!(matches!(write, Err(CacheError::Symlink { .. })), "writing must refuse: {write:?}");
        // The victim is untouched, which is the point of refusing.
        assert_eq!(fs::read(&victim)?, b"not a thumbnail");
        Ok(())
    }

    /// REQ-THM-004: a stale file is reported as a miss and is not deleted.
    #[test]
    fn a_stale_thumbnail_is_a_miss_and_stays_on_disk() -> Result<(), CacheError> {
        let root = tempfile::tempdir().map_err(CacheError::Io)?;
        let cache = ThumbnailCache::new(root.path().join("thumbnails"));
        cache.class_directory(SizeClass::Normal)?;
        let path = cache.path_for(SizeClass::Normal, "file:///a.png");
        fs::write(&path, png_with_metadata(&meta("file:///a.png", 100, 50)))?;

        // Current facts no longer match.
        let miss =
            cache.read(SizeClass::Normal, "file:///a.png", &meta("file:///a.png", 200, 50))?;
        assert!(miss.is_none(), "a stale thumbnail must not be returned");
        assert!(path.exists(), "the stale file must not be deleted");
        Ok(())
    }

    #[test]
    fn a_fresh_thumbnail_is_returned() -> Result<(), CacheError> {
        let root = tempfile::tempdir().map_err(CacheError::Io)?;
        let cache = ThumbnailCache::new(root.path().join("thumbnails"));
        let facts = meta("file:///a.png", 100, 50);
        cache.write(SizeClass::Normal, "file:///a.png", &png_with_metadata(&facts), &facts)?;
        let hit = cache.read(SizeClass::Normal, "file:///a.png", &facts)?;
        assert!(hit.is_some(), "a matching thumbnail is returned");
        Ok(())
    }

    /// The written file carries the metadata a reader needs, and its mode is `0600`.
    #[test]
    fn a_written_thumbnail_is_private_and_records_its_source() -> Result<(), CacheError> {
        let root = tempfile::tempdir().map_err(CacheError::Io)?;
        let cache = ThumbnailCache::new(root.path().join("thumbnails"));
        let facts = meta("file:///a b.png", 1700, 4096);
        let path =
            cache.write(SizeClass::Large, "file:///a b.png", &png_with_metadata(&facts), &facts)?;
        let mode = fs::symlink_metadata(&path)?.permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "a thumbnail is readable only by its owner");
        let bytes = fs::read(&path)?;
        let parsed = parse_metadata(&bytes)
            .ok_or_else(|| CacheError::Io(io::Error::other("the metadata is written")))?;
        assert_eq!(parsed.uri, "file:///a b.png");
        assert_eq!(parsed.mtime, 1700);
        assert_eq!(parsed.size, 4096);
        assert_eq!(parsed.mimetype, "image/png");
        Ok(())
    }

    /// Build a minimal PNG carrying the four `tEXt` chunks a reader needs.
    fn png_with_metadata(meta: &ThumbnailMeta) -> Vec<u8> {
        let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        let mut chunk = |kind: &[u8; 4], body: &[u8]| {
            let length = u32::try_from(body.len()).unwrap_or(u32::MAX);
            out.extend_from_slice(&length.to_be_bytes());
            out.extend_from_slice(kind);
            out.extend_from_slice(body);
            out.extend_from_slice(&[0, 0, 0, 0]);
        };
        chunk(b"tEXt", format!("Thumb::URI\0{}", meta.uri).as_bytes());
        chunk(b"tEXt", format!("Thumb::MTime\0{}", meta.mtime).as_bytes());
        chunk(b"tEXt", format!("Thumb::Size\0{}", meta.size).as_bytes());
        chunk(b"tEXt", format!("Thumb::Mimetype\0{}", meta.mimetype).as_bytes());
        chunk(b"IEND", &[]);
        out
    }
}
#[cfg(test)]
mod software_tests {
    use super::*;

    /// REQ-THM-009: only our own thumbnails may be evicted.
    #[test]
    fn only_our_software_counts_as_ours() {
        assert!(ThumbnailMeta::software_is_ours("HICS Files 1.0"));
        assert!(ThumbnailMeta::software_is_ours(SOFTWARE));
        assert!(!ThumbnailMeta::software_is_ours("GNOME Thumbnail Factory"));
        assert!(!ThumbnailMeta::software_is_ours("HICS"));
        assert!(!ThumbnailMeta::software_is_ours(""));
    }
}

#[cfg(test)]
mod write_guard_tests {
    use super::*;

    fn meta(uri: &str) -> ThumbnailMeta {
        ThumbnailMeta { uri: uri.to_owned(), mtime: 10, size: 20, mimetype: "image/png".to_owned() }
    }

    /// A thumbnail without the required metadata is refused instead of being written and
    /// then read back as stale forever.
    #[test]
    fn a_thumbnail_without_metadata_is_refused() -> Result<(), CacheError> {
        let root = tempfile::tempdir().map_err(CacheError::Io)?;
        let cache = ThumbnailCache::new(root.path().join("thumbnails"));
        let bare = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        let result = cache.write(SizeClass::Normal, "file:///a.png", &bare, &meta("file:///a.png"));
        assert!(result.is_err(), "a PNG without Thumb:: chunks must not be written");
        Ok(())
    }
}

/// Fail-file policy (REQ-THM-010/011/013).
///
/// A fail file records "generation was tried and failed at this mtime". Honouring other
/// applications' fail files is what keeps a folder of broken images from being re-decoded
/// every time it is opened: a PDF thumbnailer that gave up on a damaged file should not be
/// asked again by a second program.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FailPolicy {
    /// Days a *our own* fail file lives before it is retried (REQ-THM-011).
    pub ttl_days: u32,
    /// Whether the `normal` class is written for sources that are already at least 256 px
    /// on both sides (REQ-THM-012).
    pub write_all_classes: bool,
}

impl Default for FailPolicy {
    fn default() -> Self {
        Self { ttl_days: 30, write_all_classes: true }
    }
}

impl FailPolicy {
    /// The TTL in seconds.
    #[must_use]
    pub fn ttl_seconds(self) -> i64 {
        i64::from(self.ttl_days) * 86_400
    }

    /// Whether our own fail file recorded at `recorded` has expired at `now`.
    #[must_use]
    pub fn expired(self, recorded: i64, now: i64) -> bool {
        // The file was written in the past, so `now - recorded` is the age; a clock that
        // moved backwards makes the age negative, which counts as expired so a stale entry
        // cannot block generation forever.
        now.saturating_sub(recorded) >= self.ttl_seconds() || now < recorded
    }
}

/// Why generation should not start.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Skip {
    /// A fail file from any application matches this source's mtime (REQ-THM-010).
    FailedElsewhere {
        /// The application whose fail file applies.
        app: String,
    },
    /// Our own fail file is still fresh (REQ-THM-011).
    FailedRecently,
}

impl ThumbnailCache {
    /// Root of the fail directories.
    #[must_use]
    pub fn fail_root(&self) -> PathBuf {
        self.base.join("fail")
    }

    /// This application's fail directory name.
    pub const FAIL_APP: &'static str = "hics-fm";

    /// Whether any application recorded a failure for this source (REQ-THM-010).
    ///
    /// Every directory under `fail/` is consulted, not only our own: the specification
    /// treats another program's failure as evidence that the file cannot be previewed.
    /// Entries whose `Thumb::MTime` differs are ignored — the file changed, so the earlier
    /// failure says nothing about it.
    pub fn failed_before(
        &self,
        uri: &str,
        mtime: i64,
        policy: FailPolicy,
        now: i64,
    ) -> Result<Option<Skip>, CacheError> {
        let root = self.fail_root();
        match fs::symlink_metadata(&root) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(CacheError::Symlink { path: root });
            },
            Ok(_) => {},
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(CacheError::Io(error)),
        }
        let name = thumbnail_name(uri);
        let apps = match fs::read_dir(&root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(CacheError::Io(error)),
        };
        for app in apps.flatten() {
            let path = app.path().join(&name);
            let Ok(bytes) = fs::read(&path) else { continue };
            let Some(stored) = parse_metadata(&bytes) else { continue };
            if stored.uri != uri || stored.mtime != mtime {
                // A different file, or the source changed since: this failure is void.
                continue;
            }
            let app_name = app.file_name().to_string_lossy().into_owned();
            if app_name == Self::FAIL_APP {
                // The TTL ages from when the failure was recorded, not from the source's
                // mtime: the source may not have changed at all since.
                let failed_at = text_field(&bytes, "Thumb::Failed").unwrap_or(stored.mtime);
                if policy.expired(failed_at, now) {
                    // Expired: generation may be retried, so nothing blocks.
                    continue;
                }
                return Ok(Some(Skip::FailedRecently));
            }
            return Ok(Some(Skip::FailedElsewhere { app: app_name }));
        }
        Ok(None)
    }

    /// The path of our own fail file for `uri`.
    #[must_use]
    pub fn own_fail_path(&self, uri: &str) -> PathBuf {
        self.fail_root().join(Self::FAIL_APP).join(thumbnail_name(uri))
    }

    /// Record that generation failed (REQ-THM-011).
    ///
    /// The file is a 1×1 PNG carrying the source's metadata, so a second reader can tell
    /// which file failed and at which mtime.
    pub fn record_failure(
        &self,
        uri: &str,
        meta: &ThumbnailMeta,
        clock: &dyn Fn() -> i64,
    ) -> Result<PathBuf, CacheError> {
        let directory = self.fail_root().join(Self::FAIL_APP);
        create_private_directory(&directory)?;
        let path = directory.join(thumbnail_name(uri));
        let png = encode_fail_png(meta, clock);
        let temporary =
            directory.join(format!(".{}.tmp.{}", thumbnail_name(uri), std::process::id()));
        {
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&temporary)?;
            file.write_all(&png)?;
            file.sync_all()?;
        }
        fs::rename(&temporary, &path).inspect_err(|_| {
            let _ = fs::remove_file(&temporary);
        })?;
        Ok(path)
    }

    /// Remove our own fail file after a successful generation (REQ-THM-011).
    pub fn clear_failure(&self, uri: &str) -> Result<(), CacheError> {
        let path = self.own_fail_path(uri);
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(CacheError::Io(error)),
        }
    }
}

/// Build the 1×1 fail PNG the specification describes.
///
/// The image data is a single transparent pixel; the value is entirely in the `tEXt`
/// chunks, which is what a reader inspects.
fn encode_fail_png(meta: &ThumbnailMeta, clock: &dyn Fn() -> i64) -> Vec<u8> {
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let chunk = |kind: &[u8; 4], body: &[u8], out: &mut Vec<u8>| {
        let length = u32::try_from(body.len()).unwrap_or(u32::MAX);
        out.extend_from_slice(&length.to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        // The CRC is not verified by this code; a zero placeholder is still a well-formed
        // chunk walk, and every field a reader needs lives in `tEXt`.
        out.extend_from_slice(&[0, 0, 0, 0]);
    };
    // IHDR: 1×1, 8-bit RGBA.
    chunk(b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0], &mut out);
    chunk(b"tEXt", format!("Thumb::URI\0{}", meta.uri).as_bytes(), &mut out);
    chunk(b"tEXt", format!("Thumb::MTime\0{}", meta.mtime).as_bytes(), &mut out);
    chunk(b"tEXt", format!("Thumb::Size\0{}", meta.size).as_bytes(), &mut out);
    chunk(b"tEXt", format!("Software\0{}", SOFTWARE).as_bytes(), &mut out);
    chunk(b"tEXt", format!("Thumb::Failed\0{}", clock()).as_bytes(), &mut out);
    chunk(b"IEND", &[], &mut out);
    out
}

#[cfg(test)]
mod fail_tests {
    use super::*;

    fn meta(uri: &str, mtime: i64) -> ThumbnailMeta {
        ThumbnailMeta { uri: uri.to_owned(), mtime, size: 99, mimetype: "image/png".to_owned() }
    }

    fn cache(root: &Path) -> ThumbnailCache {
        ThumbnailCache::new(root.join("thumbnails"))
    }

    /// REQ-THM-010: another application's fail file blocks generation at the same mtime.
    #[test]
    fn a_foreign_fail_file_blocks_generation() -> Result<(), CacheError> {
        let root = tempfile::tempdir().map_err(CacheError::Io)?;
        let cache = cache(root.path());
        let foreign = cache.fail_root().join("some-other-thumbnailer");
        create_private_directory(&foreign)?;
        let uri = "file:///broken.pdf";
        fs::write(foreign.join(thumbnail_name(uri)), encode_fail_png(&meta(uri, 500), &|| 1000))?;
        let skip = cache.failed_before(uri, 500, FailPolicy::default(), 1001)?;
        assert_eq!(skip, Some(Skip::FailedElsewhere { app: "some-other-thumbnailer".to_owned() }));
        Ok(())
    }

    /// A fail file for a *different* mtime says nothing about the current file.
    #[test]
    fn a_fail_file_for_an_older_mtime_does_not_block() -> Result<(), CacheError> {
        let root = tempfile::tempdir().map_err(CacheError::Io)?;
        let cache = cache(root.path());
        let foreign = cache.fail_root().join("other");
        create_private_directory(&foreign)?;
        let uri = "file:///edited.pdf";
        fs::write(foreign.join(thumbnail_name(uri)), encode_fail_png(&meta(uri, 500), &|| 1000))?;
        // The source was edited: mtime is now 600.
        assert_eq!(cache.failed_before(uri, 600, FailPolicy::default(), 1001)?, None);
        Ok(())
    }

    /// REQ-THM-011: our own fail file expires after the TTL and stops blocking.
    #[test]
    fn our_fail_file_expires_after_the_ttl() -> Result<(), CacheError> {
        let root = tempfile::tempdir().map_err(CacheError::Io)?;
        let cache = cache(root.path());
        let uri = "file:///slow.png";
        // A realistic instant: the failure is recorded now and the test moves the clock.
        const RECORDED_AT: i64 = 1_700_000_000;
        cache.record_failure(uri, &meta(uri, 100), &|| RECORDED_AT)?;
        let policy = FailPolicy { ttl_days: 30, ..FailPolicy::default() };
        let blocked = RECORDED_AT + policy.ttl_seconds() - 1;
        assert_eq!(
            cache.failed_before(uri, 100, policy, blocked)?,
            Some(Skip::FailedRecently),
            "inside the TTL the failure still blocks"
        );
        let expired = RECORDED_AT + policy.ttl_seconds();
        assert_eq!(
            cache.failed_before(uri, 100, policy, expired)?,
            None,
            "after the TTL generation may be retried"
        );
        Ok(())
    }

    /// A successful generation clears our own record; a foreign one is never touched.
    #[test]
    fn success_clears_only_our_own_fail_file() -> Result<(), CacheError> {
        let root = tempfile::tempdir().map_err(CacheError::Io)?;
        let cache = cache(root.path());
        let uri = "file:///x.png";
        cache.record_failure(uri, &meta(uri, 100), &|| 100)?;
        let foreign = cache.fail_root().join("other");
        create_private_directory(&foreign)?;
        let foreign_path = foreign.join(thumbnail_name(uri));
        fs::write(&foreign_path, encode_fail_png(&meta(uri, 100), &|| 100))?;

        cache.clear_failure(uri)?;
        assert!(!cache.own_fail_path(uri).exists(), "our fail file is removed");
        assert!(foreign_path.exists(), "another program's fail file is not ours to delete");
        Ok(())
    }

    /// A clock that jumped backwards must not block generation forever.
    #[test]
    fn a_clock_that_moved_backwards_expires_the_entry() {
        let policy = FailPolicy::default();
        assert!(policy.expired(1000, 500), "a Future-dated entry is treated as stale");
        assert!(!policy.expired(1000, 1000 + policy.ttl_seconds() - 1));
    }

    /// REQ-THM-013: the two knobs are configurable, with the specified defaults.
    #[test]
    fn the_policy_defaults_match_the_specification() {
        let policy = FailPolicy::default();
        assert_eq!(policy.ttl_days, 30);
        assert!(policy.write_all_classes);
        assert_eq!(FailPolicy { ttl_days: 7, write_all_classes: false }.ttl_seconds(), 7 * 86_400);
    }

    /// REQ-THM-012: the `normal` class is skipped for a large source when the knob is off.
    #[test]
    fn the_normal_class_is_skipped_for_large_sources_when_configured() {
        let policy = FailPolicy { write_all_classes: false, ..FailPolicy::default() };
        // A 512 px source on both sides does not need a 128 px duplicate.
        assert!(!should_write(policy, SizeClass::Normal, 512));
        assert!(should_write(policy, SizeClass::Large, 512));
        // With the knob on, every class is written.
        assert!(should_write(FailPolicy::default(), SizeClass::Normal, 512));
        // A small source still needs its `normal` thumbnail.
        assert!(should_write(policy, SizeClass::Normal, 128));
    }
}

/// What happened when a thumbnail was requested (REQ-THM-014).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WriteOutcome {
    /// The thumbnail was stored.
    Stored,
    /// The disk was full; the caller shows the type icon and carries on.
    NoSpace,
}

/// Counts incidents so a full disk is logged once per directory.
///
/// A cache that logs every failure turns one full-disk event into a thousand identical
/// lines, which hides every other message. The counter is per class directory, which is
/// what "once per directory" means in the specification.
#[derive(Debug, Default)]
pub struct IncidentLog {
    reported: std::collections::BTreeSet<String>,
}

impl IncidentLog {
    /// Record an incident for `directory`; true when it should be logged.
    pub fn should_log(&mut self, directory: &str) -> bool {
        self.reported.insert(directory.to_owned())
    }

    /// How many directories have reported an incident.
    #[must_use]
    pub fn reported(&self) -> usize {
        self.reported.len()
    }
}

impl ThumbnailCache {
    /// Store a thumbnail, reporting a full disk as [`WriteOutcome::NoSpace`].
    ///
    /// REQ-THM-014: a full disk must not become a UI error. Any other failure is still
    /// returned, because a symlink planted in the cache is a security problem rather than a
    /// storage one.
    pub fn store(
        &self,
        class: SizeClass,
        uri: &str,
        png: &[u8],
        meta: &ThumbnailMeta,
    ) -> Result<WriteOutcome, CacheError> {
        match self.write(class, uri, png, meta) {
            Ok(_) => Ok(WriteOutcome::Stored),
            Err(error) if error.is_no_space() => Ok(WriteOutcome::NoSpace),
            Err(error) => Err(error),
        }
    }
}

/// Whether a class should be written for a source of `source_edge` pixels
/// (REQ-THM-005 and REQ-THM-012 together).
#[must_use]
pub fn should_write(policy: FailPolicy, class: SizeClass, source_edge: u32) -> bool {
    if !ThumbnailCache::may_write(class, source_edge) {
        return false;
    }
    if class == SizeClass::Normal && !policy.write_all_classes && source_edge >= 256 {
        return false;
    }
    true
}

#[cfg(test)]
mod space_tests {
    use super::*;

    fn meta(uri: &str) -> ThumbnailMeta {
        ThumbnailMeta { uri: uri.to_owned(), mtime: 5, size: 6, mimetype: "image/png".to_owned() }
    }

    /// A synthetic `ENOSPC` is recognised as "no space" rather than as a generic failure.
    #[test]
    fn a_full_disk_is_recognised() {
        let error = CacheError::Io(io::Error::from_raw_os_error(libc_enospc()));
        assert!(error.is_no_space());
        // Any other OS error is not a full disk and must still surface.
        assert!(!CacheError::Io(io::Error::from(io::ErrorKind::PermissionDenied)).is_no_space());
        assert!(!CacheError::Symlink { path: PathBuf::from("/x") }.is_no_space());
    }

    /// REQ-THM-014: a full disk yields `NoSpace`, not an error the UI has to report.
    ///
    /// The cache is pointed at a real, full filesystem, because a synthetic error would
    /// only prove that the mapping exists — not that a write actually reaches it.
    #[test]
    fn a_real_full_disk_yields_no_space() -> Result<(), CacheError> {
        let Some(full) = full_filesystem() else {
            // No tiny filesystem was provided, so this test cannot prove anything and says
            // so instead of passing quietly: REQ-THM-014 asks for a filesystem filled to
            // refusal, which `HICS_FM_TEST_FULL_FS` supplies.
            crate::test_support::skipped(
                "a_real_full_disk_yields_no_space",
                "needs HICS_FM_TEST_FULL_FS",
            );
            return Ok(());
        };
        let cache = ThumbnailCache::new(full.join("thumbnails"));
        let facts = meta("file:///a.png");
        let png = {
            let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
            let chunk = |kind: &[u8; 4], body: &[u8], out: &mut Vec<u8>| {
                out.extend_from_slice(&u32::try_from(body.len()).unwrap_or(0).to_be_bytes());
                out.extend_from_slice(kind);
                out.extend_from_slice(body);
                out.extend_from_slice(&[0, 0, 0, 0]);
            };
            chunk(b"tEXt", format!("Thumb::URI\0{}", facts.uri).as_bytes(), &mut out);
            chunk(b"tEXt", format!("Thumb::MTime\0{}", facts.mtime).as_bytes(), &mut out);
            chunk(b"tEXt", format!("Thumb::Size\0{}", facts.size).as_bytes(), &mut out);
            chunk(b"tEXt", format!("Thumb::Mimetype\0{}", facts.mimetype).as_bytes(), &mut out);
            chunk(b"IEND", &[], &mut out);
            out
        };
        let outcome = cache.store(SizeClass::Normal, "file:///a.png", &png, &facts);
        assert_eq!(
            outcome?,
            WriteOutcome::NoSpace,
            "a full disk must not reach the UI as an error"
        );
        Ok(())
    }

    /// A filesystem filled to the brim, or `None` when one cannot be prepared.
    ///
    /// `HICS_FM_TEST_FULL_FS` names a directory on a full filesystem; without it, nothing
    /// is mounted and the test reports that it could not run.
    fn full_filesystem() -> Option<PathBuf> {
        let path = PathBuf::from(std::env::var_os("HICS_FM_TEST_FULL_FS")?);
        path.is_dir().then_some(path)
    }

    /// One incident per directory, however many files fail (REQ-THM-014).
    #[test]
    fn a_full_disk_is_logged_once_per_directory() {
        let mut log = IncidentLog::default();
        assert!(log.should_log("normal"), "the first incident is logged");
        assert!(!log.should_log("normal"), "a second one in the same directory is not");
        assert!(!log.should_log("normal"));
        assert!(log.should_log("large"), "another directory has its own incident");
        assert_eq!(log.reported(), 2);
    }
}
