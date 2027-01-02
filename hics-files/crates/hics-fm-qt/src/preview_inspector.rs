//! Selection-only metadata. Cache keys include source identity and both nanosecond stamps.
use super::*;
use std::collections::BTreeMap;
use std::sync::Mutex;
const LIMIT: usize = 256 * 1024;
static INDEX: Mutex<BTreeMap<Fingerprint, Dimensions>> = Mutex::new(BTreeMap::new());
type Dimensions = (u32, u32);
pub(super) fn remember(id: Fingerprint, size: Dimensions) {
    {
        let mut map = crate::worker::lock(&INDEX);
        if map.len() >= 1024 {
            map.pop_first();
        }
        map.insert(id, size);
    }
}

async fn debounce(cancel: &CancellationToken) -> Result<(), &'static str> {
    tokio::select! {biased;
    _=cancel.cancelled()=>Err("cancelled"),
    _=tokio::time::sleep(Duration::from_millis(120))=>Ok(())
    }
}
pub(super) async fn query(
    uri: Uri,
    cancel: CancellationToken,
) -> Result<PreparedReply, &'static str> {
    debounce(&cancel).await?;
    tokio::task::spawn_blocking(move || {
        let path = std::ffi::OsStr::from_bytes(uri.local_bytes());
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(path)
            .map_err(|_| "read_failed")?;
        let meta = file.metadata().map_err(|_| "read_failed")?;
        if !meta.is_file() {
            return Err("not_regular");
        }
        let gps = crate::preferences::show_gps(crate::preferences::config_path().as_deref());
        let text = inspect(&file, fingerprint(&meta), gps, &cancel)?;
        if cancel.is_cancelled() || !thumbnail_runtime::source_current(&file, &uri, &meta) {
            return Err("cancelled");
        }
        Ok(PreparedReply {
            prepared: Ok(Prepared::Text { text, truncated: false }),
            isolation: String::new(),
        })
    })
    .await
    .map_err(|_| "worker_failed")?
}

fn parse_fields(body: &[u8]) -> Result<[&str; 3], &'static str> {
    let line = std::str::from_utf8(body)
        .ok()
        .filter(|v| v.len() <= 64)
        .and_then(|s| s.strip_suffix('\n'))
        .ok_or("invalid_reply")?;
    let (w, rest) = line.split_once(' ').ok_or("invalid_reply")?;
    let (h, point) = rest.split_once(' ').ok_or("invalid_reply")?;
    Ok([w, h, point])
}
pub(super) fn inspect(
    mut source: impl Read,
    id: Fingerprint,
    gps: bool,
    cancel: &CancellationToken,
) -> Result<String, &'static str> {
    if cancel.is_cancelled() {
        return Err("cancelled");
    }
    let mut dimensions = crate::worker::lock(&INDEX).get(&id).copied();
    let mut coordinates = None;
    if dimensions.is_none() || gps {
        let mut bytes = vec![0; LIMIT];
        let mut used = 0;
        while used < LIMIT {
            if cancel.is_cancelled() {
                return Err("cancelled");
            }
            let count = source
                .read(bytes.get_mut(used..(used + 8192).min(LIMIT)).ok_or("read_failed")?)
                .map_err(|_| "read_failed")?;
            if count == 0 {
                break;
            }
            used += count;
        }
        if cancel.is_cancelled() {
            return Err("cancelled");
        }
        let bytes = bytes.get(..used).ok_or("read_failed")?;
        let input =
            hics_fm_backend_local::sealed::sealed_input(bytes).map_err(|_| "read_failed")?;
        let flag = if gps { "--facts-gps" } else { "--facts" };
        let reply = run_helper_observed(
            &input,
            &helper_path()?,
            cancel,
            Instant::now() + Duration::from_secs(2),
            true,
            &[flag],
            |_| {},
        )?;
        let ("bwrap+seccomp+landlock", body) = isolation_header(&reply)? else {
            return Err("sandbox_failed");
        };
        let [w, h, point] = parse_fields(body)?;
        let parse = |s: &str| s.parse::<u32>().map_err(|_| "invalid_reply");
        let pair = (parse(w)?, parse(h)?);
        if dimensions.is_none() && pair.0 > 0 && pair.1 > 0 {
            dimensions = Some(pair);
            remember(id, pair);
        }
        if !point.is_empty() {
            let (lat, lon) = point.split_once(", ").ok_or("invalid_reply")?;
            let coordinate = |s: &str, limit: f64| {
                s.parse::<f64>().ok().filter(|n| n.abs() <= limit).ok_or("invalid_reply")
            };
            if !gps {
                return Err("invalid_reply");
            }
            coordinates =
                Some(format!("{:.6}, {:.6}", coordinate(lat, 90.)?, coordinate(lon, 180.)?));
        }
    }
    Ok(serde_json::json!({"pixels":dimensions.map(|(w,h)|format!("{w} × {h}")),"gps":coordinates})
        .to_string())
}

/// Only sealed bytes enter the existing preview sandbox. No location or GPS request.
pub(crate) fn rename_tags(
    bytes: &[u8],
    cancel: &CancellationToken,
) -> Result<hics_fm_core::RenameMetadata, &'static str> {
    if cancel.is_cancelled() || bytes.len() > LIMIT {
        return Err("cancelled");
    }
    let input = hics_fm_backend_local::sealed::sealed_input(bytes).map_err(|_| "read_failed")?;
    let deadline = Instant::now() + Duration::from_secs(2);
    if !bwrap_available(cancel, deadline)? {
        return Err("sandbox_unavailable");
    }
    let reply = run_helper_observed(
        &input,
        &helper_path()?,
        cancel,
        deadline,
        true,
        &["--rename-facts"],
        |_| {},
    )?;
    let ("bwrap+seccomp+landlock", body) = isolation_header(&reply)? else {
        return Err("sandbox_failed");
    };
    let text = std::str::from_utf8(body).map_err(|_| "invalid_reply")?;
    let mut fields = text.split_terminator('\n');
    let mut next = || {
        let value = fields.next().ok_or("invalid_reply")?;
        if value.len() > 512 || value.chars().any(char::is_control) {
            return Err("invalid_reply");
        }
        Ok((!value.is_empty()).then(|| value.to_owned()))
    };
    let result = hics_fm_core::RenameMetadata {
        taken: next()?,
        camera: next()?,
        track: next()?,
        artist: next()?,
    };
    if fields.next().is_some() {
        return Err("invalid_reply");
    }
    Ok(result)
}

/// Only presence bits leave the sandbox. Never return raw EXIF strings or coordinates.
pub(crate) fn privacy_flags(bytes: &[u8], cancel: &CancellationToken) -> Option<(i32, u32, u32)> {
    let deadline = Instant::now() + Duration::from_secs(3);
    if cancel.is_cancelled() || bytes.len() > LIMIT || !bwrap_available(cancel, deadline).ok()? {
        return None;
    }
    let input = hics_fm_backend_local::sealed::sealed_input(bytes).ok()?;
    let reply = run_helper_observed(
        &input,
        &helper_path().ok()?,
        cancel,
        deadline,
        true,
        &["--privacy-facts"],
        |_| {},
    )
    .ok()?;
    let ("bwrap+seccomp+landlock", [value @ b'0'..=b'7', rest @ ..]) =
        isolation_header(&reply).ok()?
    else {
        return None;
    };
    let flags = i32::from(*value - b'0');
    if rest.is_empty() {
        return Some((flags, 0, 0));
    }
    let (w, h) = rest.split_at_checked(4)?;
    let width = u32::from_be_bytes(w.try_into().ok()?);
    let height = u32::from_be_bytes(h.try_into().ok()?);
    if u64::from(width) * u64::from(height) > 32_000_000 {
        return Some((flags, 0, 0));
    }
    Some((flags, width, height))
}

#[cfg(test)]
mod tests {
    use super::*;
    type Test = Result<(), Box<dyn std::error::Error>>;
    const ID: Fingerprint = (0, 0, 123, 0, 0, 0, 0);
    #[tokio::test(start_paused = true)]
    async fn rapid_selection() -> Test {
        let mut tasks = Vec::new();
        let mut previous = CancellationToken::new();
        for index in 0..100 {
            previous.cancel();
            previous = CancellationToken::new();
            let token = previous.clone();
            tasks.push(tokio::spawn(async move { debounce(&token).await.map(|()| index) }));
            tokio::task::yield_now().await;
        }
        let mut reads = Vec::new();
        for task in tasks {
            if let Ok(index) = task.await? {
                reads.push(index);
            }
        }
        assert_eq!(reads, [99], "transient rows passed the metadata admission point");
        Ok(())
    }
    struct Reader<'a> {
        count: usize,
        stop: Option<&'a CancellationToken>,
    }
    impl Read for Reader<'_> {
        fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
            let n = bytes.len().min(4093);
            bytes[..n].fill(0);
            self.count += n;
            if let Some(token) = self.stop {
                token.cancel();
            }
            Ok(n)
        }
    }
    #[test]
    fn metadata_reader_stops_at_the_byte_limit_even_on_short_reads() -> Test {
        let mut reader = Reader { count: 0, stop: None };
        inspect(&mut reader, ID, true, &CancellationToken::new())?;
        assert_eq!(reader.count, 262144, "short reads crossed the metadata boundary");
        Ok(())
    }
    #[test]
    fn cancellation_prevents_a_second_read() {
        let token = CancellationToken::new();
        let mut reader = Reader { count: 0, stop: Some(&token) };
        assert_eq!(inspect(&mut reader, ID, true, &token), Err("cancelled"));
        assert_eq!(reader.count, 4093, "unnecessary second read");
    }
    #[test]
    fn gps_policy() -> Test {
        let root = tempfile::tempdir()?;
        let path = root.path().join("config.toml");
        let policy = || crate::preferences::show_gps(Some(&path));
        assert!(!policy(), "GPS must be opt-in");
        let mut data = b"II*\0\x08\0\0\0\x01\0".to_vec();
        for (tag, kind, count, value) in [
            (0x8825u16, 4u16, 1u32, 26u32),
            (1, 2, 2, 83),
            (2, 5, 3, 80),
            (3, 2, 2, 69),
            (4, 5, 3, 104),
        ] {
            if tag == 1 {
                data.extend([0, 0, 0, 0, 4, 0]);
            }
            data.extend(tag.to_le_bytes());
            data.extend(kind.to_le_bytes());
            data.extend(count.to_le_bytes());
            data.extend(value.to_le_bytes());
        }
        data.extend([0; 4]);
        for n in [51u32, 30, 0, 2, 15, 0] {
            data.extend(n.to_le_bytes());
            data.extend(1u32.to_le_bytes());
        }
        let mut jpeg = vec![255, 216, 255, 225];
        jpeg.extend(u16::try_from(data.len() + 8)?.to_be_bytes());
        jpeg.extend(b"Exif\0\0");
        jpeg.extend(data);
        let inspect_gps = || -> Result<serde_json::Value, Box<dyn std::error::Error>> {
            Ok(serde_json::from_str(&inspect(
                jpeg.as_slice(),
                ID,
                policy(),
                &CancellationToken::new(),
            )?)?)
        };
        assert_eq!(inspect_gps()?["gps"], serde_json::Value::Null);
        std::fs::write(&path, "version=1\n[meta]\nshow_gps=true\n")?;
        assert_eq!(inspect_gps()?["gps"], "-51.500000, 2.250000");
        std::fs::write(&path, "version=1\n[meta]\nshow_gps=false\n")?;
        assert_eq!(inspect_gps()?["gps"], serde_json::Value::Null);
        for i in 0..jpeg.len() {
            assert_eq!(
                inspect(&jpeg[..i], ID, true, &CancellationToken::new())?,
                r#"{"gps":null,"pixels":null}"#
            );
        }
        Ok(())
    }
}
