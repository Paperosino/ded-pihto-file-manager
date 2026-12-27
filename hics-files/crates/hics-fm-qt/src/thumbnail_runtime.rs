//! Disk bytes are never UI image sources: every hit goes through the same sandbox decoder.
//!
//! The shared TMS cache always stores annotated PNG. The private L2 cache stores
//! WebP (lossless for text/SVG/screenshots, lossy q=82 otherwise) or AVIF when
//! `thumbs.l2_codec` selects it; legacy private PNG entries migrate on a cache hit.
use super::*;
use hics_fm_backend_local::sealed as sys;
use hics_fm_backend_local::{
    SizeClass, ThumbnailCache, ThumbnailMeta, annotate_thumbnail, runtime_metadata,
};
use std::os::unix::fs::MetadataExt;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use sys::sealed_input;

fn cache_result<T>(
    directory: &'static str,
    result: Result<T, hics_fm_backend_local::CacheError>,
) -> Option<T> {
    match result {
        Ok(value) => Some(value),
        Err(error) => {
            if error.is_no_space() {
                report_full(directory);
            } else {
                // Cache errors may contain private paths. Keep only the operation class.
                tracing::debug!(target: "hics_files", component = "thumbnail_runtime", directory, "Thumbnail cache operation failed");
            }
            None
        },
    }
}

fn report_full(directory: &'static str) {
    static INCIDENTS: LazyLock<std::sync::Mutex<hics_fm_backend_local::IncidentLog>> =
        LazyLock::new(Default::default);
    if INCIDENTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner).should_log(directory) {
        tracing::warn!(target: "hics_files", component = "thumbnail_runtime", detail = %directory, "Thumbnail cache : ENOSPC");
    }
}

// The shared TMS cache stays PNG. Only the private L2 cache stores encoded
// WebP/AVIF. The encoder runs as a fixed-argument process on a blocking worker;
// its input is the already sandbox-sanitized PNG from the preview helper, never
// the untrusted source file. Output is bounded and killed on cancel/deadline.
fn run_l2_encoder(
    args: &[&str],
    png: &[u8],
    cancel: &CancellationToken,
    deadline: Instant,
) -> Option<Vec<u8>> {
    if cancel.is_cancelled() || Instant::now() >= deadline {
        return None;
    }
    let mut command = Command::new("ffmpeg");
    command.env_clear();
    command.env("PATH", "/usr/bin:/bin");
    command.env("LC_ALL", "C");
    command.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-f",
        "image2pipe",
        "-vcodec",
        "png",
        "-i",
        "pipe:0",
        "-frames:v",
        "1",
    ]);
    command.args(args);
    encoder::exchange(command, png, cancel, deadline)
}

#[path = "thumbnail_encoder.rs"]
mod encoder;

fn encode_l2(
    codec: &str,
    lossless: bool,
    png: &[u8],
    cancel: &CancellationToken,
    deadline: Instant,
) -> Option<Vec<u8>> {
    let quality = ThumbnailCache::l2_quality().to_string();
    match codec {
        "webp" => {
            let lossless_flag = if lossless { "1" } else { "0" };
            let bytes = run_l2_encoder(
                &[
                    "-c:v",
                    "libwebp",
                    "-lossless",
                    lossless_flag,
                    "-quality",
                    quality.as_str(),
                    "-f",
                    "webp",
                    "pipe:1",
                ],
                png,
                cancel,
                deadline,
            )?;
            ThumbnailCache::l2_container_matches(codec, &bytes).then_some(bytes)
        },
        "avif" => {
            let crf = if lossless { "0" } else { "32" };
            let with_still = [
                "-c:v",
                "libaom-av1",
                "-still-picture",
                "1",
                "-cpu-used",
                "8",
                "-crf",
                crf,
                "-b:v",
                "0",
                "-f",
                "avif",
                "pipe:1",
            ];
            let without_still = [
                "-c:v",
                "libaom-av1",
                "-cpu-used",
                "8",
                "-crf",
                crf,
                "-b:v",
                "0",
                "-f",
                "avif",
                "pipe:1",
            ];
            let svt = ["-c:v", "libsvtav1", "-preset", "12", "-crf", crf, "-f", "avif", "pipe:1"];
            for args in [with_still.as_slice(), without_still.as_slice(), svt.as_slice()] {
                if cancel.is_cancelled() || Instant::now() >= deadline {
                    return None;
                }
                if let Some(bytes) = run_l2_encoder(args, png, cancel, deadline) {
                    if ThumbnailCache::l2_container_matches(codec, &bytes) {
                        return Some(bytes);
                    }
                }
            }
            None
        },
        _ => None,
    }
}

fn publish_shared(cache: &ThumbnailCache, class: SizeClass, png: &[u8], meta: &ThumbnailMeta) {
    let directory = class.directory();
    if matches!(
        cache_result(directory, cache.store_bounded(class, png, meta, DISK_ENTRIES, DISK_BYTES)),
        Some(Some(hics_fm_backend_local::WriteOutcome::NoSpace))
    ) {
        report_full(directory);
    }
}

const DISK_BYTES: u64 = 64 * 1024 * 1024;
const DISK_ENTRIES: usize = 256;
static ROOTS: LazyLock<Option<(PathBuf, PathBuf)>> = LazyLock::new(|| {
    let base = crate::qt_profile::current()?.search.cache_root();
    Some((base.join("thumbnails"), base.join("hics-fm/thumbs")))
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
    cache_only: bool,
    roots: Option<&'a (PathBuf, PathBuf)>,
    stats: &'a RuntimeStats,
    config: Option<&'a Path>,
}

fn stamp(metadata: &std::fs::Metadata) -> String {
    let (dev, ino, size, mt, mn, ct, cn) = fingerprint(metadata);
    format!("{dev}:{ino}:{size}:{mt}:{mn}:{ct}:{cn}")
}
pub(super) fn source_current(file: &File, uri: &Uri, before: &std::fs::Metadata) -> bool {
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
fn split_normal(bytes: &[u8]) -> Result<(Option<&[u8]>, &[u8]), &'static str> {
    let Some(body) = bytes.strip_prefix(b"N:") else { return Ok((None, bytes)) };
    let end = body.iter().take(7).position(|b| *b == b'\n').ok_or("invalid_reply")?;
    let length = std::str::from_utf8(body.get(..end).ok_or("invalid_reply")?)
        .ok()
        .and_then(|n| n.parse::<usize>().ok())
        .filter(|n| (1..=MAX_THUMB_OUTPUT).contains(n))
        .ok_or("invalid_reply")?;
    let (normal, rest) = body
        .get(end + 1..)
        .ok_or("invalid_reply")?
        .split_at_checked(length)
        .ok_or("invalid_reply")?;
    Ok((Some(normal), rest))
}
fn source_reply(payload: &[u8]) -> Result<((u32, u32), &[u8]), &'static str> {
    let end = payload.iter().position(|byte| *byte == b'\n').ok_or("invalid_reply")?;
    if end > 32 {
        return Err("invalid_reply");
    }
    let header = std::str::from_utf8(payload.get(..end).ok_or("invalid_reply")?)
        .map_err(|_| "invalid_reply")?;
    let (width, height) =
        header.strip_prefix("D:").and_then(|text| text.split_once(':')).ok_or("invalid_reply")?;
    let source = (
        width.parse::<u32>().map_err(|_| "invalid_reply")?,
        height.parse::<u32>().map_err(|_| "invalid_reply")?,
    );
    if source.0 == 0 || source.1 == 0 || u64::from(source.0) * u64::from(source.1) > 128_000_000 {
        return Err("invalid_reply");
    }
    Ok((source, payload.get(end + 1..).ok_or("invalid_reply")?))
}

pub(super) fn record_unreadable(uri: &Uri) {
    let Some(roots) = ROOTS.as_ref() else { return };
    let config = crate::preferences::config_path();
    record_unreadable_at(roots, config.as_deref(), uri);
}

pub(super) fn record_unreadable_at(roots: &(PathBuf, PathBuf), config: Option<&Path>, uri: &Uri) {
    let Ok(metadata) = std::fs::symlink_metadata(std::ffi::OsStr::from_bytes(uri.local_bytes()))
    else {
        return;
    };
    let cache = ThumbnailCache::new(&roots.0);
    let policy = crate::preferences::thumbnail_policy(config);
    let now = unix_seconds();
    if matches!(cache.failed_before(uri.as_str(), metadata.mtime(), policy, now), Ok(Some(_))) {
        return;
    }
    let meta = ThumbnailMeta {
        uri: uri.as_str().to_owned(),
        mtime: metadata.mtime(),
        size: Some(metadata.len()),
        mime_type: "inode/symlink".to_owned(),
    };
    cache_result("shared/fail", cache.record_failure(&meta.uri, &meta, &|| now));
}

pub(super) fn prepare(
    file: &File,
    uri: &Uri,
    before: &std::fs::Metadata,
    cancel: &CancellationToken,
    deadline: Instant,
    decoder: (&Path, bool),
    cache_only: bool,
) -> Result<PreparedReply, &'static str> {
    prepare_at(
        file,
        uri,
        before,
        cancel,
        deadline,
        decoder,
        CacheContext {
            cache_only,
            roots: ROOTS.as_ref(),
            stats: &STATS,
            config: ROOTS.as_ref().and_then(|_| crate::preferences::config_path()).as_deref(),
        },
    )
}
// Trim only a trailing incomplete UTF-8 sequence at a bounded-prefix cut, so
// a long text file is not mislabeled binary merely because a codepoint spans
// the window boundary. Malformed bytes elsewhere still fail text_or_binary.
fn trim_incomplete_utf8(bytes: &[u8]) -> &[u8] {
    match std::str::from_utf8(bytes) {
        Err(err) if err.error_len().is_none() => bytes.get(..err.valid_up_to()).unwrap_or(bytes),
        _ => bytes,
    }
}

// Recognize an XML document whose document element is SVG. The input is the
// already bounded prefix; a root outside the window is not guessed.
// A cache hint, never permission to render. Do not feed even a prefix to
// a general XML parser in the application. Skip complete processing instructions
// and comments, then match the root tag only. DTDs and incomplete prefixes
// remain generic text. Actual SVG parsing belongs to the sandbox.
fn svg_document(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else { return false };
    let mut rest = text.strip_prefix('\u{feff}').unwrap_or(text).trim_ascii_start();
    loop {
        let skipped = if let Some(comment) = rest.strip_prefix("<!--") {
            comment.split_once("-->")
        } else if let Some(instruction) = rest.strip_prefix("<?") {
            instruction.split_once("?>")
        } else {
            break;
        };
        let Some((_, tail)) = skipped else { return false };
        rest = tail.trim_ascii_start();
    }
    let Some(tag) = rest.strip_prefix('<') else { return false };
    let Some((name, _)) = tag.split_once([' ', '\t', '\r', '\n', '>', '/']) else {
        return false;
    };
    name == "svg"
        || name.strip_suffix(":svg").is_some_and(|prefix| {
            !prefix.is_empty()
                && prefix.bytes().all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
        })
}

// Sniff raster signatures, text/plain and image/svg+xml from one bounded
// prefix. Positional reads leave the inherited input offset unchanged,
// including after a cache miss.
fn source_mime(file: &File) -> &'static str {
    use std::os::unix::fs::FileExt;
    let mut bytes = [0u8; hics_fm_backend_local::SNIFF_LIMIT];
    let mut filled = 0usize;
    while let Some(tail) = bytes.get_mut(filled..).filter(|t| !t.is_empty()) {
        match file.read_at(tail, filled as u64) {
            Ok(0) => break,
            Ok(count) => filled += count,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {},
            Err(_) => return "application/octet-stream",
        }
    }
    let Some(header) = bytes.get(..filled) else { return "application/octet-stream" };
    match header {
        [0, 1, 0, 0, ..] => return "font/ttf",
        bytes if bytes.starts_with(b"OTTO") => return "font/otf",
        bytes if bytes.starts_with(b"ttcf") => return "font/collection",
        [0xff, 0xd8, 0xff, ..] => return "image/jpeg",
        [b'B', b'M', ..] => return "image/bmp",
        bytes if bytes.starts_with(b"\x89PNG\r\n\x1a\n") => return "image/png",
        bytes if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") => {
            return "image/gif";
        },
        bytes if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") => {
            return "image/webp";
        },
        _ => {},
    }
    let truncated = filled == hics_fm_backend_local::SNIFF_LIMIT
        && file.metadata().is_ok_and(|metadata| metadata.len() > filled as u64);
    let text = if truncated { trim_incomplete_utf8(header) } else { header };
    if hics_fm_backend_local::text_or_binary(Some(text)) != "text/plain" {
        return "application/octet-stream";
    }
    if svg_document(text) { "image/svg+xml" } else { "text/plain" }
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
    let CacheContext { roots, stats, config, cache_only } = context;
    let (helper, sandbox) = decoder;
    check_current(file, uri, before, cancel, deadline)?;
    let meta = ThumbnailMeta {
        uri: uri.as_str().to_owned(),
        mtime: before.mtime(),
        size: Some(before.len()),
        mime_type: source_mime(file).to_owned(),
    };
    let identity = stamp(before);
    let l2_codec = crate::preferences::thumbnail_l2_codec(config);
    let private = roots.map(|(_, private)| ThumbnailCache::new(private));
    if before.len() == 0 {
        if let Some(cache) = roots.map(|(shared, _)| ThumbnailCache::new(shared)) {
            let policy = crate::preferences::thumbnail_policy(config);
            let now = unix_seconds();
            match cache.failed_before(&meta.uri, meta.mtime, policy, now) {
                Ok(Some(_)) => {},
                Ok(None) => {
                    cache_result("shared/fail", cache.record_failure(&meta.uri, &meta, &|| now));
                },
                Err(_) => return Err("cache_storage"),
            }
        }
        return Err("unsupported");
    }
    // Busy or inaccessible disk cache is a direct-decode fallback, never a UI-thread wait.
    // Zero nanoseconds can indicate a coarse timestamp filesystem. Do not persist/reuse there.
    let precise = before.mtime_nsec() != 0 && before.ctime_nsec() != 0;
    let budget = crate::preferences::thumbnail_budget(config);
    let touch = || {
        if let (Some((_, root)), Some(cache)) = (roots, &private) {
            let path = cache.path_for(SizeClass::Large, uri.as_str());
            if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
                if let Err(e) = hics_fm_meta::touch_thumbnail(root, name) {
                    if matches!(e,hics_fm_meta::Error::Io(ref err) if err.raw_os_error()==Some(libc::ENOSPC))
                    {
                        report_full("private/index");
                    }
                }
            }
        }
    };
    // Serialize short local cache sections on blocking workers. Otherwise a
    // sibling decoding another image can make a successful refresh skip its
    // disk publication. Other processes still get nonblocking admission.
    static LOCAL_CACHE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let admit = || {
        let cache = private.as_ref().filter(|_| precise)?;
        let guard = LOCAL_CACHE.lock().ok()?;
        if cancel.is_cancelled() || Instant::now() >= deadline {
            return None;
        }
        let session = cache_result("private", cache.private_session(1024, budget))??;
        Some((guard, session))
    };
    let shared = roots.map(|(shared, _)| ThumbnailCache::new(shared));
    let decode_cached = |bytes: &[u8]| -> Result<Option<PreparedReply>, &'static str> {
        // A valid standards-compliant thumbnail from another application has no
        // Hics::* chunks. TMS metadata was already checked by ThumbnailCache::read;
        // accept it regardless of Software. Our own entries still require the bound
        // source identity and dimension guard.
        let own = runtime_metadata(bytes);
        let expected = own.as_ref().and_then(|(stored_identity, width, height)| {
            (stored_identity.as_str() == identity.as_str()).then_some((*width, *height))
        });
        if own.is_some() && expected.is_none() {
            return Ok(None);
        }
        let Ok(input) = sealed_input(bytes) else { return Ok(None) };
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
                if expected.is_none_or(|dims| fits_source(png, dims)) {
                    check_current(file, uri, before, cancel, deadline)?;
                    if let Some(size) = expected.filter(|_| {
                        matches!(meta.mime_type.as_str(), "image/jpeg" | "image/png" | "image/bmp")
                    }) {
                        super::inspector::remember(fingerprint(before), size);
                    }
                    stats.cache_hits.fetch_add(1, Ordering::Relaxed);
                    return Ok(Some(PreparedReply {
                        prepared: parse_reply(payload.to_vec()),
                        isolation: isolation.to_owned(),
                    }));
                }
            }
        }
        // Corrupt cache data never falls through to QML's decoder.
        check_current(file, uri, before, cancel, deadline)?;
        Ok(None)
    };
    let (local, legacy_hit, local_bad) = if let Some((guard, session)) = admit() {
        let mut legacy = false;
        let mut bad = false;
        let found = match session.read_l2(l2_codec, uri.as_str(), &meta, &identity) {
            Ok(Some(bytes)) => Some(bytes),
            Ok(None) => match session.read_legacy_png(uri.as_str(), &meta, &identity) {
                Ok(Some(bytes)) => {
                    legacy = true;
                    Some(bytes)
                },
                Ok(None) => None,
                Err(_) => None,
            },
            Err(_) => {
                bad = true;
                None
            },
        };
        if found.is_some() {
            touch();
        }
        drop(session);
        drop(guard); // Never hold either lock during sandbox decode.
        (found, legacy, bad)
    } else {
        (None, false, false)
    };
    let local_some = local.is_some() || local_bad;
    if let Some(bytes) = local.as_deref() {
        if let Some(reply) = decode_cached(bytes)? {
            // Old private PNG entries are migrated to the selected codec after a
            // successful sandbox decode. Never migrate during a cache-only hover.
            if legacy_hit && !cache_only {
                if let Some((width, height)) = dimensions(bytes) {
                    let lossless = ThumbnailCache::l2_is_lossless(&meta.mime_type, uri.as_str());
                    if let Some(encoded) = encode_l2(l2_codec, lossless, bytes, cancel, deadline) {
                        if let Some((_guard, session)) = admit() {
                            cache_result(
                                "private/large",
                                session.replace_l2(
                                    l2_codec,
                                    &encoded,
                                    &meta,
                                    &identity,
                                    (width, height),
                                ),
                            );
                        }
                    }
                }
            }
            return Ok(reply);
        }
    }
    // A shared TMS entry is independent of private admission: accept it even on
    // coarse filesystems or when the admission lock/session is unavailable. A
    // corrupt private entry is not silently replaced by a stale shared copy.
    if !local_some {
        if let Some(bytes) = shared
            .as_ref()
            .and_then(|cache| cache.read(SizeClass::Large, uri.as_str(), &meta).ok().flatten())
        {
            if let Some(reply) = decode_cached(&bytes)? {
                return Ok(reply);
            }
        }
    }
    if cache_only {
        return Err("cache_miss");
    }
    let policy = crate::preferences::thumbnail_policy(config);
    let now = unix_seconds();
    // Foreign failure records also apply on coarse filesystems and when the
    // private admission lock is occupied. Neither case permits a private write.
    // Core scanning skips unreadable namespaces while still consulting later
    // valid records; an inaccessible cache root simply yields no failure record.
    let blocked = match shared.as_ref() {
        Some(cache) => match cache.failed_before(uri.as_str(), meta.mtime, policy, now) {
            Ok(Some(_)) => true,
            Ok(None) => false,
            Err(_) => return Err("cache_storage"),
        },
        None => false,
    };
    let recent = admit().is_some_and(|(_guard, entry)| {
        entry.failed_recently(&meta, &identity, now, policy.ttl_seconds()).unwrap_or(false)
    });
    #[cfg(debug_assertions)]
    if std::env::var("HICS_FM_TEST_THUMB_URI").as_deref() == Ok(uri.as_str()) {
        tracing::warn!(target: "hics_files", component = "thumbnail_runtime", foreign_or_shared = blocked, private = recent, "thumbnail admission foreign_or_shared={blocked} private={recent}");
    }
    if blocked || recent {
        check_current(file, uri, before, cancel, deadline)?;
        return Err("unsupported");
    }
    check_current(file, uri, before, cancel, deadline)?;
    #[cfg(debug_assertions)]
    if std::env::var("HICS_FM_TEST_THUMB_URI").as_deref() == Ok(uri.as_str()) {
        tracing::warn!(target: "hics_files", component = "thumbnail_runtime", "thumbnail probe source generation");
    }
    if !super::schedule::permits_source(&meta.mime_type) {
        return Err("unsupported");
    }
    super::thumbnail_jobs::admit(uri.as_str())?;
    stats.source_generations.fetch_add(1, Ordering::Relaxed);
    let output = match run_helper_observed(
        file,
        helper,
        cancel,
        deadline,
        sandbox,
        &[match (precise && private.is_some(), policy.write_all_classes) {
            (false, _) => "--thumbnail-source",
            (true, true) => "--thumbnail-source-all",
            (true, false) => "--thumbnail-source-auto",
        }],
        |_| {
            stats.helper_launches.fetch_add(1, Ordering::Relaxed);
        },
    ) {
        Ok(output) => output,
        Err(error) => {
            // A crashed or timed-out helper is a generation failure: record a
            // TMS fail file so the corrupt source is not decoded on every request.
            if matches!(error, "helper_failed" | "timeout") {
                if let Some((_guard, session)) = admit() {
                    let usage = roots
                        .and_then(|(_, root)| hics_fm_meta::thumbnail_recency(root).ok())
                        .unwrap_or_default();
                    let session = session.with_usage(usage);
                    cache_result(
                        "private/fail",
                        session.record_runtime_failure(&meta, &identity, unix_seconds()),
                    );
                }
                if let Some(cache) = &shared {
                    cache_result(
                        "shared/fail",
                        cache.record_failure(&meta.uri, &meta, &|| unix_seconds()),
                    );
                }
            }
            return Err(error);
        },
    };
    check_current(file, uri, before, cancel, deadline)?;
    let (isolation, payload) = isolation_header(&output)?;
    if payload.starts_with(b"E:") {
        let prepared = parse_reply(payload.to_vec());
        if matches!(prepared, Err("unsupported" | "decode_failed")) {
            if let Some((_guard, session)) = admit() {
                let usage = roots
                    .and_then(|(_, root)| hics_fm_meta::thumbnail_recency(root).ok())
                    .unwrap_or_default();
                let session = session.with_usage(usage);
                cache_result(
                    "private/fail",
                    session.record_runtime_failure(&meta, &identity, unix_seconds()),
                );
            }
            if let Some(cache) = &shared {
                cache_result("shared/fail", cache.record_failure(&meta.uri, &meta, &unix_seconds));
            }
        }
        return Ok(PreparedReply { prepared, isolation: isolation.to_owned() });
    }
    let (normal, payload) = split_normal(payload)?;
    let (source, payload) = source_reply(payload)?;
    let png = payload.strip_prefix(b"P\n").ok_or("invalid_reply")?;
    if png.len() > MAX_THUMB_OUTPUT - 2 || !fits_source(png, source) {
        return Err("invalid_reply");
    }
    if let Some(cache) = &shared {
        cache_result("shared/fail", cache.clear_failure(uri.as_str()));
    }
    if matches!(meta.mime_type.as_str(), "image/jpeg" | "image/png" | "image/bmp") {
        super::inspector::remember(fingerprint(before), source);
    }
    if let Some(annotated) = annotate_thumbnail(png, &meta, &identity, source.0, source.1) {
        check_current(file, uri, before, cancel, deadline)?;
        // Publish the shared TMS classes independently of private admission.
        if let Some(cache) = &shared {
            publish_shared(cache, SizeClass::Large, &annotated, &meta);
            let small = normal.unwrap_or(png);
            if (policy.write_all_classes || source.0.max(source.1) < 256)
                && fits_source(small, source)
                && dimensions(small).is_some_and(|(w, h)| w.max(h) <= 128)
            {
                if let Some(bytes) = annotate_thumbnail(small, &meta, &identity, source.0, source.1)
                {
                    publish_shared(cache, SizeClass::Normal, &bytes, &meta);
                }
            }
        }
        // The shared TMS copy above is PNG. Encode only the private L2 raster,
        // outside the admission lock, and reject it if the source moved meanwhile.
        let l2_bytes = if private.is_some() && precise {
            encode_l2(
                l2_codec,
                ThumbnailCache::l2_is_lossless(&meta.mime_type, uri.as_str()),
                png,
                cancel,
                deadline,
            )
        } else {
            None
        };
        check_current(file, uri, before, cancel, deadline)?;
        if let Some((_guard, session)) = admit() {
            cache_result("private/fail", session.clear_failure(uri.as_str()));
            let usage = roots
                .and_then(|(_, root)| hics_fm_meta::thumbnail_recency(root).ok())
                .unwrap_or_default();
            let session = session.with_usage(usage);
            if let (Some(encoded), Some((width, height))) = (l2_bytes, dimensions(png)) {
                if cache_result(
                    "private/large",
                    session.replace_l2(l2_codec, &encoded, &meta, &identity, (width, height)),
                )
                .is_some()
                {
                    touch();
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
    // In-memory BMP fixtures for the real thumbnail helper.
    fn bmp(color: [u8; 3]) -> Vec<u8> {
        let mut bytes = header(48, 48);
        for _ in 0..48 * 48 {
            bytes.extend_from_slice(&color);
        }
        bytes
    }
    fn header(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"BM".to_vec();
        for field in [54 + width * height * 3, 0, 54, 40, width, height] {
            bytes.extend_from_slice(&field.to_le_bytes());
        }
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&24u16.to_le_bytes());
        bytes.resize(54, 0);
        bytes
    }
    fn bitmap(edge: u32, height: u32) -> Vec<u8> {
        let mut data = header(edge, height);
        let len = 54 + edge as usize * height as usize * 3;
        for byte in [17, 75, 129].into_iter().cycle().take((len - 54).min(48 * 48 * 3)) {
            data.push(byte);
        }
        data.resize(len, 42);
        data
    }

    #[test]
    fn utf8_cut_preserves_invalid_prefixes() {
        for ch in ["é", "界", "🎵"] {
            let text = format!("abc{ch}");
            for n in 3..text.len() {
                assert_eq!(trim_incomplete_utf8(&text.as_bytes()[..n]), b"abc", "cut at {n}");
            }
            assert_eq!(trim_incomplete_utf8(text.as_bytes()), text.as_bytes(), "complete input");
        }
        for bad in [b"\xff\xe2".as_slice(), b"\xed\xa0", b"\x80", b"\xf5"] {
            assert_eq!(trim_incomplete_utf8(bad), bad, "malformed bytes must stay visible");
        }
    }
    fn request(
        path: &Path,
        roots: &(PathBuf, PathBuf),
        helper: &Path,
        stats: &RuntimeStats,
    ) -> Result<Prepared, Box<dyn std::error::Error>> {
        test_request(path, roots, helper, stats, false)
    }
    fn test_request(
        path: &Path,
        roots: &(PathBuf, PathBuf),
        helper: &Path,
        stats: &RuntimeStats,
        cache_only: bool,
    ) -> Result<Prepared, Box<dyn std::error::Error>> {
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        let file = File::open(path)?;
        let before = file.metadata()?;
        // Two real decoders at most. Queue before starting the unchanged request deadline.
        use std::sync::{Mutex, TryLockError};
        static FAST: Mutex<()> = Mutex::new(());
        static QUEUED: Mutex<()> = Mutex::new(());
        let queued = Instant::now();
        let _slot = match FAST.try_lock() {
            Ok(slot) => slot,
            Err(TryLockError::WouldBlock) => {
                QUEUED.lock().map_err(|e| io::Error::other(e.to_string()))?
            },
            Err(TryLockError::Poisoned(e)) => return Err(io::Error::other(e.to_string()).into()),
        };
        let start = Instant::now();
        let launches = stats.helper_launches.load(Ordering::Relaxed);
        prepare_at(
            &file,
            &uri,
            &before,
            &CancellationToken::new(),
            start + Duration::from_secs(3),
            (helper, false),
            CacheContext {
                cache_only,
                roots: Some(roots),
                stats,
                config: Some(&roots.0.with_extension("toml")),
            },
        )
        .and_then(|reply| reply.prepared)
        .inspect_err(|error| {
            eprintln!(
                "thumbnail prepare {error}: input={} bytes, queued={:?}, processing={:?}, launches={}",
                before.len(),
                start.duration_since(queued),
                start.elapsed(),
                stats.helper_launches.load(Ordering::Relaxed).saturating_sub(launches)
            );
        })
        .map_err(|error| io::Error::other(error).into())
    }
    #[test]
    fn hover_reads_cache_without_generating() -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let roots = (temp.path().join("shared"), temp.path().join("private"));
        // A screenshot name selects lossless L2 so a warm cache hit must return
        // exactly the same raster as the fresh helper decode.
        let path = temp.path().join("Screenshot hover.bmp");
        std::fs::write(&path, bmp([30, 60, 90]))?;
        let helper = helper_path().map_err(io::Error::other)?;
        let stats = RuntimeStats::default();
        let miss = test_request(&path, &roots, &helper, &stats, true);
        assert!(
            matches!(miss,Err(ref e) if e.to_string()=="cache_miss"),
            "cold hover must report a cache miss"
        );
        assert_eq!(stats.helper_launches.load(Ordering::Relaxed), 0, "cold hover launched helper");
        let raster = request(&path, &roots, &helper, &stats)?;
        let source = fingerprint(&std::fs::metadata(&path)?);
        let cached = super::super::inspector::inspect(
            io::empty(),
            source,
            false,
            &CancellationToken::new(),
        )?;
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&cached)?["pixels"],
            "48 × 48",
            "missing dimensions after real decoder"
        );
        assert_eq!(
            test_request(&path, &roots, &helper, &stats, true)?,
            raster,
            "warm hover differs"
        );
        assert_eq!(
            stats.source_generations.load(Ordering::Relaxed),
            1,
            "hover decoded source again"
        );
        Ok(())
    }
    fn push_png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&u32::try_from(data.len()).unwrap_or(0).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let mut crc = !0u32;
        for byte in &out[out.len() - data.len() - 4..] {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
            }
        }
        out.extend_from_slice(&(!crc).to_be_bytes());
    }
    fn png_1x1() -> Vec<u8> {
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        push_png_chunk(&mut out, b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0]);
        push_png_chunk(&mut out, b"IDAT", &[120, 1, 1, 5, 0, 250, 255, 0, 0, 0, 0, 0, 0, 5, 0, 1]);
        push_png_chunk(&mut out, b"IEND", &[]);
        out
    }

    #[test]
    fn l2_codec_selection_produces_real_webp_lossless_and_lossy()
    -> Result<(), Box<dyn std::error::Error>> {
        let png = png_1x1();
        let cancel = CancellationToken::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        let lossless = encode_l2("webp", true, &png, &cancel, deadline).ok_or("webp lossless")?;
        let lossy = encode_l2("webp", false, &png, &cancel, deadline).ok_or("webp lossy")?;
        assert_eq!(
            lossless.get(..4),
            Some(b"RIFF".as_slice()),
            "lossless output must be a RIFF file"
        );
        assert_eq!(lossless.get(8..12), Some(b"WEBP".as_slice()), "lossless WEBP tag");
        assert!(
            lossless.windows(4).any(|fourcc| fourcc == b"VP8L"),
            "lossless L2 entry has no VP8L chunk"
        );
        assert!(
            ThumbnailCache::l2_container_matches("webp", &lossy),
            "lossy L2 entry is not a WebP container"
        );
        assert!(
            lossy.windows(4).any(|fourcc| fourcc == b"VP8 " || fourcc == b"VP8X"),
            "lossy q=82 L2 entry has no lossy VP8 chunk"
        );
        assert_ne!(lossless, lossy, "lossless and lossy WebP are identical");
        assert!(
            encode_l2("png", false, &png, &cancel, deadline).is_none(),
            "unknown codec encoded"
        );
        Ok(())
    }

    #[test]
    fn legacy_private_png_migrates_to_webp_on_cache_hit() -> Result<(), Box<dyn std::error::Error>>
    {
        let temp = tempfile::tempdir()?;
        let roots = (temp.path().join("shared"), temp.path().join("private"));
        let path = temp.path().join("legacy.bmp");
        let data = bmp([20, 80, 160]);
        std::fs::write(&path, &data)?;
        let helper = helper_path().map_err(io::Error::other)?;
        let stats = RuntimeStats::default();
        request(&path, &roots, &helper, &stats)?;
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        let private = ThumbnailCache::new(&roots.1);
        let webp_path =
            private.l2_path_for(SizeClass::Large, uri.as_str(), "webp").ok_or("webp path")?;
        std::fs::remove_file(&webp_path)?;
        let shared_path = ThumbnailCache::new(&roots.0).path_for(SizeClass::Large, uri.as_str());
        let legacy_png = std::fs::read(&shared_path)?;
        let metadata = std::fs::metadata(&path)?;
        let meta = ThumbnailMeta {
            uri: uri.as_str().to_owned(),
            mtime: metadata.mtime(),
            size: Some(metadata.len()),
            mime_type: "image/bmp".into(),
        };
        {
            let session =
                private.private_session(1024, DISK_BYTES)?.ok_or("private session busy")?;
            session.replace(SizeClass::Large, &legacy_png, &meta)?;
        }
        let legacy_path = private.path_for(SizeClass::Large, uri.as_str());
        assert!(legacy_path.is_file(), "legacy PNG fixture missing");
        let generations = stats.source_generations.load(Ordering::Relaxed);
        let reply = request(&path, &roots, &helper, &stats)?;
        assert_eq!(
            stats.source_generations.load(Ordering::Relaxed),
            generations,
            "legacy migration decoded the source again"
        );
        assert!(matches!(reply, Prepared::Image(_)), "migrated cache hit returned no image");
        hics_fm_test_fs::assert_absent!(legacy_path, "legacy PNG was not removed after migration");
        let migrated = std::fs::read(&webp_path)?;
        assert!(
            ThumbnailCache::l2_container_matches("webp", &migrated),
            "migrated private entry is not WebP"
        );
        Ok(())
    }
    #[test]
    fn empty_source_and_changed_observation_do_not_launch_helpers()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let roots = (temp.path().join("shared"), temp.path().join("private"));
        let path = temp.path().join("fake.png");
        std::fs::write(&path, [])?;
        let stats = RuntimeStats::default();
        assert!(
            request(&path, &roots, Path::new("/does-not-exist"), &stats).is_err(),
            "missing helper accepted for invalid source"
        );
        assert_eq!(stats.helper_launches.load(Ordering::Relaxed), 0);
        assert_eq!(stats.source_generations.load(Ordering::Relaxed), 0);
        std::fs::write(&path, bmp([0, 40, 80]))?;
        let mut file = File::open(&path)?;
        let before = file.metadata()?;
        {
            use std::io::{Seek, SeekFrom};
            file.seek(SeekFrom::Start(7))?;
            assert_eq!(source_mime(&file), "image/bmp", "suffix must not dictate source metadata");
            assert_eq!(
                file.stream_position()?,
                7,
                "source_mime must not move the inherited input offset"
            );
        }
        std::fs::write(&path, b"changed")?;
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        assert_eq!(
            check_current(
                &file,
                &uri,
                &before,
                &CancellationToken::new(),
                Instant::now() + Duration::from_secs(1)
            ),
            Err("source_changed")
        );
        let fail = ThumbnailCache::new(&roots.0).own_fail_path(uri.as_str());
        let bytes = std::fs::read(&fail)?;
        assert_eq!(
            hics_fm_backend_local::parse_metadata(&bytes).and_then(|meta| meta.size),
            Some(0),
            "zero-byte source must record a fail file with Thumb::Size=0"
        );
        hics_fm_test_fs::assert_absent!(
            &roots.1,
            "zero-byte source writes no private failure cache"
        );
        Ok(())
    }
    #[test]
    fn source_mime_detects_bounded_text_and_svg() -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let mut trailing_binary = vec![b'a'; hics_fm_backend_local::SNIFF_LIMIT];
        trailing_binary.extend_from_slice(b"\0after the window");
        let mut split_text = vec![b'a'; hics_fm_backend_local::SNIFF_LIMIT - 1];
        split_text.extend_from_slice("é".as_bytes());
        const SVG_NS: &str = concat!("http:", "//www.w3.org/2000/svg");
        let cases = [
            ("notes.txt", b"plain text\nwith lines\n".to_vec(), "text/plain"),
            ("empty.bin", Vec::new(), "application/octet-stream"),
            ("binary.bin", b"header\0tail".to_vec(), "application/octet-stream"),
            ("invalid.txt", vec![0xff, 0xfe, b'a'], "application/octet-stream"),
            ("bounded.txt", trailing_binary, "text/plain"),
            ("split.txt", split_text, "text/plain"),
            (
                "icon.svg",
                format!(
                    "<?xml version=\"1.0\"?>\n<!-- icon -->\n<svg xmlns=\"{SVG_NS}\"><rect/></svg>"
                )
                .into_bytes(),
                "image/svg+xml",
            ),
            (
                "prefixed.svg",
                format!("<svg:svg xmlns:svg=\"{SVG_NS}\"/>").into_bytes(),
                "image/svg+xml",
            ),
            ("bom.svg", b"\xef\xbb\xbf<svg/>".to_vec(), "image/svg+xml"),
            ("incomplete.svg", b"<!-- <svg/>".to_vec(), "text/plain"),
            ("doctype.svg", b"<!DOCTYPE svg><svg/>".to_vec(), "text/plain"),
            ("nested.svg", b"<a:b:svg/>".to_vec(), "text/plain"),
            ("markup.svg", b"note <svg/>".to_vec(), "text/plain"),
            ("embedded.svg", b"<html><body><svg></svg></body></html>".to_vec(), "text/plain"),
            ("xml.txt", b"<?xml version=\"1.0\"?><root/>".to_vec(), "text/plain"),
            ("image.bmp", bmp([1, 2, 3]), "image/bmp"),
        ];
        for (name, content, expected) in cases {
            let path = temp.path().join(name);
            std::fs::write(&path, content)?;
            let file = File::open(&path)?;
            assert_eq!(source_mime(&file), expected, "bounded sniff for {name}");
        }
        Ok(())
    }

    #[test]
    fn real_helper_rejects_active_content_archives_and_oversized_headers()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let helper = helper_path().map_err(io::Error::other)?;
        let stats = RuntimeStats::default();
        let roots = (temp.path().join("shared"), temp.path().join("private"));
        for (name, content, expected_mime) in [
            ("external.svg", include_str!("../tests/fixtures/external.svg"), Some("image/svg+xml")),
            ("document.docm", "PK\x03\x04word/vbaProject.bin", None),
            ("launch.desktop", "[Desktop Entry]\nType=Application\nExec=false", Some("text/plain")),
            ("archive.zip", "PK\x03\x04", None),
        ] {
            let path = temp.path().join(name);
            std::fs::write(&path, content)?;
            if name == "archive.zip" {
                File::options().write(true).open(&path)?.set_len(1 << 30)?;
            }
            if let Some(expected) = expected_mime {
                let file = File::open(&path)?;
                assert_eq!(
                    source_mime(&file),
                    expected,
                    "{name} must be sniffed from its bounded bytes before the helper refuses it"
                );
            }
            assert_eq!(
                request(&path, &roots, &helper, &stats).err().map(|e| e.to_string()).as_deref(),
                Some("unsupported"),
                "{name}"
            );
        }
        let path = temp.path().join("huge.bmp");
        let mut bytes = bmp([1, 2, 3]);
        for offset in [18, 22] {
            bytes[offset..offset + 4].copy_from_slice(&100_000_u32.to_le_bytes());
        }
        std::fs::write(&path, bytes)?;
        assert_eq!(
            request(&path, &roots, &helper, &stats).err().map(|e| e.to_string()).as_deref(),
            Some("image_too_large")
        );
        Ok(())
    }
    #[test]
    fn timeout_records_failure() -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir()?;
        let roots = (temp.path().join("shared"), temp.path().join("private"));
        let path = temp.path().join("slow.bmp");
        std::fs::write(&path, bmp([10, 20, 30]))?;
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        let file = File::open(&path)?;
        let helper = temp.path().join("wait-helper");
        rustix::fs::mkfifoat(rustix::fs::CWD, temp.path().join("gate"), rustix::fs::Mode::RUSR)?;
        std::fs::write(&helper, b"#!/bin/sh\nexec /bin/cat \"$(dirname \"$0\")/gate\"\n")?;
        std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755))?;
        let stats = RuntimeStats::default();
        let result = prepare_at(
            &file,
            &uri,
            &file.metadata()?,
            &CancellationToken::new(),
            Instant::now() + super::super::PreviewMode::Thumbnail.budget(),
            (&helper, false),
            CacheContext { cache_only: false, roots: Some(&roots), stats: &stats, config: None },
        );
        assert_eq!(result.err(), Some("timeout"));
        assert_eq!(stats.helper_launches.load(Ordering::Relaxed), 1);
        let fail = ThumbnailCache::new(&roots.0).own_fail_path(uri.as_str());
        let bytes = std::fs::read(fail)?;
        assert_eq!(
            hics_fm_backend_local::parse_metadata(&bytes).map(|m| m.uri),
            Some(uri.as_str().to_owned())
        );
        Ok(())
    }
    #[test]
    fn helper_crash_records_shared_fail_file() -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir()?;
        let roots = (temp.path().join("shared"), temp.path().join("private"));
        let path = temp.path().join("crash.bmp");
        let data = bmp([0, 40, 80]);
        std::fs::write(&path, &data)?;
        let helper = temp.path().join("crash-helper");
        std::fs::write(&helper, b"#!/bin/sh\nexit 7\n")?;
        std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755))?;
        let stats = RuntimeStats::default();
        assert!(
            request(&path, &roots, &helper, &stats).is_err(),
            "crashed helper must surface an error"
        );
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        let fail = ThumbnailCache::new(&roots.0).own_fail_path(uri.as_str());
        let bytes = std::fs::read(&fail)?;
        assert_eq!(
            hics_fm_backend_local::parse_metadata(&bytes).and_then(|meta| meta.size),
            Some(data.len() as u64),
            "crashed helper must write a TMS fail file with the source size"
        );
        Ok(())
    }

    #[test]
    fn inaccessible_cache_still_returns_memory_thumbnail() -> Result<(), Box<dyn std::error::Error>>
    {
        let temp = tempfile::tempdir()?;
        let roots = (temp.path().join("shared"), temp.path().join("private"));
        for root in [&roots.0, &roots.1] {
            std::fs::write(root, b"foreign")?;
        }
        let path = temp.path().join("sample.bmp");
        std::fs::write(&path, bmp([0, 40, 80]))?;
        let helper = helper_path().map_err(io::Error::other)?;
        let stats = RuntimeStats::default();
        let _image = request(&path, &roots, &helper, &stats)?;
        assert_eq!(stats.source_generations.load(Ordering::Relaxed), 1);
        for root in [&roots.0, &roots.1] {
            assert_eq!(std::fs::read(root)?, b"foreign");
        }
        Ok(())
    }
    #[test]
    fn default_unit_requests_cannot_open_user_cache() {
        assert!(ROOTS.is_none(), "unit request acquired production cache roots");
    }
    #[test]
    fn disk_hit_redecodes_cached_raster_and_edits_replacements_and_hostile_idat_miss()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let roots = (temp.path().join("shared"), temp.path().join("private"));
        let path = temp.path().join("Screenshot raw-\u{0444}.bmp");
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
            matches!(&first, Prepared::Image(source) if source.starts_with("data:image/png;base64,")),
            "thumbnail result is not a PNG data URI"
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
        let shared_path = ThumbnailCache::new(&roots.0).path_for(SizeClass::Large, uri.as_str());
        let shared_bytes = std::fs::read(&shared_path)?;
        assert_eq!(
            shared_bytes.get(..8),
            Some(b"\x89PNG\r\n\x1a\n".as_slice()),
            "shared TMS thumbnail must stay PNG"
        );
        let cache_path = private
            .l2_path_for(SizeClass::Large, uri.as_str(), "webp")
            .ok_or("missing L2 WebP path")?;
        let mut hostile = std::fs::read(&cache_path)?;
        assert!(
            ThumbnailCache::l2_container_matches("webp", &hostile),
            "private L2 entry is not a WebP container"
        );
        let last = hostile.len().checked_sub(1).ok_or("empty L2 fixture")?;
        hostile[last] ^= 0xff;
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
        std::fs::write(&unsupported, b"[Desktop Entry]\nType=Application\n")?;
        let text_uri = Uri::from_absolute_bytes(unsupported.as_os_str().as_bytes())?;
        let failure_start = stats.source_generations.load(Ordering::Relaxed);
        assert!(
            request(&unsupported, &roots, &helper, &stats).is_err(),
            "unsupported source unexpectedly decoded"
        );
        let text_fail = ThumbnailCache::new(&roots.0).own_fail_path(text_uri.as_str());
        let text_meta = hics_fm_backend_local::parse_metadata(&std::fs::read(text_fail)?)
            .ok_or("text failure metadata missing")?;
        assert_eq!(
            text_meta.mime_type, "text/plain",
            "plain text must be classified as text/plain before the helper refuses a thumbnail"
        );
        assert!(
            request(&unsupported, &roots, &helper, &stats).is_err(),
            "negative cache hit returned an image"
        );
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
    fn text_and_svg_sources_publish_lossless_webp_and_png_tms()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let roots = (temp.path().join("shared"), temp.path().join("private"));
        let helper = helper_path().map_err(io::Error::other)?;
        let stats = RuntimeStats::default();
        const SVG_NS: &str = concat!("http:", "//www.w3.org/2000/svg");
        let svg = format!(
            r##"<svg xmlns="{SVG_NS}" width="64" height="32"><rect width="64" height="32" fill="#336699"/></svg>"##
        );
        for (name, data) in
            [("notes.txt", b"hello text\nsecond line\n".to_vec()), ("icon.svg", svg.into_bytes())]
        {
            let path = temp.path().join(name);
            std::fs::write(&path, &data)?;
            assert!(
                matches!(request(&path, &roots, &helper, &stats)?, Prepared::Image(_)),
                "no image for {name}"
            );
            let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
            let private = ThumbnailCache::new(&roots.1);
            let webp =
                private.l2_path_for(SizeClass::Large, uri.as_str(), "webp").ok_or("webp path")?;
            let bytes = std::fs::read(&webp)?;
            assert!(ThumbnailCache::l2_container_matches("webp", &bytes), "not WebP for {name}");
            assert!(
                bytes.windows(4).any(|window| window == b"VP8L"),
                "lossless VP8L expected for {name}"
            );
            let tms = std::fs::read(
                ThumbnailCache::new(&roots.0).path_for(SizeClass::Large, uri.as_str()),
            )?;
            assert!(tms.starts_with(b"\x89PNG\r\n\x1a\n"), "shared TMS must remain PNG for {name}");
        }
        Ok(())
    }

    #[test]
    fn actual_decoder_classes_and_live_policy() -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let roots = (temp.path().join("shared"), temp.path().join("private"));
        let helper = helper_path().map_err(io::Error::other)?;
        let stats = RuntimeStats::default();
        let cache = ThumbnailCache::new(&roots.0);
        for (name, edge, height, all, normal) in [
            ("малый", 64, 64, false, true),
            ("mid", 192, 192, false, true),
            ("wide", 256, 128, false, false),
            ("wide-all", 256, 128, true, true),
            ("boundary", 256, 256, false, false),
            ("large", 320, 320, false, false),
            ("both", 320, 320, true, true),
        ] {
            std::fs::write(
                roots.0.with_extension("toml"),
                format!("version=1\n\"org.hics.files.thumbs.write_all_classes\"={all}\n"),
            )?;
            let path = temp.path().join(format!("{name} #.bmp"));
            std::fs::write(&path, bitmap(edge, height))?;
            let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
            request(&path, &roots, &helper, &stats)?;
            for (class, limit) in [(SizeClass::Large, 256), (SizeClass::Normal, 128)] {
                let dest = cache.path_for(class, uri.as_str());
                if class == SizeClass::Normal && !normal {
                    hics_fm_test_fs::assert_absent!(dest);
                    continue;
                }
                let expected = edge.min(limit);
                let bytes = std::fs::read(dest)?;
                assert_eq!(dimensions(&bytes), Some((expected, expected * height / edge)));
                assert_eq!(
                    hics_fm_backend_local::parse_metadata(&bytes).ok_or("missing metadata")?.uri,
                    uri.as_str()
                );
            }
        }
        assert_eq!(stats.helper_launches.load(Ordering::Relaxed), 7);
        assert!(split_normal(b"N:123\nx").is_err(), "truncated N:123 reply accepted");
        Ok(())
    }

    #[test]
    fn foreign_failure_blocks_generation_and_live_ttl_retries()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let roots = (temp.path().join("shared"), temp.path().join("private"));
        let cache = ThumbnailCache::new(&roots.0);
        let helper = helper_path().map_err(io::Error::other)?;
        let stats = RuntimeStats::default();
        let path = temp.path().join("fail.bmp");
        let mut corrupt = bmp([1, 2, 3]);
        corrupt.truncate(54);
        std::fs::write(&path, corrupt)?;
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        let info = path.metadata()?;
        let facts = ThumbnailMeta {
            uri: uri.as_str().to_owned(),
            mtime: info.mtime(),
            size: Some(info.len()),
            mime_type: "image/bmp".into(),
        };
        let own = cache.record_failure(uri.as_str(), &facts, &unix_seconds)?;
        let foreign = cache.fail_root().join("other");
        std::fs::rename(own.parent().ok_or("fail parent")?, &foreign)?;
        let held = ThumbnailCache::new(&roots.1).private_session(256, DISK_BYTES)?;
        assert!(held.is_some(), "cache admission failed to retain session");
        assert!(
            request(&path, &roots, &helper, &stats).is_err(),
            "foreign failure record should prevent generation for {path:?}"
        );
        assert_eq!(stats.source_generations.load(Ordering::Relaxed), 0);
        drop(held);
        std::fs::remove_file(foreign.join(own.file_name().ok_or("fail name")?))?;
        for _ in 0..2 {
            assert!(
                request(&path, &roots, &helper, &stats).is_err(),
                "failure retry unexpectedly returned an image"
            );
        }
        assert_eq!(stats.source_generations.load(Ordering::Relaxed), 1);
        std::fs::write(
            roots.0.with_extension("toml"),
            "version=1\n\"org.hics.files.thumbs.fail_ttl_days\"=0\n",
        )?;
        assert!(
            request(&path, &roots, &helper, &stats).is_err(),
            "expired failure unexpectedly returned an image"
        );
        assert_eq!(stats.source_generations.load(Ordering::Relaxed), 2);
        cache.record_failure(uri.as_str(), &facts, &unix_seconds)?;
        std::fs::write(&path, bitmap(64, 64))?;
        request(&path, &roots, &helper, &stats)?;
        hics_fm_test_fs::assert_absent!(own);
        hics_fm_test_fs::assert_absent!(ThumbnailCache::new(&roots.1).own_fail_path(uri.as_str()));
        Ok(())
    }

    #[test]
    fn dimension_header_is_bounded() -> Result<(), Box<dyn std::error::Error>> {
        assert!(source_reply(b"D:0:1\nP\n").is_err(), "zero source width accepted");
        assert!(
            source_reply(b"D:9999999:9999999\nP\n").is_err(),
            "oversized source dimensions accepted"
        );
        assert_eq!(source_reply(b"D:4:2\nP\n")?, ((4, 2), b"P\n".as_slice()));
        Ok(())
    }
}
