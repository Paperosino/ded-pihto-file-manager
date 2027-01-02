//! Linked only into the isolated preview process.
use std::io::{Read, Write};
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
type Dimensions = (u32, u32);

struct Tiff<'a>(&'a [u8], bool);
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

// SAFETY: this unique symbol takes a scalar only. No addresses cross the ABI.
#[unsafe(no_mangle)]
pub extern "C" fn hics_preview_facts(gps: u8) -> i32 {
    let mut data = Vec::new();
    if std::io::stdin().take(262145).read_to_end(&mut data).is_err() || data.len() > 262144 {
        return 121;
    }
    if gps == 3 {
        let flags = exif(&data)
            .and_then(|t| {
                let base = t.offset(4)?;
                let has = |tag| t.ascii(base, tag).is_some_and(|s| !s.is_empty());
                Some(
                    u8::from(t.field(base, 0x8825, 4, 1).is_some())
                        | (u8::from(has(0x013b)) << 1)
                        | (u8::from(has(0x010f) || has(0x0110)) << 2),
                )
            })
            .unwrap_or(0);
        // The C++ host does not run Rust's stdout shutdown hook.
        let mut out = std::io::stdout().lock();
        let (mut width, mut height) = size(&data).unwrap_or_default();
        let orientation = exif(&data).and_then(|t| t.short(t.field(t.offset(4)?, 0x112, 3, 1)?));
        if matches!(orientation, Some(5..=8)) {
            std::mem::swap(&mut width, &mut height);
        }
        let mut reply = vec![b'0' + flags];
        reply.extend(width.to_be_bytes());
        reply.extend(height.to_be_bytes());
        return if out.write_all(&reply).and_then(|()| out.flush()).is_ok() { 0 } else { 121 };
    }
    if gps == 2 {
        return rename_facts(&data);
    }
    let (w, h) = size(&data).unwrap_or_default();
    let point = if gps == 1 { exif(&data).and_then(|v| v.gps()) } else { None };
    if write!(std::io::stdout().lock(), "{w} {h} {}\n", point.unwrap_or_default()).is_err() {
        121
    } else {
        0
    }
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
    fn ascii(&self, base: usize, tag: u16) -> Option<&str> {
        for k in 0..usize::from(self.short(base)?) {
            let at = base + 2 + k * 12;
            if self.short(at)? != tag || self.short(at + 2)? != 2 {
                continue;
            }
            let n = usize::try_from(self.long(at + 4)?).ok().filter(|n| (1..=512).contains(n))?;
            let start = if n <= 4 { at + 8 } else { self.offset(at + 8)? };
            return std::str::from_utf8(self.0.get(start..start + n)?)
                .ok()
                .map(|s| s.trim_end_matches(char::from(0)).trim());
        }
        None
    }
    fn capture(&self, base: usize) -> Option<String> {
        let sub = self.offset(self.field(base, 0x8769, 4, 1)?)?;
        let date = self.ascii(sub, 0x9003)?.get(..10)?;
        if !date
            .bytes()
            .enumerate()
            .all(|(i, b)| if matches!(i, 4 | 7) { b == b':' } else { b.is_ascii_digit() })
        {
            return None;
        }
        let y = date.get(..4)?.parse::<u32>().ok()?;
        let m = date.get(5..7)?.parse::<u32>().ok()?;
        let d = date.get(8..)?.parse::<u32>().ok()?;
        let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
        let days = match m {
            2 => 28 + u32::from(leap),
            4 | 6 | 9 | 11 => 30,
            1..=12 => 31,
            _ => return None,
        };
        (y > 0 && d > 0 && d <= days).then(|| date.replace(':', "-"))
    }
}
fn frame_size(bytes: &[u8], sync: bool) -> Option<usize> {
    let value = u32::from_be_bytes(bytes.try_into().ok()?);
    if !sync {
        return usize::try_from(value).ok();
    }
    if value & 0x80808080 != 0 {
        return None;
    }
    Some(bytes.iter().fold(0usize, |n, b| n * 128 + usize::from(*b)))
}
fn tag_text(raw: &[u8]) -> Option<String> {
    let (encoding, bytes) = raw.split_first()?;
    if bytes.len() > 2048 {
        return None;
    }
    let text = match encoding {
        0 => bytes.iter().copied().map(char::from).collect(),
        3 => std::str::from_utf8(bytes).ok()?.to_owned(),
        1 | 2 => {
            let (le, data) = match (*encoding, bytes) {
                (1, [255, 254, rest @ ..]) => (true, rest),
                (1, [254, 255, rest @ ..]) => (false, rest),
                (2, rest) => (false, rest),
                _ => return None,
            };
            if data.len() % 2 != 0 {
                return None;
            }
            let words = data.chunks_exact(2).map(|p| {
                if le { u16::from_le_bytes([p[0], p[1]]) } else { u16::from_be_bytes([p[0], p[1]]) }
            });
            char::decode_utf16(words).collect::<Result<String, _>>().ok()?
        },
        _ => return None,
    };
    Some(text.split(char::from(0)).next()?.trim().to_owned())
}
fn audio(data: &[u8]) -> Option<(String, String)> {
    let [b'I', b'D', b'3', version @ (3 | 4), _, flags, rest @ ..] = data else {
        return None;
    };
    if flags & 0xc0 != 0 {
        return None;
    }
    let len = frame_size(rest.get(..4)?, true)?;
    let mut frames = rest.get(4..)?;
    frames = frames.get(..len).unwrap_or(frames);
    let mut track = String::new();
    let mut artist = String::new();
    while let Some(header) = frames.get(..10) {
        let Some(size) = frame_size(header.get(4..8)?, *version == 4) else {
            break;
        };
        if size == 0 {
            break;
        }
        let Some(frame) = frames.get(10..10 + size) else {
            break;
        };
        frames = frames.get(10 + size..)?;
        if header.get(9) != Some(&0) {
            continue;
        }
        match header.get(..4)? {
            b"TRCK" => {
                if let Some(value) = tag_text(frame) {
                    let number = value.split('/').next()?.trim();
                    if number.bytes().all(|b| b.is_ascii_digit()) {
                        track = number.to_owned();
                    }
                }
            },
            b"TPE1" => artist = tag_text(frame).unwrap_or_default(),
            _ => {},
        }
        if !track.is_empty() && !artist.is_empty() {
            break;
        }
    }
    Some((track, artist))
}
fn rename_facts(data: &[u8]) -> i32 {
    let mut fields = Default::default();
    if let Some(tiff) = exif(data)
        && let Some(base) = tiff.offset(4)
    {
        fields = (
            tiff.capture(base).unwrap_or_default(),
            tiff.ascii(base, 0x0110).unwrap_or_default().to_owned(),
        );
    }
    let (track, artist) = audio(data).unwrap_or_default();
    let mut out = std::io::stdout().lock();
    for field in [fields.0, fields.1, track, artist] {
        let text =
            if field.len() > 512 || field.chars().any(char::is_control) { "" } else { &field };
        if writeln!(out, "{text}").is_err() {
            return 121;
        }
    }
    0
}
