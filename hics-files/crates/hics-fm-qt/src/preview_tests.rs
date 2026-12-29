//! tests module for preview.
use super::*;

const SVG_NS: &str = concat!("http:", "//www.w3.org/2000/svg");
use std::os::unix::fs::PermissionsExt;
#[test]
fn protocol_checks_content_limits_and_never_loads_a_path() -> Result<(), Box<dyn std::error::Error>>
{
    assert_eq!(
        parse_reply(b"T0\nsecond file".to_vec()),
        Ok(Prepared::Text { text: "second file".into(), truncated: false })
    );
    assert_eq!(
        parse_reply(b"T1\nline one\n".to_vec()),
        Ok(Prepared::Text { text: "line one\n".into(), truncated: true })
    );
    assert!(parse_reply(b"T0\n\xff".to_vec()).is_err(), "preview accepted invalid UTF-8 after T0");
    assert!(
        parse_reply(b"file:///etc/passwd".to_vec()).is_err(),
        "preview accepted a file URI as decoded data"
    );
    assert!(
        parse_reply([b"T0\n".as_slice(), &vec![b'x'; MAX_TEXT + 1]].concat()).is_err(),
        "preview exceeded MAX_TEXT"
    );
    assert!(parse_reply([b"P\n".as_slice(), PNG].concat()).is_err(), "invalid PNG reply accepted");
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
    let meta = hics_fm_backend_local::parse_metadata(&bytes).ok_or("fail file metadata missing")?;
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
        let text = payload.strip_prefix(b"T1\n").ok_or("large text preview was not truncated")?;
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
fn real_helper_denies_file_network_and_process_creation() -> Result<(), Box<dyn std::error::Error>>
{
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
    for pixel in bmp[54..].as_chunks_mut::<3>().0 {
        pixel.copy_from_slice(&[30, 80, 160]);
    }
    std::fs::write(&path, bmp)?;
    let helper = helper_path().map_err(io::Error::other)?;
    for (limit, expected) in [("307199", b"E:image_too_large\n".as_slice()), ("307200", b"P\n")] {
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
    let run = |path: &Path, arguments: &[&str]| -> Result<Vec<u8>, Box<dyn std::error::Error>> {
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
        (u32::from_be_bytes(png[16..20].try_into()?), u32::from_be_bytes(png[20..24].try_into()?)),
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
fn four_gib_media_file_is_classified_from_bounded_header() -> Result<(), Box<dyn std::error::Error>>
{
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
    assert!(!media_failure_applies("video", "", ""), "empty media source failure must be ignored");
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
