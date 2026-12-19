//! Narrow maintenance for the application's private runtime cache, not shared XDG eviction.
use super::*;
use std::fs::File;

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
    let mut out = png[..8].to_vec();
    let mut offset = 8;
    while offset < png.len() {
        let length = u32::from_be_bytes(png[offset..offset + 4].try_into().ok()?) as usize;
        let next = offset + length + 12;
        let kind = &png[offset + 4..offset + 8];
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
            out.extend(&png[offset..next]);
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

    /// Read from pinned private directories; no path returned by cache APIs is reopened.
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
        Ok(bytes.filter(|png| {
            parse_metadata(png).is_some_and(|stored| stored.matches(meta)) && fits_class(png, class)
        }))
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
    fn publish(&self, dir: &CacheDir, name: &OsStr, png: &[u8]) -> io::Result<()> {
        let key = self.index_key(dir, name);
        dir.write(name, png)?;
        self.index.remove(&key)?;
        self.index.write(&key, &crate::md5::md5(png))
    }

    fn retire(&self, dir: &CacheDir, name: &OsStr) -> io::Result<bool> {
        let key = self.index_key(dir, name);
        let Some(record) = self.index.read(&key, 16)? else { return Ok(false) };
        let Some(bytes) = dir.read(name, MAX_PNG_BYTES)? else { return Ok(false) };
        if record != crate::md5::md5(&bytes)
            || !png_fields(&bytes).is_some_and(|fields| {
                fields.iter().any(|(k, v)| *k == "Software" && ThumbnailMeta::software_is_ours(v))
            })
        {
            return Ok(false);
        }
        dir.remove(name)?;
        self.index.remove(&key)?;
        Ok(true)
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
                if raw.len() != 36
                    || !raw.ends_with(b".png")
                    || !raw[..32].iter().all(u8::is_ascii_hexdigit)
                {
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
            name.to_str()
                .and_then(|n| self.usage.get(n))
                .map_or(modified, |v| modified.max(i128::from(*v)))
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
        match fgetxattr(&self.lock, KEY, &mut buf[..]) {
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
