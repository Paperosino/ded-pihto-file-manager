//! Selection-only metadata. Cache keys include source identity and both nanosecond stamps.
use super::*;
use std::collections::BTreeMap;
use std::sync::Mutex;
const LIMIT: usize = 256 * 1024;
type Dimensions = (u32, u32);
static INDEX: Mutex<BTreeMap<Fingerprint, Dimensions>> = Mutex::new(BTreeMap::new());
pub(super) fn remember(id: Fingerprint, size: Dimensions) {
    if let Ok(mut map) = INDEX.lock() {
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

pub(super) fn inspect(
    mut source: impl Read,
    id: Fingerprint,
    gps: bool,
    cancel: &CancellationToken,
) -> Result<String, &'static str> {
    if cancel.is_cancelled() {
        return Err("cancelled");
    }
    let mut dimensions = INDEX.lock().ok().and_then(|map| map.get(&id).copied());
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
        if dimensions.is_none() {
            dimensions = size(bytes).filter(|(w, h)| *w > 0 && *h > 0);
            if let Some(pair) = dimensions {
                remember(id, pair);
            }
        }
        if gps {
            coordinates = exif(bytes).and_then(|t| t.gps());
        }
    }
    Ok(serde_json::json!({"pixels":dimensions.map(|(w,h)|format!("{w} × {h}")),"gps":coordinates})
        .to_string())
}

fn segments(bytes: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    let mut rest = bytes.strip_prefix(&[255, 216]).unwrap_or_default();
    std::iter::from_fn(move || {
        let [255, marker, hi, lo, ..] = rest else { return None };
        if matches!(*marker, 0xda | 0xd9) {
            return None;
        }
        let end = 2 + usize::from(u16::from_be_bytes([*hi, *lo]));
        let data = rest.get(4..end)?;
        rest = rest.get(end..)?;
        Some((*marker, data))
    })
}
fn size(b: &[u8]) -> Option<Dimensions> {
    if b.starts_with(PNG) && b.get(12..16) == Some(b"IHDR") {
        return Some((
            u32::from_be_bytes(b.get(16..20)?.try_into().ok()?),
            u32::from_be_bytes(b.get(20..24)?.try_into().ok()?),
        ));
    }
    if b.starts_with(b"BM") {
        return Some((
            u32::from_le_bytes(b.get(18..22)?.try_into().ok()?),
            i32::from_le_bytes(b.get(22..26)?.try_into().ok()?).unsigned_abs(),
        ));
    }
    let (_, d) = segments(b).find(|(tag, _)| matches!(tag, 0xc0..=0xc3))?;
    Some((
        u32::from(u16::from_be_bytes(d.get(3..5)?.try_into().ok()?)),
        u32::from(u16::from_be_bytes(d.get(1..3)?.try_into().ok()?)),
    ))
}

struct Tiff<'a>(&'a [u8], bool);
fn exif(bytes: &[u8]) -> Option<Tiff<'_>> {
    let data = segments(bytes)
        .find_map(|(tag, d)| if tag == 225 { d.strip_prefix(b"Exif\0\0") } else { None })?;
    match data.get(..4)? {
        b"II*\0" => Some(Tiff(data, true)),
        b"MM\0*" => Some(Tiff(data, false)),
        _ => None,
    }
}
impl Tiff<'_> {
    fn short(&self, i: usize) -> Option<u16> {
        let a = self.0.get(i..)?.get(..2)?.try_into().ok()?;
        Some(if self.1 { u16::from_le_bytes(a) } else { u16::from_be_bytes(a) })
    }
    fn long(&self, i: usize) -> Option<u32> {
        let a = self.0.get(i..)?.get(..4)?.try_into().ok()?;
        Some(if self.1 { u32::from_le_bytes(a) } else { u32::from_be_bytes(a) })
    }
    fn offset(&self, i: usize) -> Option<usize> {
        usize::try_from(self.long(i)?).ok().filter(|n| *n < self.0.len())
    }
    fn field(&self, base: usize, tag: u16, kind: u16, n: u32) -> Option<usize> {
        for k in 0..usize::from(self.short(base)?) {
            let i = base + 2 + k * 12;
            if self.short(i)? == tag && self.short(i + 2)? == kind && self.long(i + 4)? == n {
                return Some(i + 8);
            }
        }
        None
    }
    fn coordinate(&self, base: usize, tag: u16, signs: [u8; 2], max: f64) -> Option<f64> {
        let sign = *self.0.get(self.field(base, tag, 2, 2)?)?;
        let offset = self.offset(self.field(base, tag + 1, 5, 3)?)?;
        let mut value = 0.;
        for (k, scale) in [1., 60., 3600.].into_iter().enumerate() {
            let pos = offset + k * 8;
            let part = f64::from(self.long(pos)?) / f64::from(self.long(pos + 4)?);
            if !part.is_finite() || (k > 0 && part >= 60.) {
                return None;
            }
            value += part / scale;
        }
        if value > max {
            return None;
        }
        let [positive, negative] = signs;
        if sign == positive {
            Some(value)
        } else if sign == negative {
            Some(-value)
        } else {
            None
        }
    }
    fn gps(&self) -> Option<String> {
        let base = self.offset(self.field(self.offset(4)?, 0x8825, 4, 1)?)?;
        Some(format!(
            "{:.6}, {:.6}",
            self.coordinate(base, 1, *b"NS", 90.)?,
            self.coordinate(base, 3, *b"EW", 180.)?
        ))
    }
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
            assert_eq!(exif(&jpeg[..i]).and_then(|v| v.gps()), None);
        }
        Ok(())
    }
}
