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
use reply::{dimensions, fits_source, source_reply, split_normal};
use std::os::unix::fs::MetadataExt;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use sys::sealed_input;

const DISK_BYTES: u64 = 64 * 1024 * 1024;
const DISK_ENTRIES: usize = 256;

#[path = "thumbnail_encoder.rs"]
mod encoder;
static ROOTS: LazyLock<Option<(PathBuf, PathBuf)>> = LazyLock::new(|| {
    let base = crate::qt_profile::current()?.search.cache_root();
    Some((base.join("thumbnails"), base.join("hics-fm/thumbs")))
});
static STATS: LazyLock<RuntimeStats> = LazyLock::new(RuntimeStats::default);
#[derive(Default)]
struct RuntimeStats {
    helper_launches: AtomicU64,
    cache_hits: AtomicU64,
    cache_decodes: AtomicU64,
    source_generations: AtomicU64,
}
struct CacheContext<'a> {
    mode: PreviewMode,
    roots: Option<&'a (PathBuf, PathBuf)>,
    stats: &'a RuntimeStats,
    config: Option<&'a Path>,
}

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
#[path = "thumbnail_reply.rs"]
mod reply;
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
    mode: PreviewMode,
) -> Result<PreparedReply, &'static str> {
    prepare_at(
        file,
        uri,
        before,
        cancel,
        deadline,
        decoder,
        CacheContext {
            mode,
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

/// Recognize an XML document whose document element is SVG. The input is the
/// already bounded prefix; a root outside the window is not guessed.
/// A cache hint, never permission to render. Do not feed even a prefix to
/// a general XML parser in the application. Skip complete processing instructions
/// and comments, then match the root tag only. DTDs and incomplete prefixes
/// remain generic text. Actual SVG parsing belongs to the sandbox.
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
    let CacheContext { roots, stats, config, mode } = context;
    let cache_only = mode == PreviewMode::CacheOnly;
    let refresh = mode == PreviewMode::RefreshThumbnail;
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
        let guard = super::worker::acquire_slot(&LOCAL_CACHE, cancel, deadline).ok()?;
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
                if dimensions(png).is_some_and(|(w, h)| w.max(h) <= 256)
                    && expected.is_none_or(|dims| fits_source(png, dims))
                {
                    let prepared = parse_reply(payload.to_vec())?;
                    check_current(file, uri, before, cancel, deadline)?;
                    if let Some(size) = expected.filter(|_| {
                        matches!(meta.mime_type.as_str(), "image/jpeg" | "image/png" | "image/bmp")
                    }) {
                        super::inspector::remember(fingerprint(before), size);
                    }
                    stats.cache_hits.fetch_add(1, Ordering::Relaxed);
                    return Ok(Some(PreparedReply {
                        prepared: Ok(prepared),
                        isolation: isolation.to_owned(),
                    }));
                }
            }
        }
        // Corrupt cache data never falls through to QML's decoder.
        check_current(file, uri, before, cancel, deadline)?;
        Ok(None)
    };
    // Invalidate positive hits for this request only. Keep both negative
    // policies below and replace private data only after a validated decode.
    let (local, legacy_hit, local_bad) = if refresh {
        (None, false, false)
    } else if let Some((guard, session)) = admit() {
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
    if !refresh && !local_some {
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
    if normal.is_some_and(|small| !reply::valid_normal(small, source)) {
        return Err("invalid_reply");
    }
    // Validate before clearing negative entries or writing to either cache.
    let prepared = parse_reply(payload.to_vec())?;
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
    Ok(PreparedReply { prepared: Ok(prepared), isolation: isolation.to_owned() })
}
fn unix_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|value| i64::try_from(value.as_secs()).ok())
        .unwrap_or(0)
}

#[cfg(test)]
#[path = "thumbnail_runtime_tests.rs"]
mod tests;
