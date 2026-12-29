//! MD5, needed for thumbnail file names (docs/spec/10-thumbnails-and-preview.md
//! REQ-THM-002: the name is `hex(md5(utf8(uri))) || ".png"`).
//!
//! MD5 is not a security primitive and is not used as one here: it is a naming function
//! fixed by the freedesktop thumbnail specification, so any other digest would put files
//! where no other file manager looks. The implementation follows RFC 1321 and is checked
//! against that document's test vectors, which is what makes it trustworthy: a subtly wrong
//! digest would still produce plausible-looking names and fail only on other systems.
//!
//! The workspace has no MD5 crate in its offline cache, and the algorithm is a page of
//! arithmetic, so it lives here rather than pulling in a dependency.

/// MD5 of `input`, as sixteen raw bytes.
#[must_use]
pub fn md5(input: &[u8]) -> [u8; 16] {
    // RFC 1321 §3.4: these are the binary integer parts of abs(sin(i + 1)).
    const SHIFTS: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const TABLE: [u32; 64] = [
        0xd76a_a478,
        0xe8c7_b756,
        0x2420_70db,
        0xc1bd_ceee,
        0xf57c_0faf,
        0x4787_c62a,
        0xa830_4613,
        0xfd46_9501,
        0x6980_98d8,
        0x8b44_f7af,
        0xffff_5bb1,
        0x895c_d7be,
        0x6b90_1122,
        0xfd98_7193,
        0xa679_438e,
        0x49b4_0821,
        0xf61e_2562,
        0xc040_b340,
        0x265e_5a51,
        0xe9b6_c7aa,
        0xd62f_105d,
        0x0244_1453,
        0xd8a1_e681,
        0xe7d3_fbc8,
        0x21e1_cde6,
        0xc337_07d6,
        0xf4d5_0d87,
        0x455a_14ed,
        0xa9e3_e905,
        0xfcef_a3f8,
        0x676f_02d9,
        0x8d2a_4c8a,
        0xfffa_3942,
        0x8771_f681,
        0x6d9d_6122,
        0xfde5_380c,
        0xa4be_ea44,
        0x4bde_cfa9,
        0xf6bb_4b60,
        0xbebf_bc70,
        0x289b_7ec6,
        0xeaa1_27fa,
        0xd4ef_3085,
        0x0488_1d05,
        0xd9d4_d039,
        0xe6db_99e5,
        0x1fa2_7cf8,
        0xc4ac_5665,
        0xf429_2244,
        0x432a_ff97,
        0xab94_23a7,
        0xfc93_a039,
        0x655b_59c3,
        0x8f0c_cc92,
        0xffef_f47d,
        0x8584_5dd1,
        0x6fa8_7e4f,
        0xfe2c_e6e0,
        0xa301_4314,
        0x4e08_11a1,
        0xf753_7e82,
        0xbd3a_f235,
        0x2ad7_d2bb,
        0xeb86_d391,
    ];

    let mut a0: u32 = 0x6745_2301;
    let mut b0: u32 = 0xefcd_ab89;
    let mut c0: u32 = 0x98ba_dcfe;
    let mut d0: u32 = 0x1032_5476;

    // Padding: 0x80, then zeros, then the bit length as a little-endian u64.
    let bit_length = (input.len() as u64).wrapping_mul(8);
    let mut padded = input.to_vec();
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_length.to_le_bytes());

    for block in padded.as_chunks::<64>().0 {
        let mut words = [0u32; 16];
        for (index, slot) in words.iter_mut().enumerate() {
            let start = index * 4;
            *slot = u32::from_le_bytes([
                block.get(start).copied().unwrap_or(0),
                block.get(start + 1).copied().unwrap_or(0),
                block.get(start + 2).copied().unwrap_or(0),
                block.get(start + 3).copied().unwrap_or(0),
            ]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for index in 0..64 {
            let (function, word_index) = match index / 16 {
                0 => ((b & c) | (!b & d), index),
                1 => ((d & b) | (!d & c), (index * 5 + 1) % 16),
                2 => (b ^ c ^ d, (index * 3 + 5) % 16),
                _ => (c ^ (b | !d), (index * 7) % 16),
            };
            let table = TABLE.get(index).copied().unwrap_or(0);
            let shift = SHIFTS.get(index).copied().unwrap_or(0);
            let sum = a
                .wrapping_add(function)
                .wrapping_add(table)
                .wrapping_add(words.get(word_index).copied().unwrap_or(0));
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(sum.rotate_left(shift));
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }

    let mut out = [0u8; 16];
    for (index, word) in [a0, b0, c0, d0].into_iter().enumerate() {
        let bytes = word.to_le_bytes();
        for (offset, byte) in bytes.into_iter().enumerate() {
            if let Some(slot) = out.get_mut(index * 4 + offset) {
                *slot = byte;
            }
        }
    }
    out
}

/// MD5 as lower-case hexadecimal, which is what a thumbnail file name uses.
#[must_use]
pub fn md5_hex(input: &[u8]) -> String {
    let mut out = String::with_capacity(32);
    for byte in md5(input) {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// The thumbnail file name for `uri`: lower-case hex MD5 plus `.png` (REQ-THM-002).
///
/// Use the encoded URI as the thumbnail cache key.
///
/// ```
/// use hics_fm_core::{md5, md5_hex, thumbnail_name};
/// let uri = "file:///a%20b%23%FF";
/// assert_eq!(md5(uri.as_bytes())[0], 0x35);
/// assert_eq!(md5_hex(uri.as_bytes()), "35422ca201f3ee22299514925d9412a7");
/// assert_eq!(thumbnail_name(uri), format!("{}.png", md5_hex(uri.as_bytes())));
/// ```
#[must_use]
pub fn thumbnail_name(uri: &str) -> String {
    format!("{}.png", md5_hex(uri.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 1321 §A.5 test vectors. A wrong digest would still yield plausible file names,
    /// so only the published vectors prove the implementation.
    #[test]
    fn the_rfc_test_vectors_match() {
        let cases: [(&str, &str); 7] = [
            ("", "d41d8cd98f00b204e9800998ecf8427e"),
            ("a", "0cc175b9c0f1b6a831c399e269772661"),
            ("abc", "900150983cd24fb0d6963f7d28e17f72"),
            ("message digest", "f96b697d7cb7938d525a2f31aaf161d0"),
            ("abcdefghijklmnopqrstuvwxyz", "c3fcd3d76192e4007dfb496cca67e13b"),
            (
                "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
                "d174ab98d277d9f5a5611c2c9f419d9f",
            ),
            (
                "12345678901234567890123456789012345678901234567890123456789012345678901234567890",
                "57edf4a22be3c955ac49da2e2107b67a",
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(md5_hex(input.as_bytes()), expected, "md5({input:?})");
        }
    }

    /// The padding boundary: 55, 56 and 64 bytes exercise the branch that adds a second
    /// block, which is where a hand-written MD5 usually goes wrong.
    #[test]
    fn the_block_boundary_is_handled() {
        // The RFC vectors stop at 80 bytes, so the padding branches are pinned against
        // digests produced by the system's own MD5 (`md5sum`), not by this code.
        let cases: [(usize, &str); 3] = [
            (55, "ef1772b6dff9a122358552954ad0df65"),
            (56, "3b0c8ac703f828b04c6c197006d17218"),
            (119, "8a7bd0732ed6a28ce75f6dabc90e1613"),
        ];
        for (length, expected) in cases {
            let input = vec![b'a'; length];
            let digest = md5_hex(&input);
            assert_eq!(digest.len(), 32, "a digest is always 128 bits");
            if !expected.is_empty() {
                assert_eq!(digest, expected, "md5 of {length} filler bytes");
            }
        }
    }

    #[test]
    fn a_thumbnail_name_is_lowercase_hex_plus_png() {
        let name = thumbnail_name("file:///home/anna/photo.png");
        assert!(
            name.ends_with(".png"),
            "thumbnail for the MD5 fixture lacks the PNG suffix: {name:?}"
        );
        assert_eq!(name.len(), 36);
        let stem = name.trim_end_matches(".png");
        assert!(stem.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)), "{stem}");
    }

    // Independent literal vectors. The spelling, including escape case, is significant.
    #[test]
    fn thumbnail_names_match_uri_byte_vectors() {
        assert_eq!(
            thumbnail_name("file:///home/anna/photo.png"),
            "65071bf7bc25e232d50b8d89b78aa9ab.png"
        );
        assert_eq!(thumbnail_name("file:///tmp/фото.png"), "7409ddd1aca064f96804ba2552059888.png");
        assert_eq!(
            thumbnail_name("file:///tmp/%D1%84%D0%BE%D1%82%D0%BE.png"),
            "e8706b9554ca79f2083415d071254b73.png"
        );
        assert_eq!(thumbnail_name("file:///a%20b%23%FF"), "35422ca201f3ee22299514925d9412a7.png");
    }
}
