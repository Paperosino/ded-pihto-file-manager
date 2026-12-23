//! In-memory BMP fixtures for the real thumbnail helper.
pub(super) fn bmp(color: [u8; 3]) -> Vec<u8> {
    let size = 54usize + 48 * 48 * 3;
    let mut bytes = vec![0; size];
    bytes[..2].copy_from_slice(b"BM");
    bytes[2..6].copy_from_slice(&u32::try_from(size).unwrap_or(0).to_le_bytes());
    bytes[10..14].copy_from_slice(&54_u32.to_le_bytes());
    bytes[14..18].copy_from_slice(&40_u32.to_le_bytes());
    bytes[18..22].copy_from_slice(&48_u32.to_le_bytes());
    bytes[22..26].copy_from_slice(&48_u32.to_le_bytes());
    bytes[26..28].copy_from_slice(&1_u16.to_le_bytes());
    bytes[28..30].copy_from_slice(&24_u16.to_le_bytes());
    for pixel in bytes[54..].chunks_exact_mut(3) {
        pixel.copy_from_slice(&color);
    }
    bytes
}

pub(super) fn bitmap(edge: u32, height: u32) -> Vec<u8> {
    let mut data = bmp([17, 75, 129]);
    let size = 54 + edge * height * 3;
    data.resize(size as usize, 42);
    data[2..6].copy_from_slice(&size.to_le_bytes());
    data[18..22].copy_from_slice(&edge.to_le_bytes());
    data[22..26].copy_from_slice(&height.to_le_bytes());
    data
}
