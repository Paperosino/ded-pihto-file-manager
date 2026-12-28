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
        #[cxx_name = "inspectRowThumbnail"]
        fn inspect_row_thumbnail(self: Pin<&mut PreviewModel>, uri: &QString, revision: &QString);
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
    pub fn inspect_row_thumbnail(self: Pin<&mut Self>, uri: &QString, revision: &QString) {
        self.inspect_revision(uri, PreviewMode::Thumbnail, revision.to_string());
    }
    fn inspect_mode(self: Pin<&mut Self>, uri: &QString, mode: PreviewMode) {
        self.inspect_revision(uri, mode, String::new());
    }
    fn inspect_revision(
        mut self: Pin<&mut Self>,
        uri: &QString,
        mode: PreviewMode,
        revision: String,
    ) {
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
                    thumbnail_jobs::request(parsed, &cancellation, deadline, mode, &revision).await
                }?;
                Ok((reply,lease))
            };
            let result = tokio::select! {
                _ = cancellation.cancelled() => return,
                outcome = tokio::time::timeout_at(deadline.into(), crate::worker::recover_worker("preview", job)) => outcome.unwrap_or(Ok(Err("timeout"))).unwrap_or(Err("worker_failed")),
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
mod mime;
pub(crate) use mime::isolated_mime;
mod worker;
use worker::*;
fn parse_reply(bytes: Vec<u8>) -> Result<Prepared, &'static str> {
    if let Some(png) = bytes.strip_prefix(b"P\n") {
        if png.len() > MAX_OUTPUT - 2 || !hics_fm_backend_local::valid_preview_png(png) {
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
mod tests {
    //! tests module for preview.
    use super::*;

    const SVG_NS: &str = concat!("http:", "//www.w3.org/2000/svg");
    use std::os::unix::fs::PermissionsExt;
    #[test]
    fn protocol_checks_content_limits_and_never_loads_a_path()
    -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(
            parse_reply(b"T0\nsecond file".to_vec()),
            Ok(Prepared::Text { text: "second file".into(), truncated: false })
        );
        assert_eq!(
            parse_reply(b"T1\nline one\n".to_vec()),
            Ok(Prepared::Text { text: "line one\n".into(), truncated: true })
        );
        assert!(
            parse_reply(b"T0\n\xff".to_vec()).is_err(),
            "preview accepted invalid UTF-8 after T0"
        );
        assert!(
            parse_reply(b"file:///etc/passwd".to_vec()).is_err(),
            "preview accepted a file URI as decoded data"
        );
        assert!(
            parse_reply([b"T0\n".as_slice(), &vec![b'x'; MAX_TEXT + 1]].concat()).is_err(),
            "preview exceeded MAX_TEXT"
        );
        assert!(
            parse_reply([b"P\n".as_slice(), PNG].concat()).is_err(),
            "invalid PNG reply accepted"
        );
        assert_eq!(parse_reply(b"E:image_too_large\n".to_vec()), Err("image_too_large"));
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        Ok(())
    }
    #[test]
    fn stale_or_cancelled_reply_cannot_publish() {
        let token = CancellationToken::new();
        assert!(accept_reply(2, 2, &token), "current live generation rejected");
        assert!(!accept_reply(1, 2, &token), "stale generation 1 accepted instead of 2");
        token.cancel();
        assert!(!accept_reply(2, 2, &token), "cancelled reply accepted at generation 2");
    }
    fn script(root: &Path, body: &str) -> io::Result<PathBuf> {
        let path = root.join("helper");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n"))?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))?;
        Ok(path)
    }
    #[test]
    fn helper_failure_missing_executable_and_initial_cancel_are_explicit()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("input");
        std::fs::write(&path, b"text")?;
        let input = File::open(path)?;
        let token = CancellationToken::new();
        assert_eq!(
            run_helper(
                &input,
                &root.path().join("missing"),
                &token,
                Instant::now() + Duration::from_secs(1)
            ),
            Err("helper_unavailable")
        );
        let failing = script(root.path(), "exit 7")?;
        assert_eq!(
            run_helper(&input, &failing, &token, Instant::now() + Duration::from_secs(1)),
            Err("helper_failed")
        );
        token.cancel();
        assert_eq!(
            run_helper(&input, &failing, &token, Instant::now() + Duration::from_secs(1)),
            Err("cancelled")
        );
        Ok(())
    }
    #[test]
    fn cyclic_symlink_records_fail_file() -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir()?;
        let roots = (temp.path().join("shared"), temp.path().join("private"));
        let first = temp.path().join("a");
        let second = temp.path().join("b");
        symlink(&second, &first)?;
        symlink(&first, &second)?;
        let uri = Uri::from_absolute_bytes(first.as_os_str().as_bytes())?;
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(&first);
        assert!(file.is_err(), "cyclic symlink must not be followed");
        thumbnail_runtime::record_unreadable_at(&roots, None, &uri);
        let fail = hics_fm_backend_local::ThumbnailCache::new(&roots.0).own_fail_path(uri.as_str());
        let bytes = std::fs::read(&fail)?;
        let meta =
            hics_fm_backend_local::parse_metadata(&bytes).ok_or("fail file metadata missing")?;
        assert_eq!(meta.uri, uri.as_str(), "fail record URI mismatch");
        assert!(meta.size.is_some(), "fail record must carry source size");
        Ok(())
    }

    #[test]
    fn large_text_preview_is_bounded_and_fast() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("large.txt");
        let mut prefix = Vec::new();
        for _ in 0..40 {
            prefix.extend(std::iter::repeat_n(b'x', 1000));
            prefix.push(b'\n');
        }
        prefix.resize(64 * 1024, b'a');
        std::fs::write(&path, &prefix)?;
        let file = File::options().write(true).open(&path)?;
        file.set_len(500 * 1024 * 1024)?;
        drop(file);
        let input = File::open(&path)?;
        let helper = helper_path().map_err(io::Error::other)?;
        let mut best = Duration::from_secs(10);
        for _ in 0..3 {
            let started = Instant::now();
            let output = run_helper_observed(
                &input,
                &helper,
                &CancellationToken::new(),
                Instant::now() + Duration::from_secs(2),
                false,
                &[],
                |_| {},
            )?;
            best = best.min(started.elapsed());
            let (_, payload) = isolation_header(&output)?;
            let text =
                payload.strip_prefix(b"T1\n").ok_or("large text preview was not truncated")?;
            assert!(!text.ends_with(b"\n"), "truncated preview must not end with an empty line");
            let lines = text.iter().filter(|&&byte| byte == b'\n').count() + 1;
            assert!(lines <= 40, "large text preview must render at most 40 lines, got {lines}");
        }
        assert!(
            best <= Duration::from_millis(200),
            "500 MiB text preview best of three took {best:?}, expected <= 200 ms"
        );
        let thumbnail = run_helper_observed(
            &input,
            &helper,
            &CancellationToken::new(),
            Instant::now() + Duration::from_secs(2),
            false,
            &["--thumbnail"],
            |_| {},
        )?;
        let (_, payload) = isolation_header(&thumbnail)?;
        let png = payload.strip_prefix(b"P\n").ok_or("large text thumbnail was not PNG")?;
        assert!(valid_png_header(png), "large text thumbnail returned malformed PNG");
        Ok(())
    }

    #[test]
    fn blocked_helper_is_killed_and_reaped_at_deadline() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("input");
        std::fs::write(&path, b"text")?;
        let input = File::open(path)?;
        let fifo = root.path().join("blocked");
        let name = std::ffi::CString::new(fifo.as_os_str().as_bytes())?;
        rustix::fs::mkfifoat(
            rustix::fs::CWD,
            name.as_c_str(),
            rustix::fs::Mode::from_bits_retain(0o600),
        )
        .map_err(io::Error::from)?;
        let quote = |path: &Path| format!("'{}'", path.to_string_lossy().replace('\'', "'\\''"));
        let helper = script(root.path(), &format!("exec /bin/cat {}", quote(&fifo)))?;
        let mut pid = None;
        assert_eq!(
            run_helper_observed(
                &input,
                &helper,
                &CancellationToken::new(),
                Instant::now() + Duration::from_millis(100),
                false,
                &[],
                |spawned| pid = Some(spawned)
            ),
            Err("timeout")
        );
        let pid = i32::try_from(pid.ok_or("helper was not spawned")?)?;
        // SAFETY: signal 0 only queries the synthetic child PID after the guard reaped it.
        let pid = rustix::process::Pid::from_raw(pid).ok_or("invalid child pid")?;
        assert_eq!(
            rustix::process::test_kill_process(pid),
            Err(rustix::io::Errno::SRCH),
            "child must be reaped"
        );
        Ok(())
    }
    #[test]
    fn png_dimensions_are_checked_before_qml_receives_the_data() {
        let mut header = [0_u8; 33];
        header[..8].copy_from_slice(PNG);
        header[8..12].copy_from_slice(&13_u32.to_be_bytes());
        header[12..16].copy_from_slice(b"IHDR");
        header[16..20].copy_from_slice(&1600_u32.to_be_bytes());
        header[20..24].copy_from_slice(&1200_u32.to_be_bytes());
        header[24] = 8;
        header[25] = 6;
        assert!(valid_png_header(&header), "valid bounded PNG header refused");
        header[16..20].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(!valid_png_header(&header), "invalid PNG dimensions passed: {header:?}");
        header[16..20].copy_from_slice(&0_u32.to_be_bytes());
        assert!(!valid_png_header(&header), "unbounded PNG dimensions passed: {header:?}");
    }
    #[test]
    fn real_helper_denies_file_network_and_process_creation()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("input");
        std::fs::write(&path, b"self-test")?;
        let input = File::open(path)?;
        let helper = helper_path().map_err(std::io::Error::other)?;
        let bytes = run_helper_observed(
            &input,
            &helper,
            &CancellationToken::new(),
            Instant::now() + Duration::from_secs(2),
            false,
            &["--self-test-isolation"],
            |_| {},
        )
        .map_err(std::io::Error::other)?;
        let (isolation, payload) = isolation_header(&bytes).map_err(std::io::Error::other)?;
        assert!(isolation.contains("seccomp"), "seccomp was not installed: {isolation}");
        let payload = payload.strip_prefix(b"D").ok_or("missing isolation self-test")?;
        let report: serde_json::Value = serde_json::from_slice(payload)?;
        assert_eq!(report["fileDenied"], true);
        assert_eq!(report["networkDenied"], true);
        assert_eq!(report["forkDenied"], true);
        if report["landlock"] == true {
            assert_eq!(report["landlockFileDenied"], true);
        }
        Ok(())
    }
    #[test]
    fn real_thumbnail_scales_raster_and_does_not_read_text_payload()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("wide.bmp");
        let (width, height) = (640_u32, 480_u32);
        let pixels = width * height * 3;
        let mut bmp = vec![0_u8; 54 + pixels as usize];
        bmp[..2].copy_from_slice(b"BM");
        bmp[2..6].copy_from_slice(&(54 + pixels).to_le_bytes());
        bmp[10..14].copy_from_slice(&54_u32.to_le_bytes());
        bmp[14..18].copy_from_slice(&40_u32.to_le_bytes());
        bmp[18..22].copy_from_slice(&width.to_le_bytes());
        bmp[22..26].copy_from_slice(&height.to_le_bytes());
        bmp[26..28].copy_from_slice(&1_u16.to_le_bytes());
        bmp[28..30].copy_from_slice(&24_u16.to_le_bytes());
        for pixel in bmp[54..].chunks_exact_mut(3) {
            pixel.copy_from_slice(&[30, 80, 160]);
        }
        std::fs::write(&path, bmp)?;
        let helper = helper_path().map_err(io::Error::other)?;
        for (limit, expected) in [("307199", b"E:image_too_large\n".as_slice()), ("307200", b"P\n")]
        {
            let bytes = run_helper_observed(
                &File::open(&path)?,
                &helper,
                &CancellationToken::new(),
                Instant::now() + Duration::from_secs(2),
                false,
                &["--preview-max-pixels", limit],
                |_| {},
            )
            .map_err(io::Error::other)?;
            let (_, payload) = isolation_header(&bytes).map_err(io::Error::other)?;
            assert!(
                payload.starts_with(expected),
                "unexpected raster reply at {limit}: {:?}",
                payload.get(..20)
            );
        }
        let file = File::open(&path)?;
        let bytes = run_helper_observed(
            &file,
            &helper,
            &CancellationToken::new(),
            Instant::now() + Duration::from_secs(3),
            false,
            &["--thumbnail"],
            |_| {},
        )
        .map_err(io::Error::other)?;
        let (_, payload) = isolation_header(&bytes).map_err(io::Error::other)?;
        assert!(payload.starts_with(b"P\n"), "raster decoder returned non-PNG protocol");
        let png = &payload[2..];
        assert!(valid_png_header(png), "thumbnail returned malformed PNG");
        assert_eq!(u32::from_be_bytes(png[16..20].try_into()?), 256);
        assert_eq!(u32::from_be_bytes(png[20..24].try_into()?), 192);
        assert!(
            bytes.len() <= MAX_THUMB_OUTPUT,
            "thumbnail returned {} bytes, cap {MAX_THUMB_OUTPUT}",
            bytes.len()
        );
        std::fs::write(&path, b"ordinary text must not become a thumbnail")?;
        let file = File::open(path)?;
        let bytes = run_helper_observed(
            &file,
            &helper,
            &CancellationToken::new(),
            Instant::now() + Duration::from_secs(3),
            false,
            &["--thumbnail"],
            |_| {},
        )
        .map_err(io::Error::other)?;
        let (_, payload) = isolation_header(&bytes).map_err(io::Error::other)?;
        // Bounded text thumbnails use the PNG protocol, never a text payload.
        let png = payload.strip_prefix(b"P\n").ok_or("text thumbnail was not a PNG reply")?;
        assert!(valid_png_header(png), "text thumbnail returned malformed PNG");
        assert_eq!(
            &png[16..20],
            &256_u32.to_be_bytes(),
            "text thumbnail width must be bounded to the thumbnail class"
        );
        assert_eq!(
            &png[20..24],
            &256_u32.to_be_bytes(),
            "text thumbnail height must be bounded to the thumbnail class"
        );
        assert!(
            bytes.len() <= MAX_THUMB_OUTPUT,
            "text thumbnail returned {} bytes, cap {MAX_THUMB_OUTPUT}",
            bytes.len()
        );
        Ok(())
    }
    #[test]
    fn text_and_svg_thumbnails_are_bounded_and_never_render_active_content()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let helper = helper_path().map_err(io::Error::other)?;
        let run =
            |path: &Path, arguments: &[&str]| -> Result<Vec<u8>, Box<dyn std::error::Error>> {
                let bytes = run_helper_observed(
                    &File::open(path)?,
                    &helper,
                    &CancellationToken::new(),
                    Instant::now() + Duration::from_secs(3),
                    false,
                    arguments,
                    |_| {},
                )
                .map_err(io::Error::other)?;
                let (_, payload) = isolation_header(&bytes).map_err(io::Error::other)?;
                Ok(payload.to_vec())
            };
        let text = root.path().join("notes.txt");
        std::fs::write(
            &text,
            b"plain text thumbnail\nsecond line \xd0\xbf\xd1\x80\xd0\xb8\xd0\xb2\xd0\xb5\xd1\x82",
        )?;
        let payload = run(&text, &["--thumbnail-source"])?;
        assert_eq!(
            payload.get(..10),
            Some(b"D:256:256\n".as_slice()),
            "text source dimensions must be the bounded rendered page"
        );
        let png = payload.strip_prefix(b"D:256:256\nP\n").ok_or("text source reply is not PNG")?;
        assert!(valid_png_header(png), "text source thumbnail returned malformed PNG");
        assert_eq!(
            &png[16..20],
            &256_u32.to_be_bytes(),
            "text thumbnail width must be bounded to the thumbnail class"
        );
        assert_eq!(
            &png[20..24],
            &256_u32.to_be_bytes(),
            "text thumbnail height must be bounded to the thumbnail class"
        );
        let svg = root.path().join("icon.svg");
        std::fs::write(
            &svg,
            format!(
                r##"<svg xmlns="{SVG_NS}" width="64" height="32"><rect width="64" height="32" fill="#336699"/></svg>"##
            ),
        )?;
        let payload = run(&svg, &["--thumbnail-source"])?;
        let marker = b"P\n";
        let start = payload
            .windows(2)
            .position(|window| window == &marker[..])
            .ok_or("safe SVG produced no PNG reply")?;
        let png = &payload[start + 2..];
        assert!(valid_png_header(png), "safe SVG returned malformed PNG");
        let end = payload.iter().position(|byte| *byte == b'\n').ok_or("missing SVG dimensions")?;
        let header = std::str::from_utf8(&payload[..end])?;
        let dimensions = header.strip_prefix("D:").ok_or("SVG reply missing D header")?;
        let (width, height) = dimensions.split_once(':').ok_or("malformed SVG D header")?;
        assert_eq!(
            (width.parse::<u32>()?, height.parse::<u32>()?),
            (
                u32::from_be_bytes(png[16..20].try_into()?),
                u32::from_be_bytes(png[20..24].try_into()?)
            ),
            "vector source dimensions must match the bounded rendered PNG"
        );
        let external = root.path().join("external.svg");
        std::fs::write(&external, include_str!("../tests/fixtures/external.svg"))?;
        assert_eq!(
            run(&external, &["--thumbnail-source"])?.as_slice(),
            b"E:unsupported\n".as_slice(),
            "SVG with external references must be refused"
        );
        let scripted = root.path().join("scripted.svg");
        std::fs::write(
            &scripted,
            format!(
                r##"<svg xmlns="{SVG_NS}" width="16" height="16"><script>alert(1)</script><rect width="16" height="16"/></svg>"##
            ),
        )?;
        assert_eq!(
            run(&scripted, &["--thumbnail-source"])?.as_slice(),
            b"E:unsupported\n".as_slice(),
            "active SVG content must be refused"
        );
        let desktop = root.path().join("launch.desktop");
        std::fs::write(&desktop, b"[Desktop Entry]\nType=Application\nExec=false\n")?;
        assert_eq!(
            run(&desktop, &["--thumbnail-source"])?.as_slice(),
            b"E:unsupported\n".as_slice(),
            "desktop entries must not become text thumbnails"
        );
        let binary = root.path().join("binary.txt");
        std::fs::write(&binary, b"text\0with a control byte")?;
        assert_eq!(
            run(&binary, &["--thumbnail-source"])?.as_slice(),
            b"E:unsupported\n".as_slice(),
            "binary content must not become a text thumbnail"
        );
        Ok(())
    }
    #[test]
    fn isolation_header_is_bounded_and_rejects_invented_levels() {
        assert_eq!(
            isolation_header(b"S:seccomp+landlock\nT0\ntext"),
            Ok(("seccomp+landlock", b"T0\ntext".as_slice()))
        );
        assert!(
            isolation_header(b"S:super-safe\nT0\ntext").is_err(),
            "invented isolation level accepted"
        );
        assert!(isolation_header(b"T0\ntext").is_err(), "missing isolation header accepted");
        assert!(
            isolation_header(&[b'S'; 100]).is_err(),
            "100-byte unterminated isolation header accepted"
        );
    }
    #[test]
    fn media_probe_routes_local_audio_and_video_without_decoding()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut mp4 = vec![0_u8; 32];
        mp4[..4].copy_from_slice(&32_u32.to_be_bytes());
        mp4[4..8].copy_from_slice(b"ftyp");
        mp4[8..12].copy_from_slice(b"isom");
        assert_eq!(
            probe_media(&mp4, 32, Some("mp4")),
            Ok(Some(MediaKind::Video)),
            "valid ftyp header must classify as video"
        );
        assert_eq!(
            probe_media(&mp4[..12], 12, Some("mp4")),
            Err("invalid_media"),
            "declared ftyp box longer than the file must be invalid_media"
        );
        let mut m4a = mp4.clone();
        m4a[8..12].copy_from_slice(b"M4A ");
        assert_eq!(
            probe_media(&m4a, 32, Some("mp4")),
            Ok(Some(MediaKind::Audio)),
            "M4A brand must classify as audio"
        );
        assert_eq!(
            probe_media(b"RIFF\x24\x00\x00\x00WAVEfmt ", 16, Some("wav")),
            Ok(Some(MediaKind::Audio)),
            "RIFF WAVE must classify as audio"
        );
        assert_eq!(
            probe_media(b"RIFF\x10\x00\x00\x00AVI LIST", 16, Some("avi")),
            Ok(Some(MediaKind::Video)),
            "RIFF AVI must classify as video"
        );
        assert_eq!(
            probe_media(b"OggS\x00\x02\x00\x00\x00\x00\x00\x00", 12, Some("ogv")),
            Ok(Some(MediaKind::Video)),
            "Ogg video extension must classify as video"
        );
        assert_eq!(
            probe_media(b"OggS\x00\x02\x00\x00\x00\x00\x00\x00", 12, Some("ogg")),
            Ok(Some(MediaKind::Audio)),
            "Ogg audio extension must classify as audio"
        );
        assert_eq!(
            probe_media(b"\x1aE\xdf\xa3\x01\xff", 6, Some("mka")),
            Ok(Some(MediaKind::Audio)),
            "Matroska audio extension must classify as audio"
        );
        assert_eq!(
            probe_media(b"\x1aE\xdf\xa3\x01\xff", 6, Some("mkv")),
            Ok(Some(MediaKind::Video)),
            "Matroska video extension must classify as video"
        );
        for header in [&b"ID3\x04\x00"[..], &b"fLaC\x00\x00"[..], &b"\xff\xfb\x90\x00"[..]] {
            assert_eq!(
                probe_media(header, 64, None),
                Ok(Some(MediaKind::Audio)),
                "audio header must classify as audio: {header:?}"
            );
        }
        for header in [
            PNG,
            &b"\xff\xd8\xff\xe0"[..],
            &b"GIF89a"[..],
            &b"BM...."[..],
            &b"RIFF\x24\x00\x00\x00WEBPVP8 "[..],
            &b"%PDF-1.7"[..],
            &b"II*\0"[..],
            &b"MM\0*"[..],
            &b"hello"[..],
        ] {
            assert_eq!(
                probe_media(header, 64, None),
                Ok(None),
                "image, PDF, RAW and text paths must stay unchanged: {header:?}"
            );
        }
        Ok(())
    }
    #[test]
    fn four_gib_media_file_is_classified_from_bounded_header()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("stream.mp4");
        let mut header = [0_u8; 32];
        header[..4].copy_from_slice(&32_u32.to_be_bytes());
        header[4..8].copy_from_slice(b"ftyp");
        header[8..12].copy_from_slice(b"isom");
        std::fs::write(&path, header)?;
        let file = File::options().write(true).open(&path)?;
        file.set_len(4 * 1024 * 1024 * 1024)?;
        drop(file);
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(&path)?;
        let metadata = file.metadata()?;
        assert_eq!(
            metadata.len(),
            4 * 1024 * 1024 * 1024,
            "sparse media fixture must have a 4 GiB length"
        );
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        assert_eq!(
            media_kind_from_file(&file, &uri, &metadata)?,
            Some(MediaKind::Video),
            "4 GiB local media must be classified from the bounded header"
        );
        let prepared = media_preview(
            &file,
            &uri,
            &metadata,
            &CancellationToken::new(),
            Instant::now() + Duration::from_secs(1),
        )?;
        assert_eq!(
            prepared,
            Some(Prepared::Media { kind: "video", source: uri.as_str().to_owned() }),
            "playback preparation must return only the MediaPlayer source"
        );
        Ok(())
    }
    #[test]
    fn stale_or_non_media_failure_is_ignored() {
        assert!(
            media_failure_applies("video", "file:///a.mp4", "file:///a.mp4"),
            "current video failure must apply"
        );
        assert!(
            media_failure_applies("audio", "file:///a.ogg", "file:///a.ogg"),
            "current audio failure must apply"
        );
        assert!(
            !media_failure_applies("video", "file:///a.mp4", "file:///b.mp4"),
            "stale source failure must be ignored"
        );
        assert!(
            !media_failure_applies("image", "file:///a.mp4", "file:///a.mp4"),
            "non-media failure must be ignored"
        );
        assert!(
            !media_failure_applies("video", "", ""),
            "empty media source failure must be ignored"
        );
    }

    #[test]
    fn preview_base64_vectors_and_text_prefixes() {
        for (input, expected) in [
            (b"".as_slice(), ""),
            (b"f", "Zg=="),
            (b"fo", "Zm8="),
            (b"foo", "Zm9v"),
            (&[251, 255, 255], "+///"),
        ] {
            assert_eq!(base64(input), expected, "base64 input {input:?}");
        }
        for bytes in [b"T".as_slice(), b"T1", b"T2\n", b"T0\n\xff"] {
            assert!(parse_reply(bytes.to_vec()).is_err(), "invalid text reply {bytes:?}");
        }
    }
}
