//! Narrow maintenance for the application's private runtime cache, not shared XDG eviction.
//!
//! Private L2 rasters are stored as encoded WebP/AVIF (REQ-THM-016/024) with a
//! private metadata record carrying the source URI, mtime, optional size, MIME,
//! stronger source identity and codec. Shared TMS files remain annotated PNG.
//! Legacy private PNG entries are readable for migration and are retired only
//! after a new encoded entry is published and the index proves ownership.
use super::*;
use crate::thumbnail_io::MAX_L2_RECORD_BYTES;
use std::fs::File;

const L2_RECORD_MAGIC: &[u8] = b"HICS2\0";
const L2_URI_MAX: usize = 16 * 1024;
const L2_MIME_MAX: usize = 1024;
const L2_IDENTITY_MAX: usize = 256;
const L2_MAX_EDGE: u32 = 1024;

fn l2_code_byte(codec: &str) -> Option<u8> {
    match codec {
        "webp" => Some(0),
        "avif" => Some(1),
        _ => None,
    }
}

fn l2_code_name(byte: u8) -> Option<&'static str> {
    match byte {
        0 => Some("webp"),
        1 => Some("avif"),
        _ => None,
    }
}

struct L2Record {
    codec: &'static str,
    digest: [u8; 16],
    meta: ThumbnailMeta,
    identity: String,
    width: u32,
    height: u32,
}

fn l2_record_bytes(
    codec: &str,
    digest: &[u8; 16],
    meta: &ThumbnailMeta,
    identity: &str,
    width: u32,
    height: u32,
) -> Option<Vec<u8>> {
    let code = l2_code_byte(codec)?;
    if meta.uri.len() > L2_URI_MAX
        || meta.mime_type.len() > L2_MIME_MAX
        || identity.is_empty()
        || identity.len() > L2_IDENTITY_MAX
        || meta.uri.contains('\0')
        || meta.mime_type.contains('\0')
        || identity.contains('\0')
        || width == 0
        || height == 0
        || width > L2_MAX_EDGE
        || height > L2_MAX_EDGE
    {
        return None;
    }
    let mut out = Vec::new();
    out.extend_from_slice(L2_RECORD_MAGIC);
    out.extend_from_slice(digest);
    out.push(code);
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(&meta.mtime.to_le_bytes());
    match meta.size {
        Some(size) => {
            out.push(1);
            out.extend_from_slice(&size.to_le_bytes());
        },
        None => out.push(0),
    }
    let uri = u32::try_from(meta.uri.len()).ok()?;
    out.extend_from_slice(&uri.to_le_bytes());
    out.extend_from_slice(meta.uri.as_bytes());
    let mime = u32::try_from(meta.mime_type.len()).ok()?;
    out.extend_from_slice(&mime.to_le_bytes());
    out.extend_from_slice(meta.mime_type.as_bytes());
    let id = u32::try_from(identity.len()).ok()?;
    out.extend_from_slice(&id.to_le_bytes());
    out.extend_from_slice(identity.as_bytes());
    (out.len() <= MAX_L2_RECORD_BYTES).then_some(out)
}

fn l2_take<'a>(bytes: &'a [u8], at: &mut usize, count: usize) -> Option<&'a [u8]> {
    let end = at.checked_add(count)?;
    let slice = bytes.get(*at..end)?;
    *at = end;
    Some(slice)
}

fn l2_u32(bytes: &[u8], at: &mut usize) -> Option<u32> {
    let raw: [u8; 4] = l2_take(bytes, at, 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(raw))
}

fn l2_text(bytes: &[u8], at: &mut usize, limit: usize) -> Option<String> {
    let length = usize::try_from(l2_u32(bytes, at)?).ok()?;
    if length > limit {
        return None;
    }
    let text = std::str::from_utf8(l2_take(bytes, at, length)?).ok()?;
    if text.contains('\0') {
        return None;
    }
    Some(text.to_owned())
}

fn l2_record_parse(bytes: &[u8]) -> Option<L2Record> {
    if bytes.len() > MAX_L2_RECORD_BYTES {
        return None;
    }
    let mut at = 0usize;
    if l2_take(bytes, &mut at, L2_RECORD_MAGIC.len())? != L2_RECORD_MAGIC {
        return None;
    }
    let digest: [u8; 16] = l2_take(bytes, &mut at, 16)?.try_into().ok()?;
    let code = *l2_take(bytes, &mut at, 1)?.first()?;
    let codec = l2_code_name(code)?;
    let width = l2_u32(bytes, &mut at)?;
    let height = l2_u32(bytes, &mut at)?;
    if width == 0 || height == 0 || width > L2_MAX_EDGE || height > L2_MAX_EDGE {
        return None;
    }
    let mtime = i64::from_le_bytes(l2_take(bytes, &mut at, 8)?.try_into().ok()?);
    let size_flag = *l2_take(bytes, &mut at, 1)?.first()?;
    let size = match size_flag {
        0 => None,
        1 => {
            let raw: [u8; 8] = l2_take(bytes, &mut at, 8)?.try_into().ok()?;
            Some(u64::from_le_bytes(raw))
        },
        _ => return None,
    };
    let uri = l2_text(bytes, &mut at, L2_URI_MAX)?;
    let mime_type = l2_text(bytes, &mut at, L2_MIME_MAX)?;
    let identity = l2_text(bytes, &mut at, L2_IDENTITY_MAX)?;
    if identity.is_empty() || at != bytes.len() {
        return None;
    }
    Some(L2Record {
        codec,
        digest,
        meta: ThumbnailMeta { uri, mtime, size, mime_type },
        identity,
        width,
        height,
    })
}

fn l2_name(uri: &str, codec: &str) -> Option<String> {
    let extension = ThumbnailCache::l2_extension(codec)?;
    Some(format!("{}.{extension}", hics_fm_core::md5_hex(uri.as_bytes())))
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) -> Option<()> {
    out.extend(u32::try_from(data.len()).ok()?.to_be_bytes());
    out.extend(kind);
    out.extend(data);
    let mut checked = Vec::with_capacity(data.len() + 4);
    checked.extend(kind);
    checked.extend(data);
    out.extend(crc32(&checked).to_be_bytes());
    Some(())
}
fn annotate(
    png: &[u8],
    meta: &ThumbnailMeta,
    identity: &str,
    width: u32,
    height: u32,
    failed: Option<i64>,
) -> Option<Vec<u8>> {
    png_fields(png)?;
    // The decoder normalizes to 8-bit sRGB. Do not relabel unconverted inputs.
    if png.get(24) != Some(&8) {
        return None;
    }
    let w = u32::from_be_bytes(png.get(16..20)?.try_into().ok()?);
    let h = u32::from_be_bytes(png.get(20..24)?.try_into().ok()?);
    if w.max(h) > width.max(height) || w.min(h) > width.min(height) {
        return None;
    }
    if meta.uri.len() > 16 * 1024
        || meta.mime_type.len() > 1024
        || identity.len() > 256
        || identity.contains('\0')
        || width == 0
        || height == 0
    {
        return None;
    }
    let mut fields = vec![
        ("Thumb::URI", meta.uri.clone()),
        ("Thumb::MTime", meta.mtime.to_string()),
        ("Thumb::Mimetype", meta.mime_type.clone()),
        ("Software", SOFTWARE.to_owned()),
        ("Hics::SourceIdentity", identity.to_owned()),
        ("Hics::SourceWidth", width.to_string()),
        ("Hics::SourceHeight", height.to_string()),
    ];
    if let Some(size) = meta.size {
        fields.push(("Thumb::Size", size.to_string()));
    }
    if let Some(failed) = failed {
        fields.push(("Thumb::Failed", failed.to_string()));
    }
    let mut out = png.get(..8)?.to_vec();
    let mut offset = 8;
    while offset < png.len() {
        let length = u32::from_be_bytes(png.get(offset..offset + 4)?.try_into().ok()?) as usize;
        let next = offset.checked_add(length)?.checked_add(12)?;
        let kind = png.get(offset + 4..offset + 8)?;
        // Keep only raster structure and transparency. Never forward opaque source
        // chunks (eXIf, iCCP, XMP, comments, timestamps or private extensions).
        if kind == b"IEND" {
            for (key, value) in &fields {
                if value.contains('\0') {
                    return None;
                }
                chunk(&mut out, b"tEXt", &[key.as_bytes(), b"\0", value.as_bytes()].concat())?;
            }
        }
        if matches!(kind, b"IHDR" | b"PLTE" | b"tRNS" | b"IDAT" | b"IEND") {
            out.extend(png.get(offset..next)?);
            if kind == b"IHDR" {
                chunk(&mut out, b"sRGB", &[0])?;
            }
        }
        offset = next;
    }
    (out.len() <= MAX_PNG_BYTES && parse_metadata(&out).is_some()).then_some(out)
}

/// Annotate already sandbox-decoded PNG bytes. This validates structure, not raster data.
#[must_use]
pub fn annotate_thumbnail(
    png: &[u8],
    meta: &ThumbnailMeta,
    identity: &str,
    width: u32,
    height: u32,
) -> Option<Vec<u8>> {
    annotate(png, meta, identity, width, height, None)
}
/// Read the application's stronger source identity and actual source dimensions.
#[must_use]
pub fn runtime_metadata(png: &[u8]) -> Option<(String, u32, u32)> {
    let fields = png_fields(png)?;
    let field = |key| fields.iter().find_map(|(k, v)| (*k == key).then_some(*v));
    let identity = field("Hics::SourceIdentity")?;
    if identity.len() > 256 {
        return None;
    }
    Some((
        identity.to_owned(),
        field("Hics::SourceWidth")?.parse().ok()?,
        field("Hics::SourceHeight")?.parse().ok()?,
    ))
}

/// Holds a nonblocking interprocess admission lock for one private, owner-0700 namespace.
/// All mutation is descriptor-relative. Processes of the same UID can still race unlink.
pub struct PrivateThumbnailSession {
    index: CacheDir,
    large: CacheDir,
    fail: CacheDir,
    lock: File,
    sweep: bool,
    usage: std::collections::BTreeMap<String, i64>,
    entries: usize,
    bytes: u64,
}
impl ThumbnailCache {
    /// Acquire private-cache admission without waiting. Never pass the shared XDG root here.
    pub fn private_session(
        &self,
        entries: usize,
        bytes: u64,
    ) -> Result<Option<PrivateThumbnailSession>, CacheError> {
        let root = CacheDir::open(&self.base, &[], true)?
            .ok_or_else(|| io::Error::other("cache.private_missing"))?;
        root.require_private()?;
        let Some(lock) = root.try_lock()? else {
            return Ok(None);
        };
        let large = root.ensure_child(OsStr::new("large"))?;
        let fail =
            root.ensure_child(OsStr::new("fail"))?.ensure_child(OsStr::new(Self::FAIL_APP))?;
        large.require_private()?;
        fail.require_private()?;
        let index = root.ensure_child(OsStr::new("managed-v1"))?;
        index.require_private()?;
        Ok(Some(PrivateThumbnailSession {
            index,
            large,
            fail,
            lock,
            sweep: false,
            usage: Default::default(),
            entries,
            bytes,
        }))
    }
    /// Best-effort shared publication with bounded admission and NOREPLACE, no shared eviction.
    pub fn store_bounded(
        &self,
        class: SizeClass,
        png: &[u8],
        meta: &ThumbnailMeta,
        entries: usize,
        bytes: u64,
    ) -> Result<Option<WriteOutcome>, CacheError> {
        let root = CacheDir::open(&self.base, &[], true)?
            .ok_or_else(|| io::Error::other("cache.shared_missing"))?;
        // No lock file in the shared XDG cache: the specification forbids
        // application artifacts there; RENAME_NOREPLACE arbitrates writers.
        let class_dir = root.ensure_child(OsStr::new(class.directory()))?;
        let files = class_dir.entries()?;
        let total = files
            .iter()
            .try_fold(0u64, |sum, (_, size, _, _)| sum.checked_add(*size))
            .ok_or_else(|| io::Error::other("cache.size_overflow"))?;
        if files.len() >= entries || total.saturating_add(png.len() as u64) > bytes {
            return Ok(None);
        }
        if !fits_class(png, class)
            || !parse_metadata(png)
                .is_some_and(|stored| stored.size.is_some() && stored.matches(meta))
        {
            return Err(io::Error::other("cache.invalid_thumbnail").into());
        }
        match class_dir.write(OsStr::new(&thumbnail_name(&meta.uri)), png) {
            Ok(()) => Ok(Some(WriteOutcome::Stored)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                Ok(Some(WriteOutcome::AlreadyExists))
            },
            Err(error) if error.raw_os_error() == Some(28) => Ok(Some(WriteOutcome::NoSpace)),
            Err(error) => Err(error.into()),
        }
    }
}
impl PrivateThumbnailSession {
    /// Use the private recency index only for ordering. Ownership checks remain mandatory.
    pub fn with_usage(mut self, usage: std::collections::BTreeMap<String, i64>) -> Self {
        self.usage = usage;
        self.sweep = true;
        self
    }

    /// Read a legacy PNG from pinned private directories.
    ///
    /// This preserves the old private L2 format (annotated PNG bytes beside a
    /// 16-byte index record). New entries are written in the configured encoded
    /// format by [`Self::replace_l2`]; this reader remains for migration.
    pub fn read(
        &self,
        class: SizeClass,
        uri: &str,
        meta: &ThumbnailMeta,
    ) -> Result<Option<Vec<u8>>, CacheError> {
        if class != SizeClass::Large {
            return Ok(None);
        }
        let bytes = self.large.read(OsStr::new(&thumbnail_name(uri)), MAX_PNG_BYTES)?;
        if let Some(png) = bytes.filter(|png| {
            parse_metadata(png).is_some_and(|stored| stored.matches(meta)) && fits_class(png, class)
        }) {
            return Ok(Some(png));
        }
        // Also allow the legacy metadata-only reader to see an encoded L2 entry;
        // the stronger runtime path uses `read_l2` and checks source identity.
        for codec in ["webp", "avif"] {
            let Some(name) = l2_name(uri, codec) else { continue };
            let Some(record_bytes) = self
                .index
                .read(&self.index_key(&self.large, OsStr::new(&name)), MAX_L2_RECORD_BYTES)?
            else {
                continue;
            };
            let Some(record) = l2_record_parse(&record_bytes) else { continue };
            if record.codec != codec
                || record.meta.uri != uri
                || record.meta.mime_type != meta.mime_type
                || !record.meta.matches(meta)
                || record.width > class.pixels()
                || record.height > class.pixels()
            {
                continue;
            }
            let Some(bytes) = self.large.read(OsStr::new(&name), MAX_PNG_BYTES)? else { continue };
            if record.digest == hics_fm_core::md5(&bytes)
                && ThumbnailCache::l2_container_matches(codec, &bytes)
            {
                return Ok(Some(bytes));
            }
        }
        Ok(None)
    }

    /// Read an encoded private L2 entry in `codec` (REQ-THM-016/024).
    ///
    /// The raster bytes are validated against the private metadata record:
    /// source URI, mtime, optional size, MIME, stronger source identity, class
    /// dimensions and container codec. A stale record is a miss; an indexed
    /// entry whose bytes no longer match its digest/container is refused with
    /// an error so a newer shared TMS copy is not silently substituted for a
    /// damaged private entry. No raster data is decoded here.
    pub fn read_l2(
        &self,
        codec: &str,
        uri: &str,
        meta: &ThumbnailMeta,
        identity: &str,
    ) -> Result<Option<Vec<u8>>, CacheError> {
        let name = l2_name(&meta.uri, codec)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "cache.l2_codec"))?;
        if uri != meta.uri {
            return Ok(None);
        }
        let record_bytes = self
            .index
            .read(&self.index_key(&self.large, OsStr::new(&name)), MAX_L2_RECORD_BYTES)?;
        let Some(record_bytes) = record_bytes else {
            return Ok(None);
        };
        let record =
            l2_record_parse(&record_bytes).ok_or_else(|| io::Error::other("cache.l2_record"))?;
        if record.codec != codec
            || record.identity != identity
            || record.meta.uri != meta.uri
            || record.meta.mime_type != meta.mime_type
            || !record.meta.matches(meta)
        {
            return Ok(None);
        }
        if record.width > SizeClass::Large.pixels() || record.height > SizeClass::Large.pixels() {
            return Ok(None);
        }
        let Some(bytes) = self.large.read(OsStr::new(&name), MAX_PNG_BYTES)? else {
            return Ok(None);
        };
        if record.digest != hics_fm_core::md5(&bytes)
            || !ThumbnailCache::l2_container_matches(codec, &bytes)
        {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "cache.l2_corrupt").into());
        }
        Ok(Some(bytes))
    }

    /// Read a legacy private PNG for the same source identity.
    ///
    /// Only entries carrying an exact matching `Hics::SourceIdentity` are
    /// returned, so a pre-migration file cannot bypass stronger invalidation.
    pub fn read_legacy_png(
        &self,
        uri: &str,
        meta: &ThumbnailMeta,
        identity: &str,
    ) -> Result<Option<Vec<u8>>, CacheError> {
        let Some(bytes) = self.large.read(OsStr::new(&thumbnail_name(uri)), MAX_PNG_BYTES)? else {
            return Ok(None);
        };
        let fresh = parse_metadata(&bytes).is_some_and(|stored| {
            stored.uri == meta.uri && stored.matches(meta) && fits_class(&bytes, SizeClass::Large)
        });
        if !fresh {
            return Ok(None);
        }
        match runtime_metadata(&bytes) {
            Some((stored, _, _)) if stored == identity => Ok(Some(bytes)),
            _ => Ok(None),
        }
    }
    fn index_key(&self, dir: &CacheDir, name: &OsStr) -> std::ffi::OsString {
        let mut key = std::ffi::OsString::from(if std::ptr::eq(dir, &self.fail) {
            "fail-"
        } else {
            "large-"
        });
        key.push(name);
        key
    }

    // The index is private and written after publication. An interrupted write
    // leaves an unindexed file, which is deliberately never removed by admission.
    fn publish_record(
        &self,
        dir: &CacheDir,
        name: &OsStr,
        bytes: &[u8],
        record: &[u8],
    ) -> io::Result<()> {
        let key = self.index_key(dir, name);
        dir.write(name, bytes)?;
        self.index.remove(&key)?;
        self.index.write(&key, record)
    }

    fn publish(&self, dir: &CacheDir, name: &OsStr, png: &[u8]) -> io::Result<()> {
        self.publish_record(dir, name, png, &hics_fm_core::md5(png))
    }

    fn retire(&self, dir: &CacheDir, name: &OsStr) -> io::Result<bool> {
        let key = self.index_key(dir, name);
        let Some(record) = self.index.read(&key, MAX_L2_RECORD_BYTES)? else {
            return Ok(false);
        };
        let Some(bytes) = dir.read(name, MAX_PNG_BYTES)? else { return Ok(false) };
        let is_fail = std::ptr::eq(dir, &self.fail);
        // Legacy records are a bare digest and authorize only our annotated PNG.
        // Encoded L2 records carry metadata and codec and authorize only a
        // regular file whose bytes still match that record and container.
        let legacy = record.len() == 16
            && record == hics_fm_core::md5(&bytes)
            && png_fields(&bytes).is_some_and(|fields| {
                fields.iter().any(|(k, v)| *k == "Software" && ThumbnailMeta::software_is_ours(v))
            });
        let encoded = !is_fail
            && l2_record_parse(&record).is_some_and(|stored| {
                stored.digest == hics_fm_core::md5(&bytes)
                    && ThumbnailCache::l2_container_matches(stored.codec, &bytes)
            });
        if !legacy && !encoded {
            return Ok(false);
        }
        dir.remove(name)?;
        self.index.remove(&key)?;
        Ok(true)
    }

    /// Publish an encoded private L2 thumbnail (WebP or AVIF).
    ///
    /// The encoded bytes must match their declared container and the class
    /// dimensions must fit 256 px. Metadata, stronger source identity and the
    /// codec are stored in the private metadata record beside the raster. The
    /// entry is published with NOREPLACE after bounded admission; after a
    /// successful publish, superseded legacy PNG and other-codec files for the
    /// same URI are retired only when the index proves they are ours.
    pub fn replace_l2(
        &self,
        codec: &str,
        bytes: &[u8],
        meta: &ThumbnailMeta,
        identity: &str,
        pixels: (u32, u32),
    ) -> Result<(), CacheError> {
        let name = l2_name(&meta.uri, codec)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "cache.l2_codec"))?;
        let (width, height) = pixels;
        if bytes.is_empty()
            || bytes.len() > MAX_PNG_BYTES
            || !ThumbnailCache::l2_container_matches(codec, bytes)
            || width == 0
            || height == 0
            || width > SizeClass::Large.pixels()
            || height > SizeClass::Large.pixels()
        {
            return Err(io::Error::other("cache.private_invalid").into());
        }
        let digest = hics_fm_core::md5(bytes);
        let record = l2_record_bytes(codec, &digest, meta, identity, width, height)
            .ok_or_else(|| io::Error::other("cache.private_invalid"))?;
        self.make_room(&self.large, OsStr::new(&name), bytes.len())?;
        self.publish_record(&self.large, OsStr::new(&name), bytes, &record)?;
        for extension in ["png", "webp", "avif"] {
            if extension != ThumbnailCache::l2_extension(codec).unwrap_or_default() {
                let old = format!("{}.{extension}", hics_fm_core::md5_hex(meta.uri.as_bytes()));
                if let Err(error) = self.retire(&self.large, OsStr::new(&old)) {
                    tracing::warn!(kind = ?error.kind(), "obsolete thumbnail cleanup failed");
                }
            }
        }
        Ok(())
    }

    fn usage_lookup(&self, name: &OsStr) -> Option<i64> {
        let text = name.to_str()?;
        if let Some(value) = self.usage.get(text) {
            return Some(*value);
        }
        let stem = text
            .strip_suffix(".webp")
            .or_else(|| text.strip_suffix(".avif"))
            .or_else(|| text.strip_suffix(".png"))?;
        self.usage.get(&format!("{stem}.png")).copied()
    }

    fn make_room(
        &self,
        directory: &CacheDir,
        name: &OsStr,
        incoming: usize,
    ) -> Result<(), CacheError> {
        if incoming as u64 > self.bytes || self.entries == 0 {
            return Err(io::Error::other("cache.private_budget").into());
        }
        // Only private managed directories are eligible, never shared thumbnail directories.
        let mut files = Vec::new();
        for (which, dir) in [(false, &self.large), (true, &self.fail)] {
            for (name, bytes, seconds, nanos) in dir.entries()? {
                let raw = name.as_encoded_bytes();
                let known = if raw.len() == 36 {
                    raw.ends_with(b".png")
                } else if !which && raw.len() == 37 {
                    raw.ends_with(b".webp") || raw.ends_with(b".avif")
                } else {
                    false
                };
                if !known || !raw.get(..32).is_some_and(|s| s.iter().all(u8::is_ascii_hexdigit)) {
                    return Err(io::Error::other("cache.unmanaged_entry").into());
                }
                if files.len() >= 1024 {
                    return Err(io::Error::other("cache.scan_limit").into());
                }
                files.push((seconds, nanos, which, name, bytes));
            }
        }
        // Refresh the URI-MD5 entry, not a fingerprint-named alternate entry.
        if files.iter().any(|(_, _, which, entry, _)| {
            *which == std::ptr::eq(directory, &self.fail) && entry == name
        }) && !self.retire(directory, name)?
        {
            return Err(io::Error::from(io::ErrorKind::AlreadyExists).into());
        }
        files.retain(|(_, _, which, entry, _)| {
            !((std::ptr::eq(directory, &self.fail) == *which) && entry == name)
        });
        files.sort_by_key(|(seconds, nanos, failure, name, _)| {
            let modified = i128::from(*seconds) * 1_000_000_000 + i128::from(*nanos);
            if *failure {
                return modified;
            }
            self.usage_lookup(name).map_or(modified, |v| modified.max(i128::from(v)))
        });
        let mut size = files
            .iter()
            .try_fold(0u64, |sum, (_, _, _, _, bytes)| sum.checked_add(*bytes))
            .ok_or_else(|| io::Error::other("cache.private_size_overflow"))?;
        let mut count = files.len();
        let incoming = incoming as u64;
        if count < self.entries && size.saturating_add(incoming) <= self.bytes {
            return Ok(());
        }
        let (byte_goal, entry_goal) = if self.sweep {
            self.begin_sweep(std::time::SystemTime::now())?;
            (
                self.bytes / 10 * 9 + self.bytes % 10 * 9 / 10,
                (self.entries - self.entries / 10).max(1),
            )
        } else {
            (self.bytes, self.entries)
        };
        // The entire candidate set is bounded at 1024. Never use an index
        // key as a path or bypass the ownership check on a batch member.
        for batch in files.chunks(512) {
            for (_, _, failure, name, bytes) in batch {
                if count < entry_goal && size.saturating_add(incoming) <= byte_goal.max(incoming) {
                    return Ok(());
                }
                if self.retire(if *failure { &self.fail } else { &self.large }, name)? {
                    size = size.saturating_sub(*bytes);
                    count -= 1;
                }
            }
        }
        if count >= self.entries || size.saturating_add(incoming) > self.bytes {
            return Err(io::Error::other("cache.no_eviction_candidate").into());
        }
        Ok(())
    }

    // The pinned, exclusively locked admission file survives session and process changes.
    fn begin_sweep(&self, now: std::time::SystemTime) -> io::Result<()> {
        use rustix::fs::{XattrFlags, fgetxattr, fsetxattr};
        const KEY: &str = "user.hics.thumbnail-sweep-ns";
        let ns = u64::try_from(
            now.duration_since(std::time::UNIX_EPOCH).map_err(io::Error::other)?.as_nanos(),
        )
        .map_err(io::Error::other)?;
        let mut buf = [0; 8];
        match fgetxattr(&self.lock, KEY, buf.as_mut_slice()) {
            Err(rustix::io::Errno::NODATA) => {},
            Err(e) => return Err(e.into()),
            Ok(8) => {
                let previous = u64::from_le_bytes(buf);
                if ns.checked_sub(previous).is_some_and(|elapsed| elapsed < 30_000_000_000) {
                    return Err(io::Error::other("cache.eviction_cooldown"));
                }
            },
            Ok(_) => return Err(io::Error::other("cache.invalid_sweep_time")),
        }
        fsetxattr(&self.lock, KEY, &ns.to_le_bytes(), XattrFlags::empty()).map_err(Into::into)
    }
    /// Replace only an application-private entry while holding admission, then NOREPLACE publish.
    pub fn replace(
        &self,
        class: SizeClass,
        png: &[u8],
        meta: &ThumbnailMeta,
    ) -> Result<(), CacheError> {
        if class != SizeClass::Large
            || !fits_class(png, class)
            || !parse_metadata(png)
                .is_some_and(|stored| stored.size.is_some() && stored.matches(meta))
        {
            return Err(io::Error::other("cache.private_invalid").into());
        }
        let name = thumbnail_name(&meta.uri);
        self.make_room(&self.large, OsStr::new(&name), png.len())?;
        self.publish(&self.large, OsStr::new(&name), png)?;
        Ok(())
    }
    /// Strong-identity negative cache; expiry is checked without touching other apps' failures.
    pub fn failed_recently(
        &self,
        meta: &ThumbnailMeta,
        identity: &str,
        now: i64,
        ttl: i64,
    ) -> Result<bool, CacheError> {
        let name = thumbnail_name(&meta.uri);
        let Some(png) = self.fail.read(OsStr::new(&name), MAX_FAIL_BYTES)? else {
            return Ok(false);
        };
        let matches = parse_metadata(&png).is_some_and(|stored| stored.matches(meta))
            && runtime_metadata(&png).is_some_and(|(stored, _, _)| stored == identity);
        let fresh = text_field(&png, "Thumb::Failed")
            .is_some_and(|when| now >= when && now.saturating_sub(when) < ttl);
        if !matches || !fresh {
            self.fail.remove(OsStr::new(&name))?;
        }
        Ok(matches && fresh)
    }
    /// Record an actual unsupported/decode failure, not cancellation, timeout, or cache I/O failure.
    pub fn record_runtime_failure(
        &self,
        meta: &ThumbnailMeta,
        identity: &str,
        now: i64,
    ) -> Result<(), CacheError> {
        let png = annotate(&encode_fail_png(meta, &|| now), meta, identity, 1, 1, Some(now))
            .ok_or_else(|| io::Error::other("cache.fail_metadata"))?;
        let name = thumbnail_name(&meta.uri);
        self.make_room(&self.fail, OsStr::new(&name), png.len())?;
        self.publish(&self.fail, OsStr::new(&name), &png)?;
        Ok(())
    }
    /// Clear only this application's private failure.
    pub fn clear_failure(&self, uri: &str) -> Result<(), CacheError> {
        self.retire(&self.fail, OsStr::new(&thumbnail_name(uri)))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn facts(uri: &str) -> ThumbnailMeta {
        ThumbnailMeta {
            uri: uri.to_owned(),
            mtime: 200,
            size: Some(17),
            mime_type: "image/png".into(),
        }
    }
    fn image(meta: &ThumbnailMeta, stamp: &str) -> Result<Vec<u8>, CacheError> {
        annotate_thumbnail(&encode_fail_png(meta, &|| 100), meta, stamp, 1, 1)
            .ok_or_else(|| io::Error::other("invalid fixture").into())
    }
    #[test]
    fn annotation_discards_private_chunks_and_replaces_color_metadata()
    -> Result<(), Box<dyn std::error::Error>> {
        let meta = facts("file:///image.jpg");
        let mut png = encode_fail_png(&meta, &|| 0);
        let mut injected = Vec::new();
        for key in [b"eXIf", b"iCCP", b"zTXt", b"iTXt", b"vpAg", b"tEXt"] {
            chunk(&mut injected, key, b"GPS\0private-marker").ok_or("chunk construction")?;
        }
        png.splice(33..33, injected);
        let clean = annotate_thumbnail(&png, &meta, "fresh", 1, 1).ok_or("valid PNG required")?;
        assert_eq!(clean[24], 8, "eight bits per channel");
        assert_eq!(&clean[37..41], b"sRGB", "explicit sRGB after IHDR");
        assert!(!clean.windows(14).any(|s| s == b"private-marker"), "source metadata survived");
        assert!(
            png_fields(&clean).is_some_and(|fields| fields.contains(&("Software", SOFTWARE))),
            "Software must identify the cache writer"
        );
        assert_eq!(parse_metadata(&clean), Some(meta), "TMS fields must survive sanitization");
        Ok(())
    }
    #[test]
    fn annotation_replaces_conflicting_tags_and_rejects_corruption() -> Result<(), CacheError> {
        let old = facts("file:///old");
        let new = facts("file:///raw%FF");
        let png = image(&old, "old")?;
        let annotated = annotate_thumbnail(&png, &new, "1:2:17:200:3:200:4", 11, 9)
            .ok_or_else(|| io::Error::other("annotation failed"))?;
        assert_eq!(parse_metadata(&annotated), Some(new));
        assert_eq!(runtime_metadata(&annotated), Some(("1:2:17:200:3:200:4".into(), 11, 9)));
        assert_eq!(text_field(&annotated, "Thumb::Failed"), None);
        let mut oversized = old.clone();
        oversized.uri = "x".repeat(16 * 1024 + 1);
        assert!(
            annotate_thumbnail(&annotated, &oversized, "stamp", 1, 1).is_none(),
            "corrupt PNG accepted for annotation"
        );
        let mut bad = annotated;
        bad[29] ^= 1;
        assert!(
            annotate_thumbnail(&bad, &old, "stamp", 1, 1).is_none(),
            "invalid PNG structure accepted for annotation"
        );
        Ok(())
    }
    #[test]
    fn eviction_requires_both_matching_index_and_software() -> Result<(), Box<dyn std::error::Error>>
    {
        for indexed in [false, true] {
            let root = tempfile::tempdir()?;
            let cache = ThumbnailCache::new(root.path().join("private"));
            let session = cache.private_session(1, 16384)?.ok_or("busy")?;
            let a = facts("file:///guard");
            let b = facts("file:///new");
            let name = thumbnail_name(&a.uri);
            let key = OsStr::new(&name);
            let mut bytes = image(&a, "a")?;
            if indexed {
                let start =
                    bytes.windows(9).position(|w| w == b"Software\0").ok_or("no Software")?;
                let end = start + 9 + SOFTWARE.len();
                bytes[start + 9..end].fill(b'X');
                let crc = crc32(&bytes[start - 4..end]);
                bytes[end..end + 4].copy_from_slice(&crc.to_be_bytes());
                assert!(png_fields(&bytes).is_some(), "indexed PNG did not expose metadata");
                session.publish(&session.large, key, &bytes)?;
            } else {
                session.large.write(key, &bytes)?;
            }
            assert!(
                session.replace(SizeClass::Large, &image(&b, "b")?, &b).is_err(),
                "eviction replaced an unowned cache entry for b"
            );
            assert!(
                session.replace(SizeClass::Large, &image(&a, "a")?, &a).is_err(),
                "eviction replaced an unowned cache entry for a"
            );
            assert_eq!(session.large.read(key, MAX_PNG_BYTES)?, Some(bytes));
        }
        Ok(())
    }

    #[test]
    fn sweep_reclaims_ten_percent_of_allocated_bytes() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let cache = ThumbnailCache::new(dir.path().join("cache"));
        let session = cache.private_session(100, 1 << 20)?.ok_or("busy")?;
        for n in 0..20 {
            let item = facts(&format!("file:///old{n}"));
            session.replace(SizeClass::Large, &image(&item, "v")?, &item)?;
        }
        let allocated = |s: &PrivateThumbnailSession| -> io::Result<u64> {
            Ok(s.large.entries()?.iter().map(|e| e.1).sum())
        };
        let before = allocated(&session)?;
        assert!(before > 0, "expected physical allocation, got {before}");
        drop(session);
        let session =
            cache.private_session(100, before)?.ok_or("busy")?.with_usage(Default::default());
        let item = facts("file:///fresh");
        session.replace(SizeClass::Large, &image(&item, "v")?, &item)?;
        let after = allocated(&session)?;
        assert!(after <= before * 9 / 10, "expected 90% of {before}, charged {after}");
        assert!(session.read(SizeClass::Large, &item.uri, &item)?.is_some(), "lost incoming item");
        Ok(())
    }
    #[test]
    fn private_sweep_batches_and_respects_cooldown_after_reopen()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let cache = ThumbnailCache::new(dir.path().join("cache"));
        let session =
            cache.private_session(20, 1 << 20)?.ok_or("busy")?.with_usage(Default::default());
        let add = |session: &PrivateThumbnailSession, n: usize| -> Result<(), CacheError> {
            let meta = facts(&format!("file:///item{n}"));
            session.replace(SizeClass::Large, &image(&meta, "v")?, &meta)
        };
        for n in 0..21 {
            add(&session, n)?;
        }
        assert_eq!(
            session.large.entries()?.len(),
            18,
            "20 entries must fall to 90 percent including the new item"
        );
        drop(session);
        let session = cache
            .private_session(20, 1 << 20)?
            .ok_or("reopen busy")?
            .with_usage(Default::default());
        add(&session, 21)?;
        add(&session, 22)?;
        assert!(add(&session, 23).is_err(), "unexpected second sweep within 30 seconds");
        assert_eq!(session.large.entries()?.len(), 20, "cooldown must preserve existing entries");
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(31);
        session.begin_sweep(later)?;
        assert!(
            session.begin_sweep(later + std::time::Duration::from_secs(29)).is_err(),
            "early sweep"
        );
        session.begin_sweep(later + std::time::Duration::from_secs(30))?;
        Ok(())
    }
    #[test]
    fn recency_keeps_old_but_hot_raster() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let cache = ThumbnailCache::new(dir.path().join("cache"));
        let session = cache.private_session(2, 65536)?.ok_or("cache busy")?;
        let a = facts("file:///old");
        let b = facts("file:///new");
        let c = facts("file:///third");
        session.replace(SizeClass::Large, &image(&a, "a")?, &a)?;
        session.replace(SizeClass::Large, &image(&b, "b")?, &b)?;
        let session = session.with_usage([(thumbnail_name(&a.uri), i64::MAX)].into());
        session.replace(SizeClass::Large, &image(&c, "c")?, &c)?;
        for (item, expected) in [(&a, true), (&b, false), (&c, true)] {
            assert_eq!(
                session.read(SizeClass::Large, &item.uri, item)?.is_some(),
                expected,
                "retention {}",
                item.uri
            );
        }
        Ok(())
    }
    #[test]
    fn private_admission_refresh_eviction_and_fail_ttl() -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let cache = ThumbnailCache::new(temp.path().join("private"));
        let session = cache
            .private_session(2, 16 * 1024)?
            .ok_or_else(|| io::Error::other("unexpected busy"))?;
        assert!(cache.private_session(2, 16 * 1024)?.is_none(), "admission must not wait");
        let a = facts("file:///a");
        let mut changed = a.clone();
        changed.mtime += 1;
        session.replace(SizeClass::Large, &image(&a, "one")?, &a)?;
        session.replace(SizeClass::Large, &image(&changed, "two")?, &changed)?;
        assert!(
            session.read(SizeClass::Large, &a.uri, &a)?.is_none(),
            "old thumbnail survived source change"
        );
        assert!(
            session.read(SizeClass::Large, &changed.uri, &changed)?.is_some(),
            "refreshed identity returned no thumbnail"
        );
        let b = facts("file:///b");
        let c = facts("file:///c");
        session.replace(SizeClass::Large, &image(&b, "b")?, &b)?;
        session.replace(SizeClass::Large, &image(&c, "c")?, &c)?;
        assert_eq!(session.large.entries()?.len(), 2);
        session.record_runtime_failure(&a, "ns-one", 1000)?;
        assert!(session.failed_recently(&a, "ns-one", 1059, 60)?, "failure expired before 60 s");
        assert!(
            !session.failed_recently(&a, "ns-two", 1059, 60)?,
            "failure leaked from ns-one into ns-two"
        );
        session.record_runtime_failure(&a, "ns-two", 1000)?;
        assert!(
            !session.failed_recently(&a, "ns-two", 1060, 60)?,
            "failure still active at exact TTL"
        );
        assert!(
            session.large.entries()?.len() + session.fail.entries()?.len() <= 2,
            "private cache exceeded two-entry limit"
        );
        drop(session);
        assert!(
            cache.private_session(2, 16 * 1024)?.is_some(),
            "16 KiB private cache admission failed"
        );
        Ok(())
    }
    fn webp_fixture(payload: &[u8]) -> Vec<u8> {
        let mut chunk = Vec::new();
        chunk.extend_from_slice(b"VP8L");
        chunk.extend_from_slice(&u32::try_from(payload.len()).unwrap_or(0).to_le_bytes());
        chunk.extend_from_slice(payload);
        if payload.len() % 2 == 1 {
            chunk.push(0);
        }
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&u32::try_from(4 + chunk.len()).unwrap_or(0).to_le_bytes());
        out.extend_from_slice(b"WEBP");
        out.extend_from_slice(&chunk);
        out
    }
    fn avif_fixture() -> Vec<u8> {
        let mut out = vec![0, 0, 0, 24];
        out.extend_from_slice(b"ftyp");
        out.extend_from_slice(b"avif");
        out.extend_from_slice(&[0, 0, 0, 0, b'm', b'i', b'f', b'1', b'a', b'v', b'i', b'f']);
        out
    }

    #[test]
    fn l2_round_trip_validates_metadata_identity_codec_and_container()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let cache = ThumbnailCache::new(dir.path().join("cache"));
        let session = cache.private_session(20, 1 << 20)?.ok_or("busy")?;
        let a = facts("file:///l2.png");
        let bytes = webp_fixture(b"pixels");
        assert!(
            session.replace_l2("webp", &avif_fixture(), &a, "stamp", (4, 2)).is_err(),
            "AVIF bytes must not be stored under the WebP codec"
        );
        assert!(
            session.replace_l2("avif", &bytes, &a, "stamp", (4, 2)).is_err(),
            "WebP bytes must not be stored under the AVIF codec"
        );
        assert!(
            session.replace_l2("png", &bytes, &a, "stamp", (4, 2)).is_err(),
            "unknown L2 codec was accepted"
        );
        session.replace_l2("webp", &bytes, &a, "stamp", (4, 2))?;
        let path = cache.l2_path_for(SizeClass::Large, &a.uri, "webp").ok_or("webp path")?;
        assert!(std::fs::metadata(&path)?.is_file(), "L2 WebP file missing at {}", path.display());
        assert_eq!(session.read_l2("webp", &a.uri, &a, "stamp")?, Some(bytes.clone()));
        let mut changed = a.clone();
        changed.mtime += 1;
        assert!(session.read_l2("webp", &a.uri, &changed, "stamp")?.is_none(), "mtime stale");
        let mut resized = a.clone();
        resized.size = Some(18);
        assert!(session.read_l2("webp", &a.uri, &resized, "stamp")?.is_none(), "size stale");
        assert!(session.read_l2("webp", &a.uri, &a, "other")?.is_none(), "identity stale");
        assert!(session.read_l2("avif", &a.uri, &a, "stamp")?.is_none(), "codec mismatch hit");
        let mut damaged = bytes;
        damaged[20] ^= 1;
        std::fs::write(&path, damaged)?;
        assert!(
            session.read_l2("webp", &a.uri, &a, "stamp").is_err(),
            "digest-mismatched L2 entry was returned"
        );
        Ok(())
    }

    #[test]
    fn l2_avif_is_stored_with_its_codec_and_metadata() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let cache = ThumbnailCache::new(dir.path().join("cache"));
        let session = cache.private_session(20, 1 << 20)?.ok_or("busy")?;
        let a = facts("file:///l2.avif");
        let bytes = avif_fixture();
        session.replace_l2("avif", &bytes, &a, "stamp", (16, 8))?;
        assert_eq!(session.read_l2("avif", &a.uri, &a, "stamp")?, Some(bytes));
        let webp_path = cache.l2_path_for(SizeClass::Large, &a.uri, "webp").ok_or("webp path")?;
        hics_fm_test_fs::assert_absent!(webp_path, "AVIF entry also created a WebP file");
        Ok(())
    }

    #[test]
    fn l2_migrates_legacy_private_png_after_encoded_publish()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let cache = ThumbnailCache::new(dir.path().join("cache"));
        let session = cache.private_session(20, 1 << 20)?.ok_or("busy")?;
        let a = facts("file:///legacy.png");
        let legacy = image(&a, "stamp")?;
        session.replace(SizeClass::Large, &legacy, &a)?;
        assert_eq!(session.read_legacy_png(&a.uri, &a, "stamp")?, Some(legacy));
        assert!(session.read_legacy_png(&a.uri, &a, "other")?.is_none(), "identity mismatch read");
        let old_path = cache.path_for(SizeClass::Large, &a.uri);
        let encoded = webp_fixture(b"encoded");
        session.replace_l2("webp", &encoded, &a, "stamp", (1, 1))?;
        assert_eq!(session.read_l2("webp", &a.uri, &a, "stamp")?, Some(encoded));
        hics_fm_test_fs::assert_absent!(old_path, "legacy PNG survived migration");
        assert!(
            session.read_legacy_png(&a.uri, &a, "stamp")?.is_none(),
            "legacy reader found old PNG"
        );
        Ok(())
    }

    #[test]
    fn l2_entries_share_the_private_budget_and_honour_legacy_recency_keys()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let cache = ThumbnailCache::new(dir.path().join("cache"));
        let session = cache.private_session(2, 1 << 20)?.ok_or("busy")?;
        let a = facts("file:///hot.png");
        let b = facts("file:///cold.png");
        let c = facts("file:///new.png");
        let legacy = image(&a, "a")?;
        session.replace(SizeClass::Large, &legacy, &a)?;
        session.replace_l2("webp", &webp_fixture(b"b"), &b, "b", (2, 2))?;
        // hics-fm-meta records hashed names with the `.png` suffix even when the
        // private raster is encoded, so the recency lookup must translate it.
        let session = session.with_usage([(thumbnail_name(&a.uri), i64::MAX)].into());
        session.replace_l2("webp", &webp_fixture(b"c"), &c, "c", (2, 2))?;
        assert!(session.read_legacy_png(&a.uri, &a, "a")?.is_some(), "hot legacy entry evicted");
        assert!(session.read_l2("webp", &b.uri, &b, "b")?.is_none(), "cold encoded entry retained");
        assert!(session.read_l2("webp", &c.uri, &c, "c")?.is_some(), "new entry missing");
        assert_eq!(session.large.entries()?.len(), 2, "mixed formats exceeded private entry bound");
        Ok(())
    }

    #[test]
    fn l2_never_evicts_or_replaces_a_foreign_webp_without_an_index()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let cache = ThumbnailCache::new(dir.path().join("cache"));
        let session = cache.private_session(1, 1 << 20)?.ok_or("busy")?;
        let foreign = facts("file:///foreign.png");
        let name = format!("{}.webp", hics_fm_core::md5_hex(foreign.uri.as_bytes()));
        let bytes = webp_fixture(b"foreign");
        session.large.write(OsStr::new(&name), &bytes)?;
        let other = facts("file:///other.png");
        assert!(
            session.replace_l2("webp", &webp_fixture(b"other"), &other, "o", (1, 1)).is_err(),
            "foreign unindexed WebP was treated as an eviction candidate"
        );
        assert!(
            session
                .replace_l2("webp", &webp_fixture(b"replacement"), &foreign, "f", (1, 1))
                .is_err(),
            "foreign unindexed WebP was overwritten"
        );
        assert_eq!(session.large.read(OsStr::new(&name), MAX_PNG_BYTES)?, Some(bytes));
        Ok(())
    }

    #[test]
    fn shared_budget_never_replaces_a_foreign_entry() -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let cache = ThumbnailCache::new(temp.path().join("thumbnails"));
        let a = facts("file:///a");
        let original = image(&a, "old")?;
        assert_eq!(
            cache.store_bounded(SizeClass::Large, &original, &a, 2, 16 * 1024)?,
            Some(WriteOutcome::Stored)
        );
        let newer = image(&a, "new")?;
        assert_eq!(
            cache.store_bounded(SizeClass::Large, &newer, &a, 2, 16 * 1024)?,
            Some(WriteOutcome::AlreadyExists)
        );
        assert_eq!(cache.read(SizeClass::Large, &a.uri, &a)?, Some(original));
        let b = facts("file:///b");
        assert_eq!(
            cache.store_bounded(SizeClass::Large, &image(&b, "b")?, &b, 1, 16 * 1024)?,
            None
        );
        Ok(())
    }
}
