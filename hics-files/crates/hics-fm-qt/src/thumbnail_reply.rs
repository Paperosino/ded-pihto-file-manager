//! Parse the two thumbnail classes without decoding pixels in the application.
use super::{MAX_THUMB_OUTPUT, valid_png_header};
pub(super) fn dimensions(png: &[u8]) -> Option<(u32, u32)> {
    if !valid_png_header(png) {
        return None;
    }
    Some((
        u32::from_be_bytes(png.get(16..20)?.try_into().ok()?),
        u32::from_be_bytes(png.get(20..24)?.try_into().ok()?),
    ))
}
pub(super) fn fits_source(png: &[u8], source: (u32, u32)) -> bool {
    dimensions(png).is_some_and(|(width, height)| {
        width <= 256
            && height <= 256
            && width.max(height) <= source.0.max(source.1)
            && width.min(height) <= source.0.min(source.1)
    })
}
pub(super) fn split_normal(bytes: &[u8]) -> Result<(Option<&[u8]>, &[u8]), &'static str> {
    let Some(body) = bytes.strip_prefix(b"N:") else { return Ok((None, bytes)) };
    let end = body.iter().take(7).position(|b| *b == b'\n').ok_or("invalid_reply")?;
    let length = std::str::from_utf8(body.get(..end).ok_or("invalid_reply")?)
        .ok()
        .and_then(|n| n.parse::<usize>().ok())
        .filter(|n| (1..=MAX_THUMB_OUTPUT).contains(n))
        .ok_or("invalid_reply")?;
    let (normal, rest) = body
        .get(end + 1..)
        .ok_or("invalid_reply")?
        .split_at_checked(length)
        .ok_or("invalid_reply")?;
    Ok((Some(normal), rest))
}
pub(super) fn source_reply(payload: &[u8]) -> Result<((u32, u32), &[u8]), &'static str> {
    let end = payload.iter().position(|byte| *byte == b'\n').ok_or("invalid_reply")?;
    if end > 32 {
        return Err("invalid_reply");
    }
    let header = std::str::from_utf8(payload.get(..end).ok_or("invalid_reply")?)
        .map_err(|_| "invalid_reply")?;
    let (width, height) =
        header.strip_prefix("D:").and_then(|text| text.split_once(':')).ok_or("invalid_reply")?;
    let source = (
        width.parse::<u32>().map_err(|_| "invalid_reply")?,
        height.parse::<u32>().map_err(|_| "invalid_reply")?,
    );
    if source.0 == 0 || source.1 == 0 || u64::from(source.0) * u64::from(source.1) > 128_000_000 {
        return Err("invalid_reply");
    }
    Ok((source, payload.get(end + 1..).ok_or("invalid_reply")?))
}

pub(super) fn valid_normal(png: &[u8], source: (u32, u32)) -> bool {
    dimensions(png).is_some_and(|(w, h)| w.max(h) <= 128)
        && fits_source(png, source)
        && hics_fm_backend_local::valid_preview_png(png)
}
