use super::*;

pub(super) fn crc32(bytes: &[u8]) -> u32 {
    const CRC: crc::Crc<u32> = crc::Crc::<u32>::new(&crc::CRC_32_ISO_HDLC);
    CRC.checksum(bytes)
}
pub(super) fn crc32_bytes<'a>(bytes: impl Iterator<Item = &'a u8>) -> u32 {
    let mut crc = !0u32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

// Structural validation only. IDAT raster data must still be decoded by the sandbox helper.
pub(super) fn png_fields(bytes: &[u8]) -> Option<Vec<(&str, &str)>> {
    inspect(bytes, false)
}

/// Check the fixed PNG envelope returned by the sandbox without inflating IDAT.
/// Shared TMS cache metadata and dimensions have a separate, unchanged policy.
pub fn valid_preview_png(bytes: &[u8]) -> bool {
    inspect(bytes, true).is_some()
}

fn inspect(bytes: &[u8], preview: bool) -> Option<Vec<(&str, &str)>> {
    let (max_bytes, max_width, max_height) =
        if preview { (32 * 1024 * 1024, 1600, 1200) } else { (MAX_PNG_BYTES, 1024, 1024) };
    if bytes.len() > max_bytes || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    let mut offset = 8usize;
    let mut ihdr = false;
    let mut idat = false;
    let mut idat_ended = false;
    let mut image_bytes = 0usize;
    let mut palette = false;
    let mut color = 0;
    let mut fields = Vec::new();
    while offset < bytes.len() {
        let length = u32::from_be_bytes(bytes.get(offset..offset.checked_add(4)?)?.try_into().ok()?)
            as usize;
        let start = offset.checked_add(8)?;
        let end = start.checked_add(length)?;
        let kind = bytes.get(offset + 4..start)?;
        let data = bytes.get(start..end)?;
        let next = end.checked_add(4)?;
        let expected = u32::from_be_bytes(bytes.get(end..next)?.try_into().ok()?);
        if crc32(bytes.get(offset + 4..end)?) != expected
            || !kind.iter().all(u8::is_ascii_alphabetic)
        {
            return None;
        }
        // Raster replies must not smuggle text, animation frames or unknown extensions.
        if preview
            && !matches!(
                kind,
                b"IHDR" | b"IDAT" | b"IEND" | b"pHYs" | b"iCCP" | b"sRGB" | b"gAMA" | b"cHRM"
            )
        {
            return None;
        }
        if !ihdr && kind != b"IHDR" {
            return None;
        }
        match kind {
            b"IHDR" => {
                if ihdr || length != 13 {
                    return None;
                }
                let [a, b, c, d, e, f, g, h, depth, color_type, 0, 0, interlace] = *data else {
                    return None;
                };
                let width = u32::from_be_bytes([a, b, c, d]);
                let height = u32::from_be_bytes([e, f, g, h]);
                if width == 0
                    || height == 0
                    || width > max_width
                    || height > max_height
                    || interlace > 1
                {
                    return None;
                }
                if preview && (depth != 8 || !matches!(color_type, 2 | 6) || interlace != 0) {
                    return None;
                }
                let valid = match color_type {
                    0 => matches!(depth, 1 | 2 | 4 | 8 | 16),
                    2 | 4 | 6 => matches!(depth, 8 | 16),
                    3 => matches!(depth, 1 | 2 | 4 | 8),
                    _ => false,
                };
                if !valid {
                    return None;
                }
                color = color_type;
                ihdr = true;
            },
            b"IDAT" => {
                if idat_ended || (color == 3 && !palette) {
                    return None;
                }
                idat = true;
                image_bytes = image_bytes.checked_add(length)?;
            },
            b"IEND" => {
                return (length == 0 && idat && image_bytes > 0 && next == bytes.len())
                    .then_some(fields);
            },
            b"tEXt" => {
                let split = data.iter().position(|byte| *byte == 0)?;
                if split == 0 || split > 79 || fields.len() >= 128 {
                    return None;
                }
                let key = std::str::from_utf8(data.get(..split)?).ok()?;
                let value = std::str::from_utf8(data.get(split + 1..)?).ok()?;
                if value.contains('\0') || fields.iter().any(|(old, _)| old == &key) {
                    return None;
                }
                fields.push((key, value));
            },
            b"PLTE" => {
                if palette
                    || idat
                    || matches!(color, 0 | 4)
                    || length == 0
                    || !length.is_multiple_of(3)
                    || length > 768
                {
                    return None;
                }
                palette = true;
            },
            _ => {
                if kind.first()?.is_ascii_uppercase() {
                    return None;
                }
            },
        }
        if idat && kind != b"IDAT" {
            idat_ended = true;
        }
        offset = next;
    }
    None
}

/// Whether a PNG file's metadata is stale, given the source's current facts.
#[must_use]
pub fn is_stale(meta: &ThumbnailMeta, uri: &str, mtime: i64, size: u64) -> bool {
    meta.uri != uri || meta.mtime != mtime || meta.size.is_some_and(|stored| stored != size)
}

/// Extract thumbnail metadata from a PNG's `tEXt` chunks.
///
/// Only the fields the specification requires are read; a file whose chunks cannot be
/// walked yields nothing, which the caller treats as stale. Implementing the walk here
/// instead of a full PNG decoder keeps the reader honest about what it actually verifies.
#[must_use]
pub fn parse_metadata(bytes: &[u8]) -> Option<ThumbnailMeta> {
    let fields = png_fields(bytes)?;
    let field = |key| fields.iter().find(|(name, _)| *name == key).map(|(_, value)| *value);
    let number = |value: &str| {
        !value.is_empty()
            && value.bytes().all(|b| b.is_ascii_digit())
            && (value == "0" || !value.starts_with('0'))
    };
    let mtime = field("Thumb::MTime")?;
    let size = field("Thumb::Size");
    if !number(mtime) || size.is_some_and(|value| !number(value)) {
        return None;
    }
    Some(ThumbnailMeta {
        uri: field("Thumb::URI")?.to_owned(),
        mtime: mtime.parse().ok()?,
        size: size.map(str::parse).transpose().ok()?,
        mime_type: field("Thumb::Mimetype").unwrap_or_default().to_owned(),
    })
}
