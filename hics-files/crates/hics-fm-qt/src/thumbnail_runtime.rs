//! Disk bytes are never UI image sources: every hit goes through the same sandbox decoder.
use super::*;
use hics_fm_core::{
    SizeClass, ThumbnailCache, ThumbnailMeta, annotate_thumbnail, runtime_metadata,
};
use std::sync::atomic::{AtomicU64, Ordering};
#[path = "sys/thumbnail_runtime.rs"]
mod sys;
use sys::sealed_input;

const DISK_BYTES: u64 = 64 * 1024 * 1024;
const DISK_ENTRIES: usize = 256;
static ROOTS: LazyLock<Option<(PathBuf, PathBuf)>> = LazyLock::new(|| {
    // Unit tests inject private roots explicitly; never write the real user cache.
    if cfg!(test) {
        return None;
    }
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|home| home.is_absolute())
                .map(|home| home.join(".cache"))
        })?;
    Some((base.join("thumbnails"), base.join("hics-files/thumbnail-runtime")))
});
#[derive(Default)]
struct RuntimeStats {
    helper_launches: AtomicU64,
    cache_hits: AtomicU64,
    cache_decodes: AtomicU64,
    source_generations: AtomicU64,
}
static STATS: LazyLock<RuntimeStats> = LazyLock::new(RuntimeStats::default);
struct CacheContext<'a> {
    roots: Option<&'a (PathBuf, PathBuf)>,
    stats: &'a RuntimeStats,
}

fn stamp(metadata: &std::fs::Metadata) -> String {
    let (dev, ino, size, mt, mn, ct, cn) = fingerprint(metadata);
    format!("{dev}:{ino}:{size}:{mt}:{mn}:{ct}:{cn}")
}
fn source_current(file: &File, uri: &Uri, before: &std::fs::Metadata) -> bool {
    let expected = fingerprint(before);
    file.metadata().is_ok_and(|now| fingerprint(&now) == expected)
        && OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(std::ffi::OsStr::from_bytes(uri.local_bytes()))
            .and_then(|current| current.metadata())
            .is_ok_and(|now| now.is_file() && fingerprint(&now) == expected)
}
fn check_current(
    file: &File,
    uri: &Uri,
    before: &std::fs::Metadata,
    cancel: &CancellationToken,
    deadline: Instant,
) -> Result<(), &'static str> {
    if cancel.is_cancelled() {
        Err("cancelled")
    } else if Instant::now() >= deadline {
        Err("timeout")
    } else if !source_current(file, uri, before) {
        Err("source_changed")
    } else {
        Ok(())
    }
}
fn dimensions(png: &[u8]) -> Option<(u32, u32)> {
    if !valid_png_header(png) {
        return None;
    }
    Some((
        u32::from_be_bytes(png.get(16..20)?.try_into().ok()?),
        u32::from_be_bytes(png.get(20..24)?.try_into().ok()?),
    ))
}
fn fits_source(png: &[u8], source: (u32, u32)) -> bool {
    dimensions(png).is_some_and(|(width, height)| {
        width <= 256
            && height <= 256
            && width.max(height) <= source.0.max(source.1)
            && width.min(height) <= source.0.min(source.1)
    })
}
fn source_reply(payload: &[u8]) -> Result<((u32, u32), &[u8]), &'static str> {
    let end = payload.iter().position(|byte| *byte == b'\n').ok_or("invalid_reply")?;
    if end > 32 {
        return Err("invalid_reply");
    }
    let header = std::str::from_utf8(&payload[..end]).map_err(|_| "invalid_reply")?;
    let (width, height) =
        header.strip_prefix("D:").and_then(|text| text.split_once(':')).ok_or("invalid_reply")?;
    let source = (
        width.parse::<u32>().map_err(|_| "invalid_reply")?,
        height.parse::<u32>().map_err(|_| "invalid_reply")?,
    );
    if source.0 == 0 || source.1 == 0 || u64::from(source.0) * u64::from(source.1) > 128_000_000 {
        return Err("invalid_reply");
    }
    Ok((source, &payload[end + 1..]))
}

pub(super) fn prepare(
    file: &File,
    uri: &Uri,
    before: &std::fs::Metadata,
    cancel: &CancellationToken,
    deadline: Instant,
    helper: &Path,
    sandbox: bool,
) -> Result<PreparedReply, &'static str> {
    prepare_at(
        file,
        uri,
        before,
        cancel,
        deadline,
        (helper, sandbox),
        CacheContext { roots: ROOTS.as_ref(), stats: &STATS },
    )
}
fn prepare_at(
    file: &File,
    uri: &Uri,
    before: &std::fs::Metadata,
    cancel: &CancellationToken,
    deadline: Instant,
    decoder: (&Path, bool),
    context: CacheContext<'_>,
) -> Result<PreparedReply, &'static str> {
    let CacheContext { roots, stats } = context;
    let (helper, sandbox) = decoder;
    let meta = ThumbnailMeta {
        uri: uri.as_str().to_owned(),
        mtime: before.mtime(),
        size: before.len(),
        mimetype: "application/octet-stream".to_owned(),
    };
    let identity = stamp(before);
    let private = roots.map(|(_, private)| ThumbnailCache::new(private));
    // Busy or inaccessible disk cache is a direct-decode fallback, never a UI-thread wait.
    // Zero nanoseconds can indicate a coarse timestamp filesystem. Do not persist/reuse there.
    let precise = before.mtime_nsec() != 0 && before.ctime_nsec() != 0;
    let session = private
        .as_ref()
        .filter(|_| precise)
        .and_then(|cache| cache.private_session(DISK_ENTRIES, DISK_BYTES).ok().flatten());
    if let Some(session) = &session {
        let shared = roots.map(|(shared, _)| ThumbnailCache::new(shared));
        let cached =
            session.read(SizeClass::Large, uri.as_str(), &meta).ok().flatten().or_else(|| {
                shared.as_ref()?.read(SizeClass::Large, uri.as_str(), &meta).ok().flatten()
            });
        if let Some(bytes) = cached {
            if let Some((stored_identity, width, height)) = runtime_metadata(&bytes) {
                if stored_identity == identity && fits_source(&bytes, (width, height)) {
                    if let Ok(input) = sealed_input(&bytes) {
                        stats.cache_decodes.fetch_add(1, Ordering::Relaxed);
                        let result = run_helper_observed(
                            &input,
                            helper,
                            cancel,
                            deadline,
                            sandbox,
                            &["--thumbnail"],
                            |_| {
                                stats.helper_launches.fetch_add(1, Ordering::Relaxed);
                            },
                        );
                        if let Ok(output) = result {
                            let (isolation, payload) = isolation_header(&output)?;
                            if let Some(png) = payload.strip_prefix(b"P\n") {
                                if fits_source(png, (width, height)) {
                                    check_current(file, uri, before, cancel, deadline)?;
                                    stats.cache_hits.fetch_add(1, Ordering::Relaxed);
                                    return Ok(PreparedReply {
                                        prepared: parse_reply(payload.to_vec()),
                                        isolation: isolation.to_owned(),
                                    });
                                }
                            }
                        }
                        // Corrupt cache data never falls through to QML's decoder.
                        check_current(file, uri, before, cancel, deadline)?;
                    }
                }
            }
        }
        if session.failed_recently(&meta, &identity, unix_seconds(), 60).unwrap_or(false) {
            check_current(file, uri, before, cancel, deadline)?;
            return Err("unsupported");
        }
    }
    check_current(file, uri, before, cancel, deadline)?;
    if before.len() == 0 {
        return Err("unsupported");
    }
    stats.source_generations.fetch_add(1, Ordering::Relaxed);
    let output = run_helper_observed(
        file,
        helper,
        cancel,
        deadline,
        sandbox,
        &["--thumbnail-source"],
        |_| {
            stats.helper_launches.fetch_add(1, Ordering::Relaxed);
        },
    )?;
    check_current(file, uri, before, cancel, deadline)?;
    let (isolation, payload) = isolation_header(&output)?;
    if payload.starts_with(b"E:") {
        let prepared = parse_reply(payload.to_vec());
        if matches!(prepared, Err("unsupported" | "decode_failed")) {
            if let Some(session) = &session {
                let _ = session.record_runtime_failure(&meta, &identity, unix_seconds());
            }
        }
        return Ok(PreparedReply { prepared, isolation: isolation.to_owned() });
    }
    let (source, payload) = source_reply(payload)?;
    let png = payload.strip_prefix(b"P\n").ok_or("invalid_reply")?;
    if png.len() > MAX_THUMB_OUTPUT - 2 || !fits_source(png, source) {
        return Err("invalid_reply");
    }
    if let Some(session) = &session {
        if let Some(annotated) = annotate_thumbnail(png, &meta, &identity, source.0, source.1) {
            check_current(file, uri, before, cancel, deadline)?;
            if session.replace(SizeClass::Large, &annotated, &meta).is_ok() {
                let _ = session.clear_failure(uri.as_str());
                if let Some((shared, _)) = roots {
                    let shared = ThumbnailCache::new(shared);
                    let _ = shared.store_bounded(
                        SizeClass::Large,
                        &annotated,
                        &meta,
                        DISK_ENTRIES,
                        DISK_BYTES,
                    );
                }
            }
        }
    }
    check_current(file, uri, before, cancel, deadline)?;
    Ok(PreparedReply { prepared: parse_reply(payload.to_vec()), isolation: isolation.to_owned() })
}
fn unix_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|value| i64::try_from(value.as_secs()).ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn bmp(color: [u8; 3]) -> Vec<u8> {
        let mut bytes = vec![0; 54 + 24];
        bytes[..2].copy_from_slice(b"BM");
        bytes[2..6].copy_from_slice(&78_u32.to_le_bytes());
        bytes[10..14].copy_from_slice(&54_u32.to_le_bytes());
        bytes[14..18].copy_from_slice(&40_u32.to_le_bytes());
        bytes[18..22].copy_from_slice(&4_u32.to_le_bytes());
        bytes[22..26].copy_from_slice(&2_u32.to_le_bytes());
        bytes[26..28].copy_from_slice(&1_u16.to_le_bytes());
        bytes[28..30].copy_from_slice(&24_u16.to_le_bytes());
        for pixel in bytes[54..].chunks_exact_mut(3) {
            pixel.copy_from_slice(&color);
        }
        bytes
    }
    fn request(
        path: &Path,
        roots: &(PathBuf, PathBuf),
        helper: &Path,
        stats: &RuntimeStats,
    ) -> Result<Prepared, Box<dyn std::error::Error>> {
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        let file = File::open(path)?;
        let before = file.metadata()?;
        let reply = prepare_at(
            &file,
            &uri,
            &before,
            &CancellationToken::new(),
            Instant::now() + Duration::from_secs(3),
            (helper, false),
            CacheContext { roots: Some(roots), stats },
        )
        .map_err(io::Error::other)?;
        reply.prepared.map_err(|error| io::Error::other(error).into())
    }
    fn crc(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;
        for byte in bytes {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
            }
        }
        !crc
    }
    #[test]
    fn default_unit_requests_cannot_open_user_cache() {
        assert!(ROOTS.is_none());
    }
    #[test]
    fn disk_hit_redecodes_cached_raster_and_edits_replacements_and_hostile_idat_miss()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let roots = (temp.path().join("shared"), temp.path().join("private"));
        let path = temp.path().join("raw-\u{0444}.bmp");
        std::fs::write(&path, bmp([20, 80, 160]))?;
        let helper = helper_path().map_err(io::Error::other)?;
        let initial = File::open(&path)?.metadata()?;
        assert_ne!(initial.mtime_nsec(), 0, "fixture requires precise local timestamps");
        assert_ne!(initial.ctime_nsec(), 0, "fixture requires precise local timestamps");
        assert!(ROOTS.is_none(), "default unit preview requests must never touch user caches");
        let stats = RuntimeStats::default();
        let launches_start = stats.helper_launches.load(Ordering::Relaxed);
        let source_start = stats.source_generations.load(Ordering::Relaxed);
        let decode_start = stats.cache_decodes.load(Ordering::Relaxed);
        let hits_start = stats.cache_hits.load(Ordering::Relaxed);
        let first = request(&path, &roots, &helper, &stats)?;
        assert!(
            matches!(&first, Prepared::Image(source) if source.starts_with("data:image/png;base64,"))
        );
        let second = request(&path, &roots, &helper, &stats)?;
        assert_eq!(
            first, second,
            "same actual raster survives persisted annotation and sandbox re-decode"
        );
        assert_eq!(stats.source_generations.load(Ordering::Relaxed), source_start + 1);
        assert_eq!(stats.cache_decodes.load(Ordering::Relaxed), decode_start + 1);
        assert_eq!(stats.cache_hits.load(Ordering::Relaxed), hits_start + 1);
        assert_eq!(stats.helper_launches.load(Ordering::Relaxed), launches_start + 2);
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        let private = ThumbnailCache::new(&roots.1);
        let cache_path = private.path_for(SizeClass::Large, uri.as_str());
        let mut hostile = std::fs::read(&cache_path)?;
        let mut offset = 8;
        while offset < hostile.len() {
            let count = u32::from_be_bytes(hostile[offset..offset + 4].try_into()?) as usize;
            if &hostile[offset + 4..offset + 8] == b"IDAT" {
                hostile[offset + 8..offset + 8 + count].fill(0xff);
                let crc = crc(&hostile[offset + 4..offset + 8 + count]);
                hostile[offset + 8 + count..offset + 12 + count]
                    .copy_from_slice(&crc.to_be_bytes());
                break;
            }
            offset += count + 12;
        }
        assert!(
            runtime_metadata(&hostile).is_some(),
            "hostile fixture passes structural CRC validation"
        );
        std::fs::write(&cache_path, hostile)?;
        assert_eq!(request(&path, &roots, &helper, &stats)?, first);
        assert_eq!(stats.source_generations.load(Ordering::Relaxed), source_start + 2);
        assert_eq!(stats.cache_hits.load(Ordering::Relaxed), hits_start + 1);
        // Keep size and mtime exactly equal; ctime ns must invalidate the private stamp.
        std::fs::write(&path, bmp([170, 30, 60]))?;
        let time = std::time::UNIX_EPOCH
            + Duration::new(u64::try_from(initial.mtime())?, u32::try_from(initial.mtime_nsec())?);
        File::options()
            .write(true)
            .open(&path)?
            .set_times(std::fs::FileTimes::new().set_modified(time))?;
        let edited = request(&path, &roots, &helper, &stats)?;
        assert_ne!(edited, first, "same-size/same-mtime edit changes actual output pixels");
        assert_eq!(
            request(&path, &roots, &helper, &stats)?,
            edited,
            "stale shared entry must not cause perpetual private misses"
        );
        let pinned = File::open(&path)?;
        let before = pinned.metadata()?;
        let replacement = temp.path().join("replacement.bmp");
        std::fs::write(&replacement, bmp([70, 140, 220]))?;
        std::fs::rename(replacement, &path)?;
        assert!(
            !source_current(&pinned, &uri, &before),
            "pinned fd alone cannot accept a replaced pathname"
        );
        assert_ne!(request(&path, &roots, &helper, &stats)?, edited);
        let coarse = std::time::UNIX_EPOCH + Duration::from_secs(u64::try_from(initial.mtime())?);
        File::options()
            .write(true)
            .open(&path)?
            .set_times(std::fs::FileTimes::new().set_modified(coarse))?;
        let coarse_start = stats.source_generations.load(Ordering::Relaxed);
        let hits = stats.cache_hits.load(Ordering::Relaxed);
        assert_eq!(
            request(&path, &roots, &helper, &stats)?,
            request(&path, &roots, &helper, &stats)?
        );
        assert_eq!(
            stats.source_generations.load(Ordering::Relaxed),
            coarse_start + 2,
            "coarse timestamp source must bypass disk reuse"
        );
        assert_eq!(stats.cache_hits.load(Ordering::Relaxed), hits);
        let unsupported = temp.path().join("unsupported.txt");
        std::fs::write(&unsupported, b"not a raster image")?;
        let failure_start = stats.source_generations.load(Ordering::Relaxed);
        assert!(request(&unsupported, &roots, &helper, &stats).is_err());
        assert!(request(&unsupported, &roots, &helper, &stats).is_err());
        assert_eq!(
            stats.source_generations.load(Ordering::Relaxed),
            failure_start + 1,
            "a full-identity negative hit suppresses repeat source generation"
        );
        let cancel = CancellationToken::new();
        cancel.cancel();
        assert_eq!(
            check_current(&pinned, &uri, &before, &cancel, Instant::now() + Duration::from_secs(1)),
            Err("cancelled")
        );
        Ok(())
    }
    #[test]
    fn dimension_header_is_bounded() -> Result<(), Box<dyn std::error::Error>> {
        assert!(source_reply(b"D:0:1\nP\n").is_err());
        assert!(source_reply(b"D:9999999:9999999\nP\n").is_err());
        assert_eq!(source_reply(b"D:4:2\nP\n")?, ((4, 2), b"P\n".as_slice()));
        Ok(())
    }
}
