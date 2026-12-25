//! tests module for thumbnails.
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
    let miss = cache.read(SizeClass::Normal, "file:///a.png", &meta("file:///a.png", 200, 50))?;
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
    for changed in [meta(uri, 101, 50), meta(uri, 100, 51), meta("file:///other.png", 100, 50)] {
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
