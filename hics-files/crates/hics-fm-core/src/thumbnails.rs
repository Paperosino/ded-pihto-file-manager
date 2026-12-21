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
use crate::{
    md5::thumbnail_name,
    thumbnail_io::{CacheDir, MAX_FAIL_BYTES, MAX_PNG_BYTES},
};
use std::{ffi::OsStr, io, path::PathBuf};
#[cfg(test)]
use std::{fs, os::unix::fs::PermissionsExt, path::Path};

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

/// The `Software` value this build writes (REQ-THM-003): `HICS Files <version>`.
pub const SOFTWARE: &str = concat!("HICS Files ", env!("CARGO_PKG_VERSION"));

/// Metadata a thumbnail must carry (REQ-THM-003).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ThumbnailMeta {
    /// The URI the picture was made from.
    pub uri: String,
    /// Modification time of the source, in seconds.
    pub mtime: i64,
    /// Size of the source in bytes, or `None` when a foreign TMS thumbnail
    /// omitted the optional `Thumb::Size` field.
    pub size: Option<u64>,
    /// MIME type of the source.
    pub mime_type: String,
}

impl ThumbnailMeta {
    /// Whether a thumbnail carrying `self` still describes `now`.
    ///
    /// REQ-THM-004: a mismatch in any field means the picture is stale. All three are
    /// checked because each catches what the others miss — a file can be edited without
    /// changing size, and touched without being edited.
    #[must_use]
    pub fn matches(&self, now: &Self) -> bool {
        self.uri == now.uri
            && self.mtime == now.mtime
            && self.size.is_none_or(|size| now.size == Some(size))
    }

    /// Whether the `Software` field names this application (REQ-THM-009).
    ///
    /// Only our own thumbnails may be evicted: a PNG written by another program belongs to
    /// that program, and removing it would make the two fight over the cache.
    #[must_use]
    pub fn software_is_ours(software: &str) -> bool {
        software == SOFTWARE
            || software.strip_prefix("HICS Files ").is_some_and(|version| !version.is_empty())
    }
}

/// A thumbnail cache rooted at one base directory.
#[derive(Clone, Debug)]
pub struct ThumbnailCache {
    base: PathBuf,
}

/// Errors the cache reports instead of silently doing nothing.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum CacheError {
    /// Legacy explicit symlink error. Descriptor operations may instead return
    /// `Io` with ELOOP/ENOTDIR; callers should treat both as refused cache input.
    #[error("cache.symlink path={path:?}")]
    Symlink {
        /// The path that was refused.
        path: PathBuf,
    },
    /// The operating system refused an operation.
    #[error(transparent)]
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
        CacheDir::open(&self.base, &[OsStr::new(class.directory())], true)?;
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
        let Some(directory) = CacheDir::open(&self.base, &[OsStr::new(class.directory())], false)?
        else {
            return Ok(None);
        };
        let Some(bytes) = directory.read(OsStr::new(&thumbnail_name(uri)), MAX_PNG_BYTES)? else {
            return Ok(None);
        };
        match parse_metadata(&bytes) {
            Some(stored) if uri == now.uri && stored.matches(now) && fits_class(&bytes, class) => {
                Ok(Some(bytes))
            },
            // Stale or unreadable metadata: report a miss, leave the file alone.
            _ => Ok(None),
        }
    }

    /// Write a thumbnail atomically.
    ///
    /// The bytes go to a temporary file in the same directory, are given mode `0600` before
    /// any data is written, synced, and published with descriptor-relative
    /// RENAME_NOREPLACE. Existing entries (including stale ones and symlinks) are
    /// never replaced; AlreadyExists means this call did not store anything.
    pub fn write(
        &self,
        class: SizeClass,
        uri: &str,
        png: &[u8],
        meta: &ThumbnailMeta,
    ) -> Result<PathBuf, CacheError> {
        let directory = CacheDir::open(&self.base, &[OsStr::new(class.directory())], true)?
            .ok_or_else(|| io::Error::other("cache.missing"))?;
        let path = self.path_for(class, uri);
        if uri != meta.uri {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "cache.uri_mismatch").into());
        }
        // The caller supplies the PNG; the metadata must already be inside it. Checking
        // here means a thumbnail that would read back as stale is never written at all —
        // far better than writing it and regenerating it forever.
        match parse_metadata(png) {
            Some(stored)
                if stored.size.is_some() && stored.matches(meta) && fits_class(png, class) => {},
            _ => {
                return Err(CacheError::Io(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "cache.source_metadata",
                )));
            },
        }
        directory.write(OsStr::new(&thumbnail_name(uri)), png)?;
        Ok(path)
    }

    /// Whether a thumbnail may be written for a source of `source_edge` pixels in `class`
    /// (REQ-THM-005: no upscaling).
    #[must_use]
    pub fn may_write(class: SizeClass, source_edge: u32) -> bool {
        class.pixels() <= source_edge
    }

    /// Default codec for the private L2 cache (REQ-THM-024).
    ///
    /// The shared TMS cache always keeps PNG (REQ-THM-002); this name only selects
    /// the private encoded copy under `hics-fm/thumbs`.
    #[must_use]
    pub fn l2_default_codec() -> &'static str {
        "webp"
    }

    /// Validate an L2 codec name accepted by `thumbs.l2_codec`.
    ///
    /// Only `webp` and `avif` are defined by the specification. Unknown values are
    /// refused instead of silently falling back inside the storage layer; the
    /// preference reader supplies the default for an absent or invalid setting.
    #[must_use]
    pub fn l2_codec(name: &str) -> Option<&'static str> {
        match name {
            "webp" => Some("webp"),
            "avif" => Some("avif"),
            _ => None,
        }
    }

    /// File extension of an accepted L2 codec.
    #[must_use]
    pub fn l2_extension(name: &str) -> Option<&'static str> {
        Self::l2_codec(name)
    }

    /// Whether L2 encoding must be lossless for this source (REQ-THM-016).
    ///
    /// The source MIME decides `text/*` and `image/svg+xml`. A screenshot is
    /// recognized by its URI basename because no portable MIME exists for that
    /// role: common desktop screenshot names such as `Screenshot …`, `screen
    /// shot …`, `Копия экрана`/`Снимок экрана` and `скриншот`. Percent-encoded
    /// non-ASCII names are compared only in their raw form, so an encoded
    /// Russian screenshot name is not classified as lossless. Other raster and
    /// media sources use lossy WebP quality 82.
    #[must_use]
    pub fn l2_is_lossless(mime: &str, uri: &str) -> bool {
        let lower_mime = mime.to_ascii_lowercase();
        if lower_mime.starts_with("text/") || lower_mime.starts_with("image/svg+xml") {
            return true;
        }
        let basename = uri.rsplit('/').next().unwrap_or(uri).to_lowercase();
        [
            "screenshot",
            "screen shot",
            "screen_shot",
            "screen-shot",
            "screencapture",
            "screencap",
            "скриншот",
            "снимок экрана",
            "снимок_экрана",
            "копия экрана",
        ]
        .iter()
        .any(|needle| basename.contains(*needle))
    }

    /// Lossy quality for L2 encoding of photos and video (REQ-THM-016).
    #[must_use]
    pub fn l2_quality() -> u8 {
        82
    }

    /// Structural validation of encoded L2 bytes for `codec`.
    ///
    /// This checks the outer container and the presence of a known image chunk
    /// or brand. It never decodes raster data; the sandbox helper still does that
    /// before a cache value reaches the UI. A container that does not match the
    /// configured codec is refused so a PNG or a different codec cannot be
    /// recorded as an L2 WebP/AVIF entry.
    #[must_use]
    pub fn l2_container_matches(codec: &str, bytes: &[u8]) -> bool {
        match codec {
            "webp" => {
                if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
                    return false;
                }
                let declared = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
                let Ok(declared) = usize::try_from(declared) else { return false };
                declared >= 4
                    && declared.checked_add(8).is_some_and(|total| total <= bytes.len())
                    && bytes
                        .windows(4)
                        .any(|fourcc| fourcc == b"VP8 " || fourcc == b"VP8L" || fourcc == b"VP8X")
            },
            "avif" => {
                bytes.len() >= 12
                    && &bytes[4..8] == b"ftyp"
                    && bytes[..bytes.len().min(64)]
                        .windows(4)
                        .any(|brand| brand == b"avif" || brand == b"avis" || brand == b"mif1")
            },
            _ => false,
        }
    }

    /// Path of the encoded L2 file for `uri` in `class` and `codec`.
    ///
    /// This is a spelling helper only. Reads and writes still go through pinned
    /// descriptor-relative operations; the returned path is never reopened to
    /// authorize cache access. `None` means the codec name is not accepted.
    #[must_use]
    pub fn l2_path_for(&self, class: SizeClass, uri: &str, codec: &str) -> Option<PathBuf> {
        let extension = Self::l2_extension(codec)?;
        Some(
            self.base
                .join(class.directory())
                .join(format!("{}.{extension}", crate::md5::md5_hex(uri.as_bytes()))),
        )
    }
}

#[cfg(test)]
fn create_private_directory(directory: &Path) -> Result<(), CacheError> {
    CacheDir::open(directory, &[], true)?;
    Ok(())
}

fn text_field(bytes: &[u8], key: &str) -> Option<i64> {
    png_fields(bytes)?.into_iter().find(|(name, _)| *name == key)?.1.parse().ok()
}

fn fits_class(bytes: &[u8], class: SizeClass) -> bool {
    let edge = |range: std::ops::Range<usize>| {
        bytes.get(range).and_then(|value| value.try_into().ok()).map(u32::from_be_bytes)
    };
    edge(16..20).is_some_and(|value| value <= class.pixels())
        && edge(20..24).is_some_and(|value| value <= class.pixels())
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

// Structural validation only. IDAT raster data must still be decoded by the sandbox helper.
fn png_fields(bytes: &[u8]) -> Option<Vec<(&str, &str)>> {
    if bytes.len() > MAX_PNG_BYTES || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    let mut offset = 8usize;
    let mut ihdr = false;
    let mut idat = false;
    let mut idat_ended = false;
    let mut image_bytes = 0usize;
    let mut palette = false;
    let mut color = 0;
    let mut fields = Vec::new();
    while offset < bytes.len() {
        let length = u32::from_be_bytes(bytes.get(offset..offset.checked_add(4)?)?.try_into().ok()?)
            as usize;
        let start = offset.checked_add(8)?;
        let end = start.checked_add(length)?;
        let kind = bytes.get(offset + 4..start)?;
        let data = bytes.get(start..end)?;
        let next = end.checked_add(4)?;
        let expected = u32::from_be_bytes(bytes.get(end..next)?.try_into().ok()?);
        if crc32(bytes.get(offset + 4..end)?) != expected
            || !kind.iter().all(u8::is_ascii_alphabetic)
        {
            return None;
        }
        if !ihdr && kind != b"IHDR" {
            return None;
        }
        match kind {
            b"IHDR" => {
                if ihdr || length != 13 {
                    return None;
                }
                let width = u32::from_be_bytes(data[0..4].try_into().ok()?);
                let height = u32::from_be_bytes(data[4..8].try_into().ok()?);
                if width == 0
                    || height == 0
                    || width > 1024
                    || height > 1024
                    || data[10] != 0
                    || data[11] != 0
                    || data[12] > 1
                {
                    return None;
                }
                let valid = match data[9] {
                    0 => matches!(data[8], 1 | 2 | 4 | 8 | 16),
                    2 | 4 | 6 => matches!(data[8], 8 | 16),
                    3 => matches!(data[8], 1 | 2 | 4 | 8),
                    _ => false,
                };
                if !valid {
                    return None;
                }
                color = data[9];
                ihdr = true;
            },
            b"IDAT" => {
                if idat_ended || (color == 3 && !palette) {
                    return None;
                }
                idat = true;
                image_bytes = image_bytes.checked_add(length)?;
            },
            b"IEND" => {
                return (length == 0 && idat && image_bytes > 0 && next == bytes.len())
                    .then_some(fields);
            },
            b"tEXt" => {
                let split = data.iter().position(|byte| *byte == 0)?;
                if split == 0 || split > 79 || fields.len() >= 128 {
                    return None;
                }
                let key = std::str::from_utf8(&data[..split]).ok()?;
                let value = std::str::from_utf8(&data[split + 1..]).ok()?;
                if value.contains('\0') || fields.iter().any(|(old, _)| old == &key) {
                    return None;
                }
                fields.push((key, value));
            },
            b"PLTE" => {
                if palette
                    || idat
                    || matches!(color, 0 | 4)
                    || length == 0
                    || length % 3 != 0
                    || length > 768
                {
                    return None;
                }
                palette = true;
            },
            _ => {
                if kind[0].is_ascii_uppercase() {
                    return None;
                }
            },
        }
        if idat && kind != b"IDAT" {
            idat_ended = true;
        }
        offset = next;
    }
    None
}

/// Whether a PNG file's metadata is stale, given the source's current facts.
#[must_use]
pub fn is_stale(meta: &ThumbnailMeta, uri: &str, mtime: i64, size: u64) -> bool {
    meta.uri != uri || meta.mtime != mtime || meta.size.is_some_and(|stored| stored != size)
}

/// Extract thumbnail metadata from a PNG's `tEXt` chunks.
///
/// Only the fields the specification requires are read; a file whose chunks cannot be
/// walked yields nothing, which the caller treats as stale. Implementing the walk here
/// instead of a full PNG decoder keeps the reader honest about what it actually verifies.
#[must_use]
pub fn parse_metadata(bytes: &[u8]) -> Option<ThumbnailMeta> {
    let fields = png_fields(bytes)?;
    let field = |key| fields.iter().find(|(name, _)| *name == key).map(|(_, value)| *value);
    let number = |value: &str| {
        !value.is_empty()
            && value.bytes().all(|b| b.is_ascii_digit())
            && (value == "0" || !value.starts_with('0'))
    };
    let mtime = field("Thumb::MTime")?;
    let size = field("Thumb::Size");
    if !number(mtime) || size.is_some_and(|value| !number(value)) {
        return None;
    }
    Some(ThumbnailMeta {
        uri: field("Thumb::URI")?.to_owned(),
        mtime: mtime.parse().ok()?,
        size: size.map(str::parse).transpose().ok()?,
        mime_type: field("Thumb::Mimetype").unwrap_or_default().to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(uri: &str, mtime: i64, size: u64) -> ThumbnailMeta {
        ThumbnailMeta {
            uri: uri.to_owned(),
            mtime,
            size: Some(size),
            mime_type: "image/png".to_owned(),
        }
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
        assert!(!is_stale(&stored, "file:///a.png", 100, 50), "identical facts are not stale");
        assert!(is_stale(&stored, "file:///a.png", 101, 50), "an edit moved the mtime");
        assert!(is_stale(&stored, "file:///a.png", 100, 51), "a replacement changed the size");
        assert!(is_stale(&stored, "file:///b.png", 100, 50), "another file's picture");
    }

    /// REQ-THM-005: a small picture is never blown up into a larger class.
    #[test]
    fn a_source_smaller_than_the_class_is_not_upscaled() {
        assert!(
            !ThumbnailCache::may_write(SizeClass::Large, 64),
            "a 64 px source must not be upscaled into the large class"
        );
        assert!(
            ThumbnailCache::may_write(SizeClass::Normal, 128),
            "a 128 px source fills the normal class"
        );
        assert!(
            ThumbnailCache::may_write(SizeClass::Large, 256),
            "a 256 px source needs the large class"
        );
    }

    /// REQ-THM-016: lossless for text, SVG and screenshots; lossy quality 82 otherwise.
    #[test]
    fn l2_codec_choice_by_mime_and_screenshot_name() {
        for (mime, uri) in [
            ("text/plain", "file:///notes.txt"),
            ("text/html", "file:///page.html"),
            ("image/svg+xml", "file:///icon.svg"),
            ("image/svg+xml; charset=utf-8", "file:///icon.svg"),
            ("image/png", "file:///Screenshot 2026-12-22 at 10.00.png"),
            ("image/png", "file:///screen_shot_2.png"),
            ("image/png", "file:///Снимок экрана 2026-12-22.png"),
            ("image/png", "file:///скриншот.png"),
        ] {
            assert!(
                ThumbnailCache::l2_is_lossless(mime, uri),
                "lossless expected for mime={mime} uri={uri}"
            );
        }
        for (mime, uri) in [
            ("image/jpeg", "file:///photo.jpg"),
            ("image/png", "file:///photo.png"),
            ("video/mp4", "file:///clip.mp4"),
            ("application/pdf", "file:///document.pdf"),
            ("image/png", "file:///screen.png"),
        ] {
            assert!(
                !ThumbnailCache::l2_is_lossless(mime, uri),
                "lossy expected for mime={mime} uri={uri}"
            );
        }
        assert_eq!(ThumbnailCache::l2_quality(), 82, "lossy WebP quality");
        assert_eq!(ThumbnailCache::l2_default_codec(), "webp", "default L2 codec");
        assert_eq!(ThumbnailCache::l2_codec("webp"), Some("webp"));
        assert_eq!(ThumbnailCache::l2_codec("avif"), Some("avif"));
        assert_eq!(ThumbnailCache::l2_codec("png"), None);
        assert_eq!(ThumbnailCache::l2_codec(""), None);
    }

    #[test]
    fn l2_container_check_distinguishes_webp_and_avif() {
        let mut webp = b"RIFF\x0c\x00\x00\x00WEBPVP8L\x00\x00\x00\x00".to_vec();
        assert!(ThumbnailCache::l2_container_matches("webp", &webp), "valid VP8L container");
        assert!(!ThumbnailCache::l2_container_matches("avif", &webp), "WebP accepted as AVIF");
        assert!(!ThumbnailCache::l2_container_matches("png", &webp), "unknown codec accepted");
        let mut avif = vec![0, 0, 0, 20, b'f', b't', b'y', b'p'];
        avif.extend_from_slice(b"avif");
        avif.extend_from_slice(&[0, 0, 0, 0, b'm', b'i', b'f', b'1']);
        assert!(ThumbnailCache::l2_container_matches("avif", &avif), "valid AVIF container");
        assert!(!ThumbnailCache::l2_container_matches("webp", &avif), "AVIF accepted as WebP");
        webp[0] = b'X';
        assert!(!ThumbnailCache::l2_container_matches("webp", &webp), "broken RIFF accepted");
        assert!(!ThumbnailCache::l2_container_matches("webp", b"RIFF"), "short input accepted");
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
        assert!(read.is_err(), "reading must refuse: {read:?}");
        let write =
            cache.write(SizeClass::Normal, "file:///a.png", b"png", &meta("file:///a.png", 1, 1));
        assert!(write.is_err(), "writing must refuse: {write:?}");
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
    fn cache_permissions_and_all_freshness_fields() -> Result<(), CacheError> {
        let root = tempfile::tempdir()?;
        let base = root.path().join("thumbnails");
        let cache = ThumbnailCache::new(&base);
        let uri = "file:///source.png";
        let facts = meta(uri, 100, 50);
        let bytes = png_with_metadata(&facts);
        let path = cache.write(SizeClass::Large, uri, &bytes, &facts)?;
        let failed = cache.record_failure(uri, &facts, &|| 777)?;
        for dir in [
            base,
            cache.class_directory(SizeClass::Large)?,
            cache.fail_root(),
            cache.fail_root().join(ThumbnailCache::FAIL_APP),
        ] {
            assert_eq!(fs::metadata(dir)?.permissions().mode() & 0o777, 0o700);
        }
        assert_eq!(fs::metadata(&path)?.permissions().mode() & 0o777, 0o600);
        assert_eq!(fs::metadata(failed)?.permissions().mode() & 0o777, 0o600);
        for changed in [meta(uri, 101, 50), meta(uri, 100, 51), meta("file:///other.png", 100, 50)]
        {
            assert!(
                cache.read(SizeClass::Large, uri, &changed)?.is_none(),
                "large thumbnail reused after metadata changed for {uri}: {changed:?}"
            );
            assert_eq!(fs::read(&path)?, bytes);
        }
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
        assert_eq!(parsed.size, Some(4096));
        assert_eq!(parsed.mime_type, "image/png");
        Ok(())
    }

    /// Build a minimal PNG carrying the four `tEXt` chunks a reader needs.
    fn png_with_metadata(meta: &ThumbnailMeta) -> Vec<u8> {
        encode_fail_png(meta, &|| 0)
    }
}
#[cfg(test)]
mod software_tests {
    use super::*;

    /// REQ-THM-009: only our own thumbnails may be evicted.
    #[test]
    fn foreign_thumbnail_without_size_is_accepted() -> Result<(), Box<dyn std::error::Error>> {
        let meta = ThumbnailMeta {
            uri: "file:///foreign.png".to_owned(),
            mtime: 10,
            size: None,
            mime_type: "image/png".to_owned(),
        };
        let png = encode_fail_png(&meta, &|| 0);
        let parsed = parse_metadata(&png)
            .ok_or_else(|| std::io::Error::other("foreign TMS metadata must parse"))?;
        assert_eq!(parsed.size, None, "omitted Thumb::Size stays unknown");
        let now = ThumbnailMeta { size: Some(123), ..meta };
        assert!(parsed.matches(&now), "omitted optional Size must not make a thumbnail stale");
        Ok(())
    }

    #[test]
    fn only_our_software_counts_as_ours() {
        assert!(ThumbnailMeta::software_is_ours("HICS Files 1.0"), "an older own version is ours");
        assert!(ThumbnailMeta::software_is_ours(SOFTWARE), "the current software tag is ours");
        assert!(
            !ThumbnailMeta::software_is_ours("GNOME Thumbnail Factory"),
            "another program's thumbnails are not ours"
        );
        assert!(!ThumbnailMeta::software_is_ours("HICS"), "a bare prefix is not our tag");
        assert!(!ThumbnailMeta::software_is_ours(""), "an empty tag is not ours");
    }
}

#[cfg(test)]
mod write_guard_tests {
    use super::*;

    fn meta(uri: &str) -> ThumbnailMeta {
        ThumbnailMeta {
            uri: uri.to_owned(),
            mtime: 10,
            size: Some(20),
            mime_type: "image/png".to_owned(),
        }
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
        Self { ttl_days: 30, write_all_classes: false }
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
        let root = match CacheDir::open(&self.base, &[OsStr::new("fail")], false) {
            Ok(Some(root)) => root,
            Ok(None) => return Ok(None),
            // An inaccessible/malformed cache root contains no usable records; the
            // caller may still generate a direct memory thumbnail.
            Err(_) => return Ok(None),
        };
        let name = thumbnail_name(uri);
        let mut total = 0usize;
        let apps = root.names()?;
        for app in apps {
            let directory = match root.child(&app) {
                // One malformed/unreadable namespace must not hide a later valid record.
                Ok(directory) => directory,
                Err(_) => continue,
            };
            if total >= MAX_PNG_BYTES {
                return Err(io::Error::other("cache.fail_scan_limit").into());
            }
            let bytes = match directory
                .read(OsStr::new(&name), MAX_FAIL_BYTES.min(MAX_PNG_BYTES - total))
            {
                Ok(Some(bytes)) => bytes,
                Ok(None) => continue,
                // An unrelated unreadable entry must not hide a later valid record.
                Err(_) => continue,
            };
            total = total
                .checked_add(bytes.len())
                .ok_or_else(|| io::Error::other("cache.fail_scan_limit"))?;
            if total > MAX_PNG_BYTES {
                return Err(io::Error::other("cache.fail_scan_limit").into());
            }
            // Other thumbnailers may omit Size and Mimetype in a failure PNG.
            // Only a positive cache hit requires the complete size contract.
            let Some(fields) = png_fields(&bytes) else { continue };
            if !fields.contains(&("Thumb::URI", uri))
                || text_field(&bytes, "Thumb::MTime") != Some(mtime)
            {
                continue;
            }
            let app_name = app.to_string_lossy().into_owned();
            if app_name == Self::FAIL_APP {
                // The TTL ages from when the failure was recorded, not from the source's
                // mtime: the source may not have changed at all since.
                let failed_at = text_field(&bytes, "Thumb::Failed").unwrap_or(mtime);
                if policy.expired(failed_at, now) {
                    // Only our namespace is eligible for TTL cleanup. unlinkat never
                    // follows a substituted leaf; same-UID replacement is not atomic.
                    directory.remove(OsStr::new(&name))?;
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
        if uri != meta.uri {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "cache.fail_uri").into());
        }
        let directory =
            CacheDir::open(&self.base, &[OsStr::new("fail"), OsStr::new(Self::FAIL_APP)], true)?
                .ok_or_else(|| io::Error::other("cache.missing"))?;
        let path = self.own_fail_path(uri);
        let png = encode_fail_png(meta, clock);
        if png.len() > MAX_FAIL_BYTES || parse_metadata(&png).is_none() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "cache.fail_metadata").into());
        }
        // A newer failure replaces our own stale fail record; the write below still
        // publishes atomically with RENAME_NOREPLACE.
        let own_name = thumbnail_name(uri);
        directory.remove(OsStr::new(&own_name))?;
        directory.write(OsStr::new(&own_name), &png)?;
        // Keep our fail namespace bounded: drop the oldest records above 1000.
        let mut records = directory.entries()?;
        if records.len() > 1000 {
            records.sort_by_key(|(_, _, seconds, nanos)| (*seconds, *nanos));
            for (name, _, _, _) in records.drain(..records.len() - 1000) {
                if name != OsStr::new(&own_name) {
                    directory.remove(&name)?;
                }
            }
        }
        Ok(path)
    }

    /// Remove the entry in our own fail namespace after success (REQ-THM-011).
    /// This never follows a symlink or removes a foreign application's entry. Another
    /// process with the same UID can replace our entry before unlink; no conditional
    /// inode-unlink guarantee is made.
    pub fn clear_failure(&self, uri: &str) -> Result<(), CacheError> {
        if let Some(directory) =
            CacheDir::open(&self.base, &[OsStr::new("fail"), OsStr::new(Self::FAIL_APP)], false)?
        {
            directory.remove(OsStr::new(&thumbnail_name(uri)))?;
        }
        Ok(())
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
        let crc = crc32(&out[out.len() - body.len() - 4..]);
        out.extend_from_slice(&crc.to_be_bytes());
    };
    // IHDR: 1×1, 8-bit RGBA.
    chunk(b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0], &mut out);
    chunk(b"tEXt", format!("Thumb::URI\0{}", meta.uri).as_bytes(), &mut out);
    chunk(b"tEXt", format!("Thumb::MTime\0{}", meta.mtime).as_bytes(), &mut out);
    if let Some(size) = meta.size {
        chunk(b"tEXt", format!("Thumb::Size\0{size}").as_bytes(), &mut out);
    }
    chunk(b"tEXt", format!("Software\0{}", SOFTWARE).as_bytes(), &mut out);
    chunk(b"tEXt", format!("Thumb::Failed\0{}", clock()).as_bytes(), &mut out);
    chunk(b"tEXt", format!("Thumb::Mimetype\0{}", meta.mime_type).as_bytes(), &mut out);
    // zlib stream: uncompressed scanline (filter 0 + one transparent RGBA pixel).
    chunk(b"IDAT", &[120, 1, 1, 5, 0, 250, 255, 0, 0, 0, 0, 0, 0, 5, 0, 1], &mut out);
    chunk(b"IEND", &[], &mut out);
    out
}

#[cfg(test)]
mod fail_tests {
    use super::*;

    fn meta(uri: &str, mtime: i64) -> ThumbnailMeta {
        ThumbnailMeta {
            uri: uri.to_owned(),
            mtime,
            size: Some(99),
            mime_type: "image/png".to_owned(),
        }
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
        hics_fm_test_fs::assert_absent!(cache.own_fail_path(uri), "expired own entry is removed");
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
        hics_fm_test_fs::assert_absent!(cache.own_fail_path(uri), "our fail file is removed");
        assert!(foreign_path.exists(), "another program's fail file is not ours to delete");
        Ok(())
    }

    /// The own fail namespace drops oldest records above 1000 entries.
    #[test]
    fn own_fail_namespace_is_bounded() -> Result<(), CacheError> {
        let root = tempfile::tempdir().map_err(CacheError::Io)?;
        let cache = cache(root.path());
        use std::{
            io::Write,
            os::unix::fs::OpenOptionsExt,
            time::{Duration, SystemTime},
        };
        // The boundary test starts from an existing private cache. The endurance
        // run additionally exercises publication and fsync for every seed.
        let endurance = std::env::var_os("HICS_FM_TEST_FAIL_CACHE_ENDURANCE").is_some();
        let dir = cache.fail_root().join("hics-fm");
        for index in 0..1005 {
            let uri = format!("file:///fail-{index}.png");
            let facts = meta(&uri, 100);
            let path = cache.own_fail_path(&uri);
            if endurance || index == 0 || index >= 999 {
                cache.record_failure(&uri, &facts, &|| index)?;
            } else {
                let mut file =
                    fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path)?;
                file.write_all(&encode_fail_png(&facts, &|| index))?;
            }
            // Stable eviction order even on coarse timestamp filesystems.
            fs::File::open(&path)?.set_modified(
                SystemTime::UNIX_EPOCH + Duration::from_secs(index.unsigned_abs() + 1),
            )?;
            if index >= 999 {
                assert_eq!(fs::read_dir(&dir)?.count(), 1000, "wrong count after record {index}");
            }
        }
        for index in 0..1005 {
            let path = cache.own_fail_path(&format!("file:///fail-{index}.png"));
            if index < 5 {
                hics_fm_test_fs::assert_absent!(path, "old fail record survived eviction");
            } else {
                assert!(path.symlink_metadata()?.is_file(), "lost fail record {index}");
            }
        }
        hics_fm_test_fs::assert_absent!(
            cache.own_fail_path("file:///fail-0.png"),
            "oldest fail record must be pruned"
        );
        assert!(
            cache.own_fail_path("file:///fail-1004.png").exists(),
            "newest fail record must remain"
        );
        Ok(())
    }

    /// A clock that jumped backwards must not block generation forever.
    #[test]
    fn a_clock_that_moved_backwards_expires_the_entry() {
        let policy = FailPolicy::default();
        assert!(policy.expired(1000, 500), "a Future-dated entry is treated as stale");
        assert!(
            !policy.expired(1000, 1000 + policy.ttl_seconds() - 1),
            "one second before the TTL the entry is still honoured"
        );
    }

    /// REQ-THM-013: the two knobs are configurable, with the specified defaults.
    #[test]
    fn the_policy_defaults_match_the_specification() {
        let policy = FailPolicy::default();
        assert_eq!(policy.ttl_days, 30);
        assert!(!policy.write_all_classes, "the default writes only the large class");
        assert_eq!(FailPolicy { ttl_days: 7, write_all_classes: false }.ttl_seconds(), 7 * 86_400);
    }

    /// REQ-THM-012: the `normal` class is skipped for a large source when the knob is off.
    #[test]
    fn the_normal_class_is_skipped_for_large_sources_when_configured() {
        let policy = FailPolicy { write_all_classes: false, ..FailPolicy::default() };
        // A 512 px source on both sides does not need a 128 px duplicate.
        assert!(
            !should_write(policy, SizeClass::Normal, 512),
            "with the knob off a 512 px source skips the normal class"
        );
        assert!(should_write(policy, SizeClass::Large, 512), "the large class is still written");
        // The specification default keeps the normal class off for large sources.
        assert!(
            !should_write(FailPolicy::default(), SizeClass::Normal, 512),
            "the default policy skips the normal class for a large source"
        );
        // A small source still needs its `normal` thumbnail.
        assert!(
            should_write(policy, SizeClass::Normal, 128),
            "a 128 px source needs the normal class even with the knob off"
        );
    }
}

/// What happened when a thumbnail was requested (REQ-THM-014).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WriteOutcome {
    /// The thumbnail was stored.
    Stored,
    /// The disk was full; the caller shows the type icon and carries on.
    NoSpace,
    /// Another writer already owns the destination; it was not replaced.
    AlreadyExists,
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
            Err(CacheError::Io(error)) if error.kind() == io::ErrorKind::AlreadyExists => {
                Ok(WriteOutcome::AlreadyExists)
            },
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
        ThumbnailMeta {
            uri: uri.to_owned(),
            mtime: 5,
            size: Some(6),
            mime_type: "image/png".to_owned(),
        }
    }

    /// A synthetic `ENOSPC` is recognised as "no space" rather than as a generic failure.
    #[test]
    fn a_full_disk_is_recognised() {
        let error = CacheError::Io(io::Error::from_raw_os_error(libc_enospc()));
        assert!(error.is_no_space(), "ENOSPC must be recognised as a full disk: {error:?}");
        // Any other OS error is not a full disk and must still surface.
        assert!(
            !CacheError::Io(io::Error::from(io::ErrorKind::PermissionDenied)).is_no_space(),
            "a permission error is not a full disk"
        );
        assert!(
            !CacheError::Symlink { path: PathBuf::from("/x") }.is_no_space(),
            "a symlink refusal is not a full disk"
        );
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
        let png = encode_fail_png(&facts, &|| 0);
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
        assert!(!log.should_log("normal"), "a third failure in the same directory stays quiet");
        assert!(log.should_log("large"), "another directory has its own incident");
        assert_eq!(log.reported(), 2);
    }
}

#[cfg(test)]
mod hostile_cache_tests {
    use super::*;

    fn meta() -> ThumbnailMeta {
        ThumbnailMeta {
            uri: "file:///image.png".into(),
            mtime: 100,
            size: Some(200),
            mime_type: "image/png".into(),
        }
    }

    fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&u32::try_from(data.len()).unwrap_or(0).to_be_bytes());
        bytes.extend_from_slice(kind);
        bytes.extend_from_slice(data);
        bytes.extend_from_slice(&crc32(&bytes[4..]).to_be_bytes());
        bytes
    }

    fn insert_text(png: &mut Vec<u8>, text: &[u8]) {
        let position = png.len() - 12;
        png.splice(position..position, chunk(b"tEXt", text));
    }

    #[test]
    fn png_crc_structure_duplicates_and_utf8_are_required() {
        assert_eq!(crc32(b"123456789"), 0xcbf43926);
        let good = encode_fail_png(&meta(), &|| 200);
        assert_eq!(parse_metadata(&good), Some(meta()));
        for end in 0..good.len() {
            assert!(parse_metadata(&good[..end]).is_none(), "truncated PNG at {end}");
        }
        let mut corrupted = good.clone();
        corrupted[20] ^= 1;
        assert!(parse_metadata(&corrupted).is_none(), "CRC mismatch");
        for text in [
            b"Thumb::URI\0file:///other".as_slice(),
            b"Thumb::MTime\x00100",
            b"Thumb::Size\x00200",
            b"Unknown\0\xff",
        ] {
            let mut invalid = good.clone();
            insert_text(&mut invalid, text);
            assert!(parse_metadata(&invalid).is_none(), "duplicate metadata or malformed UTF8");
        }
        let mut metadata_only = b"\x89PNG\r\n\x1a\n".to_vec();
        metadata_only.extend(chunk(b"tEXt", b"Thumb::URI\0file:///image.png"));
        metadata_only.extend(chunk(b"tEXt", b"Thumb::MTime\x00100"));
        metadata_only.extend(chunk(b"tEXt", b"Thumb::Size\x00200"));
        metadata_only.extend(chunk(b"IEND", &[]));
        assert!(parse_metadata(&metadata_only).is_none(), "text-only PNG is not an image");
        let mut no_idat = good.clone();
        let position = no_idat.windows(4).position(|window| window == b"IDAT").unwrap_or(0) - 4;
        let length = 16 + 12;
        no_idat.drain(position..position + length);
        assert!(parse_metadata(&no_idat).is_none(), "IDAT is required");
        let mut trailing = good;
        trailing.push(0);
        assert!(parse_metadata(&trailing).is_none(), "data after IEND");
    }

    #[test]
    fn metadata_count_and_class_dimensions_are_bounded() -> Result<(), CacheError> {
        let facts = meta();
        let mut huge_metadata = encode_fail_png(&facts, &|| 200);
        for index in 0..129 {
            insert_text(&mut huge_metadata, format!("Field{index}\0value").as_bytes());
        }
        assert!(parse_metadata(&huge_metadata).is_none(), "more than 128 text fields is refused");
        let mut wide = encode_fail_png(&facts, &|| 200);
        let mut header = vec![0, 0, 1, 0, 0, 0, 0, 1, 8, 6, 0, 0, 0];
        wide.splice(8..33, chunk(b"IHDR", &header));
        assert!(parse_metadata(&wide).is_some(), "a legitimate 256 px image parses");
        let root = tempfile::tempdir()?;
        let cache = ThumbnailCache::new(root.path().join("thumbnails"));
        assert!(
            cache.write(SizeClass::Normal, &facts.uri, &wide, &facts).is_err(),
            "an image wider than the class must not be written"
        );
        let class = cache.class_directory(SizeClass::Normal)?;
        fs::write(class.join(thumbnail_name(&facts.uri)), &wide)?;
        assert!(
            cache.read(SizeClass::Normal, &facts.uri, &facts)?.is_none(),
            "a planted oversized thumbnail must not be returned"
        );
        header[..4].copy_from_slice(&1025u32.to_be_bytes());
        wide.splice(8..33, chunk(b"IHDR", &header));
        assert!(
            parse_metadata(&wide).is_none(),
            "a 1025 px width exceeds the hard dimension limit"
        );
        Ok(())
    }

    #[test]
    fn existing_entries_and_old_predictable_temporary_are_never_truncated() -> Result<(), CacheError>
    {
        let root = tempfile::tempdir()?;
        let cache = ThumbnailCache::new(root.path().join("thumbnails"));
        let facts = meta();
        let directory = cache.class_directory(SizeClass::Normal)?;
        let victim = root.path().join("victim");
        fs::write(&victim, b"secret")?;
        let old_temp =
            directory.join(format!(".{}.tmp.{}", thumbnail_name(&facts.uri), std::process::id()));
        std::os::unix::fs::symlink(&victim, &old_temp)?;
        assert!(
            fs::symlink_metadata(&old_temp)?.file_type().is_symlink(),
            "precondition: a stale temp symlink is planted before the store"
        );
        let png = encode_fail_png(&facts, &|| 200);
        assert_eq!(cache.store(SizeClass::Normal, &facts.uri, &png, &facts)?, WriteOutcome::Stored);
        assert_eq!(
            cache.store(SizeClass::Normal, &facts.uri, &png, &facts)?,
            WriteOutcome::AlreadyExists
        );
        assert_eq!(fs::read(victim)?, b"secret");
        assert!(
            fs::symlink_metadata(&old_temp)?.file_type().is_symlink(),
            "a planted temp symlink must survive the store, not be followed or replaced"
        );
        assert_eq!(fs::read(cache.path_for(SizeClass::Normal, &facts.uri))?, png);
        Ok(())
    }

    #[test]
    fn fail_directory_and_total_byte_limits_are_explicit() -> Result<(), CacheError> {
        let root = tempfile::tempdir()?;
        let cache = ThumbnailCache::new(root.path().join("thumbnails"));
        let facts = meta();
        let payload = vec![0; MAX_FAIL_BYTES];
        for index in 0..129 {
            let app = cache.fail_root().join(format!("app{index}"));
            create_private_directory(&app)?;
            fs::write(app.join(thumbnail_name(&facts.uri)), &payload)?;
        }
        assert!(
            cache.failed_before(&facts.uri, facts.mtime, FailPolicy::default(), 200).is_err(),
            "aggregate read budget"
        );
        fs::remove_dir_all(cache.fail_root())?;
        for index in 0..1025 {
            create_private_directory(&cache.fail_root().join(format!("app{index}")))?;
        }
        assert!(
            cache.failed_before(&facts.uri, facts.mtime, FailPolicy::default(), 200).is_err(),
            "application count budget"
        );
        Ok(())
    }

    #[test]
    fn fail_symlinks_never_read_or_remove_external_files() -> Result<(), CacheError> {
        let root = tempfile::tempdir()?;
        let cache = ThumbnailCache::new(root.path().join("thumbnails"));
        let facts = meta();
        let outside = root.path().join("outside");
        fs::create_dir(&outside)?;
        let victim = outside.join(thumbnail_name(&facts.uri));
        let png = encode_fail_png(&facts, &|| 0);
        fs::write(&victim, &png)?;
        create_private_directory(&cache.fail_root())?;
        std::os::unix::fs::symlink(&outside, cache.fail_root().join("foreign"))?;
        assert!(
            cache.failed_before(&facts.uri, facts.mtime, FailPolicy::default(), 200)?.is_none(),
            "a fail file behind a symlinked directory is not ours to trust"
        );
        let own = cache.fail_root().join(ThumbnailCache::FAIL_APP);
        create_private_directory(&own)?;
        std::os::unix::fs::symlink(&victim, cache.own_fail_path(&facts.uri))?;
        cache.clear_failure(&facts.uri)?;
        assert_eq!(fs::read(victim)?, png);
        assert!(
            fs::symlink_metadata(cache.fail_root().join("foreign"))?.file_type().is_symlink(),
            "clearing our own fail file must not delete a foreign symlink"
        );
        Ok(())
    }
}

#[path = "thumbnail_runtime.rs"]
mod runtime;
pub use runtime::{PrivateThumbnailSession, annotate_thumbnail, runtime_metadata};
