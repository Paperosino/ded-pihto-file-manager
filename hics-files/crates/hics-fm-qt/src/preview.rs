//! Bounded quick-preview preparation; untrusted decoding runs in a separate helper.
#[cxx_qt::bridge(namespace = "hics")]
mod qobject {
    #[namespace = ""]
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }
    unsafe extern "C++" {
        include!("preview_texture.h");
        fn publish_preview(source: &QString) -> u64;
        fn release_preview(id: u64);
    }
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(bool, batch_images, cxx_name = "batchImages")]
        #[qproperty(bool, busy)]
        #[qproperty(QString, kind)]
        #[qproperty(QString, text)]
        #[qproperty(QString, image_source, cxx_name = "imageSource")]
        #[qproperty(QString, media_source, cxx_name = "mediaSource")]
        #[qproperty(QString, error_code, cxx_name = "errorCode")]
        #[qproperty(bool, truncated)]
        #[qproperty(QString, requested_uri, cxx_name = "requestedUri")]
        #[qproperty(QString, isolation)]
        type PreviewModel = super::PreviewModelRust;
        #[qinvokable]
        fn inspect(self: Pin<&mut PreviewModel>, uri: &QString);
        #[qinvokable]
        #[cxx_name = "inspectPlayback"]
        fn inspect_playback(self: Pin<&mut PreviewModel>, uri: &QString);
        #[qinvokable]
        #[cxx_name = "inspectThumbnail"]
        fn inspect_thumbnail(self: Pin<&mut PreviewModel>, uri: &QString);
        #[qinvokable]
        #[cxx_name = "inspectFacts"]
        fn inspect_facts(self: Pin<&mut PreviewModel>, uri: &QString);
        #[qinvokable]
        #[cxx_name = "prefetchThumbnail"]
        fn prefetch_thumbnail(self: Pin<&mut PreviewModel>, uri: &QString);
        #[qinvokable]
        #[cxx_name = "inspectCached"]
        fn inspect_cached(self: Pin<&mut PreviewModel>, uri: &QString);
        #[qinvokable]
        fn cancel(self: Pin<&mut PreviewModel>);
        #[qsignal]
        #[cxx_name = "imageStaged"]
        fn image_staged(self: Pin<&mut PreviewModel>);
        #[qinvokable]
        #[cxx_name = "hasStagedImage"]
        fn has_staged_image(self: &PreviewModel) -> bool;
        #[qinvokable]
        #[cxx_name = "publishStagedImage"]
        fn publish_staged_image(self: Pin<&mut PreviewModel>);
        #[qinvokable]
        #[cxx_name = "mediaFailed"]
        fn media_failed(self: Pin<&mut PreviewModel>, source: &QString);
    }
    impl cxx_qt::Threading for PreviewModel {}
}
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hics_fm_core::Uri;
#[path = "thumbnail_schedule.rs"]
mod schedule;
#[path = "thumbnail_jobs.rs"]
mod thumbnail_jobs;
#[path = "thumbnail_runtime.rs"]
mod thumbnail_runtime;
pub(crate) async fn drained(timeout: Duration) -> bool {
    schedule::drained(timeout).await
}
pub(crate) fn set_thumbnail_paused(paused: bool) {
    schedule::set_paused(paused);
}
use std::{
    fs::{File, OpenOptions},
    io::{self, Read},
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    pin::Pin,
    process::{Child, Command, Stdio},
    sync::LazyLock,
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;
#[path = "preview_inspector.rs"]
mod inspector;
#[path = "preview_transport.rs"]
mod transport;
const MAX_TEXT: usize = 64 * 1024;
const MAX_OUTPUT: usize = 32 * 1024 * 1024;
const MAX_THUMB_OUTPUT: usize = 512 * 1024;
const MEDIA_HEADER: usize = 64;
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
impl PreviewMode {
    fn budget(self) -> Duration {
        match self {
            Self::Facts | Self::Full | Self::Playback => Duration::from_secs(2),
            Self::CacheOnly => Duration::from_secs(10),
            Self::Thumbnail | Self::Prefetch => Duration::from_secs(5),
        }
    }
}

struct TextureTicket(u64);
impl Drop for TextureTicket {
    fn drop(&mut self) {
        qobject::release_preview(self.0);
    }
}

#[derive(Default)]
pub struct PreviewModelRust {
    batch_images: bool,
    staged_image: Option<QString>,
    texture: Option<TextureTicket>,
    lease: Option<schedule::Lease>,
    busy: bool,
    kind: QString,
    text: QString,
    image_source: QString,
    media_source: QString,
    error_code: QString,
    truncated: bool,
    requested_uri: QString,
    isolation: QString,
    generation: u64,
    cancellation: CancellationToken,
}
impl Drop for PreviewModelRust {
    fn drop(&mut self) {
        self.cancellation.cancel();
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum PreviewMode {
    Facts,
    Full,
    Playback,
    Thumbnail,
    Prefetch,
    CacheOnly,
}

impl qobject::PreviewModel {
    pub fn has_staged_image(&self) -> bool {
        self.rust().staged_image.is_some()
    }

    pub fn publish_staged_image(mut self: Pin<&mut Self>) {
        let staged = self.as_mut().rust_mut().staged_image.take();
        if let Some(source) = staged {
            self.as_mut().set_image_source(source);
            self.set_kind(QString::from("image"));
        }
    }

    fn deliver_image(mut self: Pin<&mut Self>, source: QString) {
        self.as_mut().rust_mut().staged_image = Some(source);
        if *self.batch_images() {
            self.image_staged();
        } else {
            self.publish_staged_image();
        }
    }

    pub fn cancel(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().staged_image = None;
        self.rust().cancellation.cancel();
        self.as_mut().rust_mut().lease = None;
        self.as_mut().set_busy(false);
        self.as_mut().set_text(QString::default());
        self.as_mut().set_image_source(QString::default());
        self.as_mut().set_media_source(QString::default());
        self.as_mut().rust_mut().texture = None;
        self.as_mut().set_kind(QString::default());
        self.as_mut().set_error_code(QString::default());
        self.as_mut().set_isolation(QString::default());
        self.as_mut().set_truncated(false);
    }
    pub fn media_failed(mut self: Pin<&mut Self>, source: &QString) {
        let kind = self.rust().kind.to_string();
        let current = self.rust().media_source.to_string();
        let source = source.to_string();
        if !media_failure_applies(&kind, &current, &source) {
            return;
        }
        self.as_mut().set_busy(false);
        self.as_mut().set_media_source(QString::default());
        self.as_mut().set_kind(QString::from("error"));
        self.as_mut().set_error_code(QString::from("invalid_media"));
        self.as_mut().set_truncated(false);
    }
    pub fn inspect(self: Pin<&mut Self>, uri: &QString) {
        self.inspect_mode(uri, PreviewMode::Full);
    }
    pub fn inspect_playback(self: Pin<&mut Self>, uri: &QString) {
        self.inspect_mode(uri, PreviewMode::Playback);
    }
    pub fn inspect_facts(self: Pin<&mut Self>, uri: &QString) {
        self.inspect_mode(uri, PreviewMode::Facts);
    }
    pub fn inspect_thumbnail(self: Pin<&mut Self>, uri: &QString) {
        self.inspect_mode(uri, PreviewMode::Thumbnail);
    }
    pub fn prefetch_thumbnail(self: Pin<&mut Self>, uri: &QString) {
        self.inspect_mode(uri, PreviewMode::Prefetch);
    }
    pub fn inspect_cached(self: Pin<&mut Self>, uri: &QString) {
        self.inspect_mode(uri, PreviewMode::CacheOnly);
    }
    fn inspect_mode(mut self: Pin<&mut Self>, uri: &QString, mode: PreviewMode) {
        self.as_mut().cancel();
        // cancel() already cleared the old payload before publishing this URI.
        self.as_mut().set_requested_uri(uri.clone());
        let parsed = match Uri::parse(&uri.to_string()) {
            Ok(uri) => uri,
            Err(_) => {
                self.set_error_code(QString::from("invalid_uri"));
                return;
            },
        };
        if crate::model::local_uri_bytes(&parsed).is_err() {
            self.set_error_code(QString::from("invalid_uri"));
            return;
        }
        let Some(generation) = self.rust().generation.checked_add(1) else {
            self.set_error_code(QString::from("generation_exhausted"));
            return;
        };
        let Some(runtime) = crate::runtime_handle() else {
            self.set_error_code(QString::from("runtime_unavailable"));
            return;
        };
        let cancellation = CancellationToken::new();
        self.as_mut().rust_mut().generation = generation;
        self.as_mut().rust_mut().cancellation = cancellation.clone();
        self.as_mut().set_busy(true);
        let qt = self.qt_thread();
        let budget = if matches!(mode, PreviewMode::Prefetch | PreviewMode::Thumbnail) {
            match parsed
                .as_str()
                .rsplit('.')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str()
            {
                "nef" | "dng" | "cr2" | "arw" => Duration::from_secs(8),
                "mp4" | "mov" | "mkv" | "avi" | "webm" => Duration::from_secs(6),
                "mp3" | "ogg" | "flac" | "wav" => Duration::from_secs(4),
                _ => mode.budget(),
            }
        } else {
            mode.budget()
        };
        let start = schedule::boot();
        let deadline = Instant::now() + budget;
        runtime.spawn(async move {
            let job = async {
                if mode==PreviewMode::Facts {return inspector::query(parsed,cancellation.clone()).await.map(|reply|(reply,None));}
                let lease = schedule::policy(!matches!(mode, PreviewMode::Full | PreviewMode::Playback)).await?;
                if schedule::expired(start,schedule::boot(),budget) { return Err("expired") }
                let reply = if mode == PreviewMode::Playback {
                    playback_preview(parsed, &cancellation, deadline).await
                } else if mode == PreviewMode::Full {
                    full_preview(parsed, &cancellation, deadline).await
                } else {
                    thumbnail_jobs::request(parsed, &cancellation, deadline, mode).await
                }?;
                Ok((reply,lease))
            };
            let result = tokio::select! {
                _ = cancellation.cancelled() => return,
                outcome = tokio::time::timeout_at(deadline.into(), job) => outcome.unwrap_or(Err("timeout")),
            };
            // Decode only the normalized sandbox output, outside the GUI thread.
            // Dropping an obsolete callback also drops its unpublished ticket.
            let mut result = result;
            let mut ticket = None;
            if mode != PreviewMode::Prefetch {
                if let Ok((reply, _)) = &mut result {
                    if let Ok(Prepared::Image(data) | Prepared::EnlargedThumbnail(data)) = &mut reply.prepared {
                        let encoded = std::mem::take(data);
                        let publish = tokio::task::spawn_blocking(move || {
                            let id = qobject::publish_preview(&QString::from(&encoded));
                            if id == 0 { None } else { Some(TextureTicket(id)) }
                        });
                        tokio::select! {
                            _ = cancellation.cancelled() => return,
                            outcome = tokio::time::timeout_at(deadline.into(), publish) => {
                                match outcome {
                                    Ok(Ok(Some(owner))) => {
                                        *data = format!("image://hics/{}", owner.0);
                                        ticket = Some(owner);
                                    },
                                    Err(_) => reply.prepared = Err("timeout"),
                                    _ => reply.prepared = Err("decode_failed"),
                                }
                            }
                        }
                    }
                }
            }
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if !accept_reply(generation, model.rust().generation, &cancellation) {
                    return;
                }
                model.as_mut().set_busy(false);
                if mode==PreviewMode::Prefetch {return;}
                if schedule::expired(start,schedule::boot(),budget) {
                    model.as_mut().set_error_code(QString::from("timeout"));
                    model.as_mut().set_kind(QString::from("error"));
                    return;
                }
                let result = result.and_then(|(reply,lease)| {
                    model.as_mut().rust_mut().texture = ticket;
                    model.as_mut().rust_mut().lease = lease;
                    model.as_mut().set_isolation(QString::from(&reply.isolation));
                    reply.prepared
                });
                match result {
                    Ok(Prepared::EnlargedThumbnail(data)) => {
                        model.as_mut().set_truncated(true);
                        model.as_mut().deliver_image(QString::from(&data));
                    },
                    Ok(Prepared::Image(data)) => {
                        model.as_mut().deliver_image(QString::from(&data));
                    },
                    Ok(Prepared::Text { text, truncated }) => {
                        model.as_mut().set_text(QString::from(&text));
                        model.as_mut().set_truncated(truncated);
                        model.as_mut().set_kind(QString::from("text"));
                    },
                    Ok(Prepared::Media { kind, source }) => {
                        model.as_mut().set_kind(QString::from(kind));
                        model.as_mut().set_media_source(QString::from(&source));
                    },
                    Err(code) => {
                        model.as_mut().set_kind(QString::from(
                            if code == "unsupported" || code == "encoding_unsupported" {
                                "unsupported"
                            } else {
                                "error"
                            },
                        ));
                        model.as_mut().set_error_code(QString::from(code));
                    },
                }
            }));
        });
    }
}
async fn full_preview(
    parsed: Uri,
    cancellation: &CancellationToken,
    deadline: Instant,
) -> Result<PreparedReply, &'static str> {
    let permit =
        schedule::acquire(schedule::Priority::Visible, true, cancellation, deadline).await?;
    let worker_cancel = cancellation.clone();
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        prepare(&parsed, &worker_cancel, deadline, PreviewMode::Full)
    })
    .await
    .unwrap_or(Err("worker_failed"))
}
async fn playback_preview(
    parsed: Uri,
    cancellation: &CancellationToken,
    deadline: Instant,
) -> Result<PreparedReply, &'static str> {
    let permit =
        schedule::acquire(schedule::Priority::Visible, true, cancellation, deadline).await?;
    let worker_cancel = cancellation.clone();
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        prepare(&parsed, &worker_cancel, deadline, PreviewMode::Playback)
    })
    .await
    .unwrap_or(Err("worker_failed"))
}

fn accept_reply(reply: u64, current: u64, cancellation: &CancellationToken) -> bool {
    reply == current && !cancellation.is_cancelled()
}
#[derive(Debug, PartialEq, Eq, Clone)]
enum Prepared {
    Image(String),
    EnlargedThumbnail(String),
    Text { text: String, truncated: bool },
    Media { kind: &'static str, source: String },
}
type Fingerprint = (u64, u64, u64, i64, i64, i64, i64);
fn fingerprint(metadata: &std::fs::Metadata) -> Fingerprint {
    (
        metadata.dev(),
        metadata.ino(),
        metadata.len(),
        metadata.mtime(),
        metadata.mtime_nsec(),
        metadata.ctime(),
        metadata.ctime_nsec(),
    )
}
/// Probe the installed decoder on empty input. Never retry a failed sandbox.
#[must_use]
pub fn preview_isolation() -> String {
    let probe = || {
        let cancel = CancellationToken::new();
        let deadline = Instant::now() + Duration::from_secs(2);
        let sandbox = bwrap_available(&cancel, deadline)?;
        let input = File::open("/dev/null").map_err(|_| "input")?;
        let bytes = run_helper_observed(
            &input,
            &helper_path()?,
            &cancel,
            deadline,
            sandbox,
            &["--self-test-isolation"],
            |_| {},
        )?;
        isolation_header(&bytes).map(|(level, _)| level.to_owned())
    };
    probe().unwrap_or_else(|_| "none".into())
}

fn helper_path() -> Result<PathBuf, &'static str> {
    let executable = std::env::current_exe().map_err(|_| "helper_unavailable")?;
    if let Some(directory) = executable.parent() {
        let sibling = directory.join("hics-fm-preview");
        if sibling.is_file() {
            return Ok(sibling);
        }
    }
    if let Some(path) = std::env::var_os("HICS_FM_PREVIEW_HELPER") {
        let path = PathBuf::from(path);
        if path.is_absolute() && path.is_file() {
            return Ok(path);
        }
        return Err("helper_unavailable");
    }
    if cfg!(debug_assertions) {
        if let Some(path) = option_env!("HICS_FM_PREVIEW_HELPER_DEV") {
            let path = PathBuf::from(path);
            if path.is_absolute() && path.is_file() {
                return Ok(path);
            }
        }
    }
    Err("helper_unavailable")
}
#[derive(Clone)]
struct PreparedReply {
    prepared: Result<Prepared, &'static str>,
    isolation: String,
}
fn prepare(
    uri: &Uri,
    cancellation: &CancellationToken,
    deadline: Instant,
    mode: PreviewMode,
) -> Result<PreparedReply, &'static str> {
    if cancellation.is_cancelled() {
        return Err("cancelled");
    }
    let thumbnail = !matches!(mode, PreviewMode::Full | PreviewMode::Playback);
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(std::ffi::OsStr::from_bytes(uri.local_bytes()))
        .map_err(|_| {
            if matches!(mode, PreviewMode::Thumbnail | PreviewMode::Prefetch) {
                thumbnail_runtime::record_unreadable(uri);
            }
            "read_failed"
        })?;
    let before = file.metadata().map_err(|_| "read_failed")?;
    if !before.is_file() {
        return Err("not_regular");
    }
    if thumbnail && before.len() == 0 {
        return Err("unsupported");
    }
    if mode == PreviewMode::Playback {
        if let Some(media) = media_preview(&file, uri, &before, cancellation, deadline)? {
            return Ok(PreparedReply { prepared: Ok(media), isolation: "mediaplayer".to_owned() });
        }
    }
    let helper = helper_path()?;
    let sandbox = bwrap_available(cancellation, deadline)?;
    // Untrusted content is decoded only inside the bwrap sandbox; if bwrap or
    // user namespaces are unavailable, refuse instead of running a direct helper.
    if !sandbox {
        return Err("sandbox_unavailable");
    }
    if thumbnail {
        return thumbnail_runtime::prepare(
            &file,
            uri,
            &before,
            cancellation,
            deadline,
            (&helper, sandbox),
            mode == PreviewMode::CacheOnly,
        );
    }
    let limit =
        crate::preferences::preview_max_pixels(crate::preferences::config_path().as_deref())
            .to_string();
    let arguments: &[&str] = &["--preview-max-pixels", &limit];
    let bytes =
        run_helper_observed(&file, &helper, cancellation, deadline, sandbox, arguments, |_| {})?;
    let after = file.metadata().map_err(|_| "read_failed")?;
    if fingerprint(&before) != fingerprint(&after) {
        return Err("source_changed");
    }
    let (level, payload) = isolation_header(&bytes)?;
    if matches!(payload, b"E:image_too_large\n" | b"E:image_input_too_large\n") {
        // Only a validated existing thumbnail may be decoded. Never re-submit
        // an oversized source for thumbnail generation.
        match thumbnail_runtime::prepare(
            &file,
            uri,
            &before,
            cancellation,
            deadline,
            (&helper, sandbox),
            true,
        ) {
            Ok(PreparedReply { prepared: Ok(Prepared::Image(image)), isolation }) => {
                return Ok(PreparedReply {
                    prepared: Ok(Prepared::EnlargedThumbnail(image)),
                    isolation,
                });
            },
            Err(code @ ("cancelled" | "source_changed" | "timeout")) => return Err(code),
            _ => return Err("image_too_large"),
        }
    }
    Ok(PreparedReply { prepared: parse_reply(payload.to_vec()), isolation: level.to_owned() })
}
fn media_failure_applies(kind: &str, current: &str, source: &str) -> bool {
    !current.is_empty() && current == source && matches!(kind, "audio" | "video")
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum MediaKind {
    Audio,
    Video,
}
impl MediaKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Audio => "audio",
            Self::Video => "video",
        }
    }
}
/// Playback path: classify local audio/video from one bounded header read so the QML
/// MediaPlayer streams the source instead of the parent loading the file.
fn media_preview(
    file: &File,
    uri: &Uri,
    before: &std::fs::Metadata,
    cancellation: &CancellationToken,
    deadline: Instant,
) -> Result<Option<Prepared>, &'static str> {
    if cancellation.is_cancelled() {
        return Err("cancelled");
    }
    if Instant::now() >= deadline {
        return Err("timeout");
    }
    let Some(kind) = media_kind_from_file(file, uri, before)? else {
        return Ok(None);
    };
    Ok(Some(Prepared::Media { kind: kind.as_str(), source: uri.as_str().to_owned() }))
}
fn media_extension(uri: &Uri) -> Option<String> {
    let path = uri.local_bytes();
    let name = path.rsplit(|byte| *byte == b'/').next()?;
    let dot = name.iter().rposition(|byte| *byte == b'.')?;
    let extension = name.get(dot + 1..)?;
    if extension.is_empty() || extension.len() > 8 {
        return None;
    }
    std::str::from_utf8(extension)
        .ok()
        .filter(|ext| ext.bytes().all(|byte| byte.is_ascii_alphanumeric()))
        .map(str::to_ascii_lowercase)
}
fn media_kind_from_file(
    file: &File,
    uri: &Uri,
    metadata: &std::fs::Metadata,
) -> Result<Option<MediaKind>, &'static str> {
    use std::os::unix::fs::FileExt;
    let mut header = [0_u8; MEDIA_HEADER];
    let count = file.read_at(&mut header, 0).map_err(|_| "read_failed")?;
    let extension = media_extension(uri);
    probe_media(header.get(..count).ok_or("read_failed")?, metadata.len(), extension.as_deref())
}
/// Image, PDF and RAW inputs return None and keep the sandboxed helper paths.
fn probe_media(
    header: &[u8],
    length: u64,
    extension: Option<&str>,
) -> Result<Option<MediaKind>, &'static str> {
    if header.len() < 4
        || header.starts_with(PNG)
        || header.starts_with(b"\xff\xd8\xff")
        || header.starts_with(b"GIF87a")
        || header.starts_with(b"GIF89a")
        || header.starts_with(b"BM")
        || header.starts_with(b"%PDF-")
        || header.starts_with(b"II*\0")
        || header.starts_with(b"MM\0*")
    {
        return Ok(None);
    }
    if header.len() >= 12 && header.starts_with(b"RIFF") {
        if header.get(8..12) == Some(b"WEBP".as_slice()) {
            return Ok(None);
        }
        if header.get(8..12) == Some(b"WAVE".as_slice()) {
            return Ok(Some(MediaKind::Audio));
        }
        if header.get(8..12) == Some(b"AVI ".as_slice()) {
            return Ok(Some(MediaKind::Video));
        }
    }
    if header.len() >= 12 && header.get(4..8) == Some(b"ftyp".as_slice()) {
        let declared =
            u32::from_be_bytes(header.first_chunk::<4>().copied().ok_or("invalid_media")?);
        let size = match declared {
            0 => length,
            1 => {
                let bytes = header.get(8..16).ok_or("invalid_media")?;
                let mut large = [0_u8; 8];
                large.copy_from_slice(bytes);
                u64::from_be_bytes(large)
            },
            value => {
                if value < 8 {
                    return Err("invalid_media");
                }
                u64::from(value)
            },
        };
        if size < 8 || size > length {
            return Err("invalid_media");
        }
        let brand = header.get(8..12);
        let audio_brand = brand.is_some_and(|value| {
            [
                b"M4A ".as_slice(),
                b"M4B ".as_slice(),
                b"M4P ".as_slice(),
                b"F4A ".as_slice(),
                b"F4B ".as_slice(),
            ]
            .contains(&value)
        });
        let audio_extension = matches!(extension, Some("m4a" | "m4b" | "m4p" | "aac" | "f4a"));
        return Ok(Some(if audio_brand || audio_extension {
            MediaKind::Audio
        } else {
            MediaKind::Video
        }));
    }
    if header.starts_with(b"\x1aE\xdf\xa3") {
        let audio_extension = matches!(extension, Some("mka" | "weba" | "opus"));
        return Ok(Some(if audio_extension { MediaKind::Audio } else { MediaKind::Video }));
    }
    if header.starts_with(b"OggS") {
        let video_extension = matches!(extension, Some("ogv"));
        return Ok(Some(if video_extension { MediaKind::Video } else { MediaKind::Audio }));
    }
    if header.starts_with(b"fLaC") || header.starts_with(b"ID3") {
        return Ok(Some(MediaKind::Audio));
    }
    if matches!(header,[0xff, second,..] if second & 0xe0 == 0xe0) {
        return Ok(Some(MediaKind::Audio));
    }
    Ok(None)
}
fn isolation_header(bytes: &[u8]) -> Result<(&str, &[u8]), &'static str> {
    let end = bytes.iter().position(|b| *b == b'\n').ok_or("invalid_reply")?;
    if end > 64 || !bytes.starts_with(b"S:") {
        return Err("invalid_reply");
    }
    let level = std::str::from_utf8(bytes.get(2..end).ok_or("invalid_reply")?)
        .map_err(|_| "invalid_reply")?;
    if !matches!(
        level,
        "none"
            | "bwrap"
            | "seccomp"
            | "landlock"
            | "bwrap+seccomp"
            | "bwrap+landlock"
            | "seccomp+landlock"
            | "bwrap+seccomp+landlock"
    ) {
        return Err("invalid_reply");
    }
    Ok((level, bytes.get(end + 1..).ok_or("invalid_reply")?))
}
fn bwrap_available(
    cancellation: &CancellationToken,
    deadline: Instant,
) -> Result<bool, &'static str> {
    if !Path::new("/usr/bin/bwrap").is_file() {
        return Ok(false);
    }
    // A trusted, data-free setup probe is the only fallback point. Once a decoder runs,
    // its failure NEVER causes an unsandboxed retry.
    let child = Command::new("/usr/bin/bwrap")
        .args([
            "--unshare-all",
            "--die-with-parent",
            "--new-session",
            "--ro-bind",
            "/usr",
            "/usr",
            "--ro-bind-try",
            "/lib",
            "/lib",
            "--ro-bind-try",
            "/lib64",
            "/lib64",
            "--proc",
            "/proc",
            "--dev",
            "/dev",
            "--",
            "/usr/bin/true",
        ])
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(|_| "helper_unavailable")?;
    let mut guard = ChildGuard { child, reaped: false };
    loop {
        if cancellation.is_cancelled() {
            return Err("cancelled");
        }
        if Instant::now() >= deadline {
            return Err("timeout");
        }
        if let Some(status) = guard.child.try_wait().map_err(|_| "helper_failed")? {
            guard.reaped = true;
            if status.success() {
                return Ok(true);
            }
            let mut error = String::new();
            if let Some(stderr) = guard.child.stderr.take() {
                stderr.take(4096).read_to_string(&mut error).map_err(|_| "helper_failed")?;
            }
            let namespace_denied = error.contains("No permissions to create")
                || error.contains("Creating new namespace failed")
                || error.contains("setting up uid map")
                || error.contains("setting up gid map")
                || error.contains("unshare user namespace");
            return if namespace_denied { Ok(false) } else { Err("sandbox_failed") };
        }
        if let Err(e) = hics_fm_backend_local::linux::wait_readable(None, 10) {
            if e.kind() != io::ErrorKind::Interrupted {
                return Err("sandbox_failed");
            }
        }
    }
}
struct ChildGuard {
    child: Child,
    reaped: bool,
}
impl Drop for ChildGuard {
    fn drop(&mut self) {
        if !self.reaped {
            hics_fm_backend_local::linux::stop_child_group(&self.child);
            if let Err(error) = self.child.kill() {
                tracing::warn!(target: "hics_files", reason = ?error.kind(), "Preview child kill failed");
            }
            if let Err(error) = self.child.wait() {
                tracing::warn!(target: "hics_files", reason = ?error.kind(), "Preview child wait failed");
            }
        }
    }
}
#[cfg(test)]
fn run_helper(
    file: &File,
    helper: &Path,
    cancellation: &CancellationToken,
    deadline: Instant,
) -> Result<Vec<u8>, &'static str> {
    run_helper_observed(file, helper, cancellation, deadline, false, &[], |_| {})
}
fn run_helper_observed(
    file: &File,
    helper: &Path,
    cancellation: &CancellationToken,
    deadline: Instant,
    sandbox: bool,
    arguments: &[&str],
    spawned: impl FnOnce(u32),
) -> Result<Vec<u8>, &'static str> {
    if cancellation.is_cancelled() {
        return Err("cancelled");
    }
    use std::os::unix::fs::FileExt;
    static MEDIA: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let mut sig = [0; 12];
    let n = file.read_at(&mut sig, 0).map_err(|_| "read_failed")?;
    let data = sig.get(..n).ok_or("read_failed")?;
    let heavy = helper.file_name().is_some_and(|x| x == "hics-fm-preview")
        && (data.get(4..8) == Some(b"ftyp")
            || (data.starts_with(b"RIFF") && matches!(data.get(8..12), Some(b"AVI " | b"WAVE")))
            || matches!(data, [255, 224..=251, ..])
            || [
                b"%PDF-".as_slice(),
                b"II*\0",
                b"MM\0*",
                b"ID3",
                b"fLaC",
                b"OggS",
                b"\x1aE\xdf\xa3",
            ]
            .iter()
            .any(|magic| data.starts_with(magic)));
    let media = helper.with_file_name("hics-fm-media");
    let _slot = if heavy { Some(MEDIA.lock().map_err(|_| "helper_failed")?) } else { None };
    if cancellation.is_cancelled() {
        return Err("cancelled");
    }
    if Instant::now() >= deadline {
        return Err("timeout");
    }
    let helper = if heavy { media.as_path() } else { helper };
    let result_file = transport::create()?;
    let input = file.try_clone().map_err(|_| "read_failed")?;
    let mut command = if sandbox {
        let mut command = Command::new("/usr/bin/bwrap");
        command.args([
            "--unshare-all",
            "--die-with-parent",
            "--new-session",
            "--ro-bind",
            "/usr",
            "/usr",
            "--ro-bind-try",
            "/lib",
            "/lib",
            "--ro-bind-try",
            "/lib64",
            "/lib64",
            "--ro-bind-try",
            "/etc/ld.so.cache",
            "/etc/ld.so.cache",
            "--proc",
            "/proc",
            "--dev",
            "/dev",
            "--tmpfs",
            "/tmp",
            "--dir",
            "/app",
            "--ro-bind",
        ]);
        command.arg(helper).arg("/app/hics-fm-preview");
        command.args([
            "--chdir",
            "/tmp",
            "--clearenv",
            "--setenv",
            "HICS_FM_PREVIEW_BWRAP",
            "1",
            "--",
            "/app/hics-fm-preview",
        ]);
        command
    } else {
        Command::new(helper)
    };
    let child = command
        .args(arguments)
        .env_clear()
        .stdin(Stdio::from(input))
        .stdout(Stdio::from(result_file.try_clone().map_err(|_| "helper_failed")?))
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(|_| "helper_unavailable")?;
    let mut guard = ChildGuard { child, reaped: false };
    spawned(guard.child.id());
    let mut diagnostics = guard.child.stderr.take().ok_or("helper_failed")?;
    hics_fm_backend_local::linux::nonblocking(&diagnostics).map_err(|_| "helper_failed")?;
    let mut drained = 0;
    let mut buffer = [0_u8; 16 * 1024];
    let mut eof = false;
    loop {
        if cancellation.is_cancelled() {
            return Err("cancelled");
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("timeout");
        }
        loop {
            match diagnostics.read(&mut buffer) {
                Ok(0) => {
                    eof = true;
                    break;
                },
                Ok(count) => {
                    drained += count;
                    if drained > 65536 {
                        return Err("helper_failed");
                    }
                },
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => return Err("helper_failed"),
            }
            if cancellation.is_cancelled() {
                return Err("cancelled");
            }
            if Instant::now() >= deadline {
                return Err("timeout");
            }
        }
        if eof {
            if let Some(status) = guard.child.try_wait().map_err(|_| "helper_failed")? {
                guard.reaped = true;
                let output = transport::collect(
                    result_file,
                    if arguments.first().is_some_and(|arg| arg.starts_with("--thumbnail")) {
                        MAX_THUMB_OUTPUT
                    } else {
                        MAX_OUTPUT
                    },
                )?;
                let declared_error = output.starts_with(b"E:")
                    || isolation_header(&output)
                        .is_ok_and(|(_, payload)| payload.starts_with(b"E:"));
                if status.success() || declared_error {
                    return Ok(output);
                }
                return Err("helper_failed");
            }
        }
        // Keep the child unreaped until its diagnostics reaches EOF; its PID cannot be reused
        // while the group still needs timeout/cancellation cleanup.
        let timeout = u16::try_from(remaining.as_millis().min(50)).unwrap_or(50).max(1);
        if let Err(e) =
            hics_fm_backend_local::linux::wait_readable((!eof).then_some(&diagnostics), timeout)
        {
            if e.kind() != io::ErrorKind::Interrupted {
                return Err("helper_failed");
            }
        }
    }
}
fn parse_reply(bytes: Vec<u8>) -> Result<Prepared, &'static str> {
    if let Some(png) = bytes.strip_prefix(b"P\n") {
        if !valid_png_header(png) || png.len() > MAX_OUTPUT - 2 {
            return Err("invalid_reply");
        }
        return Ok(Prepared::Image(format!("data:image/png;base64,{}", base64(png))));
    }
    if let [b'T', flag @ (b'0' | b'1'), b'\n', body @ ..] = bytes.as_slice() {
        if body.len() > MAX_TEXT {
            return Err("invalid_reply");
        }
        let truncated = *flag == b'1';
        let text = String::from_utf8(body.to_vec()).map_err(|_| "invalid_reply")?;
        return Ok(Prepared::Text { text, truncated });
    }
    if let Some(code) = bytes.strip_prefix(b"E:") {
        return Err(match code.strip_suffix(b"\n").unwrap_or(code) {
            b"invalid_media" => "invalid_media",
            b"unsupported" => "unsupported",
            b"sandbox_failed" => "sandbox_failed",
            b"encoding_unsupported" => "encoding_unsupported",
            b"image_too_large" | b"image_input_too_large" => "image_too_large",
            b"not_regular" => "not_regular",
            b"read_failed" => "read_failed",
            b"output_too_large" => "output_too_large",
            b"decode_failed" => "decode_failed",
            _ => "helper_failed",
        });
    }
    Err("invalid_reply")
}
fn valid_png_header(png: &[u8]) -> bool {
    if png.len() < 33 || !png.starts_with(PNG) {
        return false;
    }
    let Some([0, 0, 0, 13, b'I', b'H', b'D', b'R', a, b, c, d, e, f, g, h, 8, 2 | 6, ..]) =
        png.get(8..)
    else {
        return false;
    };
    (1..=1600).contains(&u32::from_be_bytes([*a, *b, *c, *d]))
        && (1..=1200).contains(&u32::from_be_bytes([*e, *f, *g, *h]))
}
fn base64(bytes: &[u8]) -> String {
    fn digit(n: u8) -> char {
        char::from(match n {
            0..=25 => b'A' + n,
            26..=51 => b'a' + (n - 26),
            52..=61 => b'0' + (n - 52),
            62 => b'+',
            _ => b'/',
        })
    }
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let Some(&a) = chunk.first() else { continue };
        let b = chunk.get(1).copied().unwrap_or(0);
        let c = chunk.get(2).copied().unwrap_or(0);
        out.push(digit(a >> 2));
        out.push(digit(((a & 3) << 4) | (b >> 4)));
        out.push(if chunk.len() > 1 { digit(((b & 15) << 2) | (c >> 6)) } else { '=' });
        out.push(if chunk.len() > 2 { digit(c & 63) } else { '=' });
    }
    out
}

#[cfg(test)]
mod tests;
