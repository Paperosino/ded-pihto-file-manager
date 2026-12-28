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
