//! Bounded, signature-based dimensions for the optional list column.
//! No decompression, embedded thumbnails, orientation transforms or external codecs.
use std::{fs::File, os::unix::fs::FileExt};

fn word(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}
fn short(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from(u16::from_be_bytes(b.get(i..i + 2)?.try_into().ok()?)))
}
fn le(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}
fn be(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

pub(crate) fn read(file: &File) -> Option<(u32, u32)> {
    let mut prefix = [0; 128];
    let n = file.read_at(&mut prefix, 0).ok()?;
    let b = prefix.get(..n)?;
    let first = parse(b);
    if first.is_some() {
        return first;
    }
    // Larger headers are exceptional. Cap both file reads and parsing at 64 KiB.
    if n == prefix.len()
        && matches!(
            b,
            [0xff, 0xd8, ..] | [b'P', b'6', ..] | [b'I', b'I', 42, 0, ..] | [b'M', b'M', 0, 42, ..]
        )
    {
        let mut data = vec![0; 65536];
        let (header, tail) = data.split_at_mut_checked(n)?;
        header.copy_from_slice(b);
        let extra = file.read_at(tail, 128).ok()?;
        return parse(data.get(..n.checked_add(extra)?)?);
    }
    None
}

fn parse(b: &[u8]) -> Option<(u32, u32)> {
    let (w, h) = match b {
        _ if b.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") => (be(b, 16)?, be(b, 20)?),
        _ if b.starts_with(b"GIF89a") || b.starts_with(b"GIF87a") => {
            (word(b, 6)?.into(), word(b, 8)?.into())
        },
        [0xff, 0xd8, ..] => jpeg(b)?,
        [b'B', b'M', ..] if word(b, 26)? == 1 && matches!(le(b, 14)?, 40 | 52 | 56 | 108 | 124) => {
            let width = le(b, 18)?;
            let height = i32::from_le_bytes(b.get(22..26)?.try_into().ok()?).unsigned_abs();
            if width > i32::MAX.unsigned_abs() || height > i32::MAX.unsigned_abs() {
                return None;
            }
            (width, height)
        },
        _ if b.starts_with(b"RIFF") && b.get(8..12)? == b"WEBP" => webp(b)?,
        _ if b.starts_with(b"8BPS") && matches!(short(b, 4)?, 1 | 2) && b.get(6..12)? == [0; 6] => {
            (be(b, 18)?, be(b, 14)?)
        },
        _ if b.starts_with(b"qoif") && matches!(b.get(12)?, 3 | 4) && *b.get(13)? <= 1 => {
            (be(b, 4)?, be(b, 8)?)
        },
        _ if b.starts_with(b"DDS ") && le(b, 4)? == 124 => (le(b, 16)?, le(b, 12)?),
        [0, 0, 1, 0, ..]
            if b.len() >= 22 && word(b, 4)? > 0 && le(b, 14)? > 0 && le(b, 18)? >= 22 =>
        {
            let side = |n: u8| if n == 0 { 256 } else { u32::from(n) };
            (side(*b.get(6)?), side(*b.get(7)?))
        },
        [10, 0 | 2 | 3 | 4 | 5, 1, 1 | 2 | 4 | 8, ..]
            if b.len() >= 128 && *b.get(64)? == 0 && (1..=4).contains(b.get(65)?) =>
        {
            let span = |i| Some(u32::from(word(b, i + 4)?.checked_sub(word(b, i)?)?) + 1);
            (span(4)?, span(6)?)
        },
        [b'P', b'6', space, ..] if space.is_ascii_whitespace() => ppm(b.get(2..)?)?,
        [b'I', b'I', 42, 0, ..] | [b'M', b'M', 0, 42, ..] => tiff(b)?,
        _ => return None,
    };
    (w != 0 && h != 0).then_some((w, h))
}

fn webp(b: &[u8]) -> Option<(u32, u32)> {
    match b.get(12..16)? {
        b"VP8X" if le(b, 16)? == 10 => {
            let side = |i| Some(1 + u32::from(word(b, i)?) + (u32::from(*b.get(i + 2)?) << 16));
            Some((side(24)?, side(27)?))
        },
        b"VP8L" if le(b, 16)? >= 5 && *b.get(20)? == 0x2f => {
            let bits = le(b, 21)?;
            Some((1 + (bits & 0x3fff), 1 + ((bits >> 14) & 0x3fff)))
        },
        b"VP8 " if le(b, 16)? >= 10 && b.get(23..26)? == [0x9d, 1, 0x2a] => {
            Some(((word(b, 26)? & 0x3fff).into(), (word(b, 28)? & 0x3fff).into()))
        },
        _ => None,
    }
}

fn jpeg(mut b: &[u8]) -> Option<(u32, u32)> {
    b = b.get(2..)?;
    while b.first() == Some(&0xff) {
        let marker = b.iter().position(|v| *v != 0xff)?;
        let tag = *b.get(marker)?;
        b = b.get(marker + 1..)?;
        if matches!(tag, 0 | 0xd8..=0xda) {
            return None;
        }
        if matches!(tag, 1 | 0xd0..=0xd7) {
            continue;
        }
        let size = usize::try_from(short(b, 0)?).ok()?;
        if size < 2 {
            return None;
        }
        let segment = b.get(..size)?;
        if matches!(tag,0xc0..=0xc3|0xc5..=0xc7|0xc9..=0xcb|0xcd..=0xcf) {
            if size != 8 + 3 * usize::from(*segment.get(7)?) || size < 11 {
                return None;
            }
            return Some((short(segment, 5)?, short(segment, 3)?));
        }
        b = b.get(size..)?;
    }
    None
}

fn ppm(mut b: &[u8]) -> Option<(u32, u32)> {
    let mut number = || {
        b = b.trim_ascii_start();
        while b.first() == Some(&b'#') {
            b = b.get(b.iter().position(|v| *v == b'\n')?..)?.trim_ascii_start();
        }
        let end = b.iter().position(u8::is_ascii_whitespace)?;
        let token = b.get(..end)?;
        b = b.get(end..)?;
        token
            .iter()
            .all(u8::is_ascii_digit)
            .then(|| std::str::from_utf8(token).ok()?.parse::<u32>().ok())?
    };
    let pair = (number()?, number()?);
    (1..=65535).contains(&number()?).then_some(pair)
}

fn tiff(b: &[u8]) -> Option<(u32, u32)> {
    let little = b.first() == Some(&b'I');
    let u16_at = |i| if little { word(b, i).map(u32::from) } else { short(b, i) };
    let u32_at = if little { le } else { be };
    let start = usize::try_from(u32_at(b, 4)?).ok()?;
    if !(8..b.len()).contains(&start) {
        return None;
    }
    let count = usize::try_from(u16_at(start)?).ok()?;
    let mut sides = [0; 2];
    for i in 0..count {
        let at = start + 2 + i * 12;
        let key = u16_at(at)?;
        if matches!(key, 256 | 257) && u32_at(b, at + 4)? == 1 {
            *sides.get_mut(usize::from(key == 257))? = match u16_at(at + 2)? {
                3 => u16_at(at + 8)?,
                4 => u32_at(b, at + 8)?,
                _ => return None,
            };
            if !sides.contains(&0) {
                let [width, height] = sides;
                return Some((width, height));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn bounded_header_rejects_bad_offsets_and_truncated_frames() -> std::io::Result<()> {
        for bytes in [
            b"II*\0\xff\xff\xff\xff".as_slice(),
            b"MM\0*\0\0\0\x08\xff\xff",
            b"P6\n# unfinished",
            b"P6 3 0 255\n",
            b"\xff\xd8\xff\xe0\0\x01",
            b"\xff\xd8\xff\xff",
            b"\xff\xd8\xff\xda\xff\xc0",
            b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0",
        ] {
            assert_eq!(parse(bytes), None, "malformed header {bytes:?}");
        }
        let mut file = tempfile::tempfile()?;
        file.write_all(b"P6\n#")?;
        file.write_all(&vec![b'a'; 65536])?;
        file.write_all(b"\n10 20 255\n")?;
        assert_eq!(read(&file), None);
        Ok(())
    }

    #[test]
    fn secondary_headers_and_endianness() {
        assert_eq!(parse(b"P6\n# comment\n24 7\n255\n"), Some((24, 7)));
        let big=b"MM\0*\0\0\0\x08\0\x02\x01\0\0\x03\0\0\0\x01\0\x19\0\0\x01\x01\0\x04\0\0\0\x01\0\0\0\x07";
        assert_eq!(parse(big), Some((25, 7)));
        let progressive = b"\xff\xd8\xff\xe1\0\x05abc\xff\xc2\0\x0b\x08\0\x03\0\x0a\x01\x01\x11\0";
        for end in 0..progressive.len() {
            assert_eq!(parse(&progressive[..end]), None, "truncated SOF at {end}");
        }
        assert_eq!(parse(progressive), Some((10, 3)));
        assert_eq!(
            parse(b"RIFF\x16\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0\x09\0\0\x03\0\0"),
            Some((10, 4))
        );
        assert_eq!(parse(b"RIFF\x12\0\0\0WEBPVP8L\x05\0\0\0\x2f\x09\xc0\0\0"), Some((10, 4)));
    }
}
