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
    test_request(path, roots, helper, stats, PreviewMode::Thumbnail)
}
fn test_request(
    path: &Path,
    roots: &(PathBuf, PathBuf),
    helper: &Path,
    stats: &RuntimeStats,
    mode: PreviewMode,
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
            mode,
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
fn refresh_decodes_source_over_warm_private_and_shared_entries()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let roots = (temp.path().join("shared"), temp.path().join("private"));
    let helper = helper_path().map_err(io::Error::other)?;
    let stats = RuntimeStats::default();
    let path = temp.path().join("Screenshot actual.bmp");
    let other = temp.path().join("Screenshot other.bmp");
    std::fs::write(&path, bmp([30, 60, 90]))?;
    std::fs::write(&other, bmp([190, 80, 20]))?;
    let expected = request(&path, &roots, &helper, &stats)?;
    let stale = request(&other, &roots, &helper, &stats)?;
    assert_ne!(expected, stale, "distinct fixture colors must yield distinct rasters");
    let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
    let donor = Uri::from_absolute_bytes(other.as_os_str().as_bytes())?;
    let shared = ThumbnailCache::new(&roots.0).path_for(SizeClass::Large, uri.as_str());
    let original = std::fs::read(&shared)?;
    let private = ThumbnailCache::new(&roots.1);
    let bytes = std::fs::read(
        private.l2_path_for(SizeClass::Large, donor.as_str(), "webp").ok_or("missing L2 path")?,
    )?;
    let before = path.metadata()?;
    let meta = ThumbnailMeta {
        uri: uri.as_str().to_owned(),
        mtime: before.mtime(),
        size: Some(before.len()),
        mime_type: "image/bmp".into(),
    };
    // A valid but wrong raster with the exact current identity. No source edit
    // or timestamp change can accidentally turn this into an ordinary miss.
    private.private_session(1024, DISK_BYTES)?.ok_or("private session busy")?.replace_l2(
        "webp",
        &bytes,
        &meta,
        &stamp(&before),
        (48, 48),
    )?;
    assert_eq!(
        request(&path, &roots, &helper, &stats)?,
        stale,
        "control must actually read the stale L2 raster"
    );
    let decodes = stats.cache_decodes.load(Ordering::Relaxed);
    let generations = stats.source_generations.load(Ordering::Relaxed);
    assert_eq!(
        test_request(&path, &roots, &helper, &stats, PreviewMode::RefreshThumbnail)?,
        expected,
        "explicit refresh must show source pixels"
    );
    assert_eq!(
        stats.source_generations.load(Ordering::Relaxed),
        generations + 1,
        "refresh must run one new source decode"
    );
    assert_eq!(
        stats.cache_decodes.load(Ordering::Relaxed),
        decodes,
        "refresh must bypass both L2 and the existing shared PNG"
    );
    assert_eq!(std::fs::read(shared)?, original, "refresh must preserve shared TMS bytes");
    let repaired =
        private.l2_path_for(SizeClass::Large, uri.as_str(), "webp").ok_or("missing repaired L2")?;
    assert_ne!(std::fs::read(repaired)?, bytes, "private L2 still contains the donor raster");
    assert_eq!(
        test_request(&path, &roots, &helper, &stats, PreviewMode::CacheOnly)?,
        expected,
        "the next cache-only request must show the repaired raster"
    );
    Ok(())
}

#[tokio::test]
async fn refresh_quota_does_not_discard_the_current_thumbnail()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let roots = (temp.path().join("shared"), temp.path().join("private"));
    let helper = helper_path().map_err(io::Error::other)?;
    let stats = RuntimeStats::default();
    let path = temp.path().join("Screenshot quota.bmp");
    std::fs::write(&path, bmp([50, 90, 130]))?;
    let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
    let Prepared::Image(data) = request(&path, &roots, &helper, &stats)? else {
        return Err("missing initial thumbnail".into());
    };
    let id = qobject::publish_preview(&QString::from(&data));
    assert_ne!(id, 0, "Qt must hold a real ticket for the initial image");
    let ticket = TextureTicket(id);
    let source = QString::from(&format!("image://hics/{id}"));
    let current = QString::from(uri.as_str());
    let mut model = PreviewModelRust::default();
    model.requested_uri.clone_from(&current);
    model.image_source.clone_from(&source);
    model.visible_image = Some(ImageFrame {
        source: source.clone(),
        _ticket: ticket,
        lease: super::super::schedule::policy(true).await.map_err(io::Error::other)?,
    });
    let mode = PreviewMode::RefreshThumbnail;
    assert!(
        !model.begin_refresh(mode, &QString::from("file:///other.bmp"))
            && !model.begin_refresh(PreviewMode::Thumbnail, &current),
        "recycled rows and ordinary inspections must discard previous pixels"
    );
    // One generation already ran. Fill only this unique test directory's
    // remaining slots without spawning 199 more processes.
    for _ in 1..200 {
        super::super::thumbnail_jobs::admit(uri.as_str()).map_err(io::Error::other)?;
    }
    assert!(model.begin_refresh(mode, &current), "the visible frame must survive admission");
    assert!(model.cancellation.is_cancelled(), "the preceding worker token must retire");
    let rejected = test_request(&path, &roots, &helper, &stats, mode);
    assert!(
        rejected.is_err_and(|error| model.keep_on_refusal(mode, &error.to_string())),
        "an explicit refresh must still obey the generation quota"
    );
    assert!(
        !model.keep_on_refusal(mode, "source_changed")
            && !model.keep_on_refusal(PreviewMode::Thumbnail, "busy"),
        "source changes and ordinary requests must invalidate old pixels"
    );
    assert_eq!(stats.source_generations.load(Ordering::Relaxed), 1, "quota bypassed");
    assert_eq!(stats.cache_decodes.load(Ordering::Relaxed), 0, "refusal decoded a cached image");
    assert_eq!(model.image_source, source, "the current image URL disappeared");
    let retained = model.visible_image.as_ref().ok_or("lost current texture")?;
    assert_eq!(retained.source, source, "the charged ticket must still back this URL");
    assert!(retained.lease.is_some(), "a visible thumbnail must stay charged");
    Ok(())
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
    let miss = test_request(&path, &roots, &helper, &stats, PreviewMode::CacheOnly);
    assert!(
        matches!(miss,Err(ref e) if e.to_string()=="cache_miss"),
        "cold hover must report a cache miss"
    );
    assert_eq!(stats.helper_launches.load(Ordering::Relaxed), 0, "cold hover launched helper");
    let raster = request(&path, &roots, &helper, &stats)?;
    let source = fingerprint(&std::fs::metadata(&path)?);
    let cached =
        super::super::inspector::inspect(io::empty(), source, false, &CancellationToken::new())?;
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&cached)?["pixels"],
        "48 × 48",
        "missing dimensions after real decoder"
    );
    assert_eq!(
        test_request(&path, &roots, &helper, &stats, PreviewMode::CacheOnly)?,
        raster,
        "warm hover differs"
    );
    assert_eq!(stats.source_generations.load(Ordering::Relaxed), 1, "hover decoded source again");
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
fn normal_reply_requires_complete_png_before_cache_write() {
    let png = png_1x1();
    assert!(reply::valid_normal(&png, (1, 1)), "fixture should be valid");
    assert!(!reply::valid_normal(&png[..33], (1, 1)), "accepted header only");
    let mut wide = PNG.to_vec();
    push_png_chunk(&mut wide, b"IHDR", &[0, 0, 0, 129, 0, 0, 0, 1, 8, 6, 0, 0, 0]);
    wide.extend_from_slice(&png[33..]);
    assert!(!reply::valid_normal(&wide, (256, 256)), "normal class exceeded 128 pixels");
}

#[test]
fn l2_codec_selection_produces_real_webp_lossless_and_lossy()
-> Result<(), Box<dyn std::error::Error>> {
    let png = png_1x1();
    let cancel = CancellationToken::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    let lossless = encode_l2("webp", true, &png, &cancel, deadline).ok_or("webp lossless")?;
    let lossy = encode_l2("webp", false, &png, &cancel, deadline).ok_or("webp lossy")?;
    assert_eq!(lossless.get(..4), Some(b"RIFF".as_slice()), "lossless output must be a RIFF file");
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
    assert!(encode_l2("png", false, &png, &cancel, deadline).is_none(), "unknown codec encoded");
    Ok(())
}

#[test]
fn legacy_private_png_migrates_to_webp_on_cache_hit() -> Result<(), Box<dyn std::error::Error>> {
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
        let session = private.private_session(1024, DISK_BYTES)?.ok_or("private session busy")?;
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
    hics_fm_test_fs::assert_absent!(&roots.1, "zero-byte source writes no private failure cache");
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
        CacheContext {
            mode: PreviewMode::Thumbnail,
            roots: Some(&roots),
            stats: &stats,
            config: None,
        },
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
fn inaccessible_cache_still_returns_memory_thumbnail() -> Result<(), Box<dyn std::error::Error>> {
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
    assert_eq!(request(&path, &roots, &helper, &stats)?, request(&path, &roots, &helper, &stats)?);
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
fn text_and_svg_sources_publish_lossless_webp_and_png_tms() -> Result<(), Box<dyn std::error::Error>>
{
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
        let tms =
            std::fs::read(ThumbnailCache::new(&roots.0).path_for(SizeClass::Large, uri.as_str()))?;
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
fn foreign_failure_blocks_generation_and_live_ttl_retries() -> Result<(), Box<dyn std::error::Error>>
{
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
    assert!(
        test_request(&path, &roots, &helper, &stats, PreviewMode::RefreshThumbnail).is_err(),
        "refresh must honor an unexpired foreign failure"
    );
    assert_eq!(
        stats.source_generations.load(Ordering::Relaxed),
        0,
        "neither automatic nor manual requests may bypass the foreign failure"
    );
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

fn adler32(bytes: &[u8]) -> u32 {
    let mut a = 1_u32;
    let mut b = 0_u32;
    for byte in bytes {
        a = (a + u32::from(*byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}
fn png_64x64() -> Vec<u8> {
    const WIDTH: u32 = 64;
    const HEIGHT: u32 = 64;
    let mut raw = Vec::new();
    for y in 0..HEIGHT {
        raw.push(0);
        for x in 0..WIDTH {
            raw.extend_from_slice(&[
                u8::try_from(x * 4).unwrap_or(0),
                u8::try_from(y * 4).unwrap_or(0),
                u8::try_from((x + y) * 2).unwrap_or(0),
            ]);
        }
    }
    let length = u16::try_from(raw.len()).unwrap_or(0);
    let mut idat = vec![0x78, 0x01, 0x01];
    idat.extend_from_slice(&length.to_le_bytes());
    idat.extend_from_slice(&(!length).to_le_bytes());
    idat.extend_from_slice(&raw);
    idat.extend_from_slice(&adler32(&raw).to_be_bytes());
    let mut header = Vec::new();
    header.extend_from_slice(&WIDTH.to_be_bytes());
    header.extend_from_slice(&HEIGHT.to_be_bytes());
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    push_png_chunk(&mut out, b"IHDR", &header);
    push_png_chunk(&mut out, b"IDAT", &idat);
    push_png_chunk(&mut out, b"IEND", &[]);
    out
}

#[test]
fn l2_codec_selection_produces_real_avif_containers() -> Result<(), Box<dyn std::error::Error>> {
    let png = png_64x64();
    assert_eq!(dimensions(&png), Some((64, 64)), "AVIF fixture is not a 64x64 PNG");
    let cancel = CancellationToken::new();
    for lossless in [true, false] {
        let deadline = Instant::now() + Duration::from_secs(15);
        let bytes = encode_l2("avif", lossless, &png, &cancel, deadline)
            .ok_or_else(|| format!("AVIF encoder returned no bytes, lossless={lossless}"))?;
        assert!(
            ThumbnailCache::l2_container_matches("avif", &bytes),
            "lossless={lossless}: output is not an AVIF container"
        );
        assert_eq!(
            bytes.get(4..8),
            Some(b"ftyp".as_slice()),
            "lossless={lossless}: AVIF output has no ftyp box"
        );
        assert!(
            bytes.get(8..12).is_some_and(|brand| brand == b"avif" || brand == b"avis"),
            "lossless={lossless}: unexpected ftyp major brand {:?}",
            bytes.get(8..12)
        );
        let box_size = bytes
            .get(..4)
            .and_then(|raw| <[u8; 4]>::try_from(raw).ok())
            .map(u32::from_be_bytes)
            .and_then(|size| usize::try_from(size).ok());
        assert!(
            box_size.is_some_and(|size| (16..=bytes.len()).contains(&size)),
            "lossless={lossless}: invalid ftyp box size {box_size:?} for {} bytes",
            bytes.len()
        );
        assert!(
            !ThumbnailCache::l2_container_matches("webp", &bytes),
            "lossless={lossless}: AVIF bytes were accepted as WebP"
        );
    }
    Ok(())
}
