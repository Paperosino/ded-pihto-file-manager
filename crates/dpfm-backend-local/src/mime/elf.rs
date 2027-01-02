//! Bounded ELF classification for already-available magic bytes. No secondary reads.
//! Layout and constants follow the Elf32/Elf64 structures in Linux elf.h.
pub(super) fn classify(bytes: &[u8]) -> Option<&'static str> {
    let role = classify_role(bytes)?;
    // shared-mime-info AppImage magic: ELF + AI at offsets 8/9 + type at
    // offset 10. The executable container is more specific than the ELF
    // role. Require an actual valid ELF observation, never the filename.
    if matches!(
        role,
        "application/x-executable" | "application/x-pie-executable" | "application/x-sharedlib"
    ) {
        return Some(match bytes.get(8..11) {
            Some(b"AI\x01") => "application/x-iso9660-appimage",
            Some(b"AI\x02") => "application/vnd.appimage",
            _ => role,
        });
    }
    Some(role)
}

fn classify_role(bytes: &[u8]) -> Option<&'static str> {
    if !bytes.starts_with(b"\x7fELF") || bytes.get(6) != Some(&1) {
        return None;
    }
    let (header, phoff, width, entry, phsize) = match bytes.get(4)? {
        1 => (52, 28, 4, 42, 32),
        2 => (64, 32, 8, 54, 56),
        _ => return None,
    };
    if bytes.len() < header {
        return None;
    }
    let little = match bytes.get(5)? {
        1 => true,
        2 => false,
        _ => return None,
    };
    let read = |start: usize, len: usize| -> Option<usize> {
        let field = bytes.get(start..start.checked_add(len)?)?;
        let mut value = 0u64;
        for i in 0..len {
            let index = if little { len - 1 - i } else { i };
            value = (value << 8) | u64::from(*field.get(index)?);
        }
        usize::try_from(value).ok()
    };
    match read(16, 2)? {
        1 => Some("application/x-object"),
        2 => Some("application/x-executable"),
        4 => Some("application/x-coredump"),
        3 => {
            let start = read(phoff, width)?;
            let stride = read(entry, 2)?;
            let count = read(entry + 2, 2)?;
            if count > 0 && (stride < phsize || start < header) {
                return None;
            }
            let size = count.checked_mul(stride)?;
            bytes.get(start..start.checked_add(size)?)?;
            for i in 0..count {
                let base = start + i * stride;
                match read(base, 4)? {
                    3 => return Some("application/x-pie-executable"), // PT_INTERP
                    2 => {
                        // Static PIE can lack PT_INTERP. Use DF_1_PIE when
                        // PT_DYNAMIC is inside the bounded sample.
                        let offset = read(base + width, width)?;
                        let size = read(base + 4 * width, width)?;
                        let Some(dynamic) = bytes.get(offset..offset.checked_add(size)?) else {
                            continue;
                        };
                        for j in 0..dynamic.len() / (2 * width) {
                            let tag = offset + j * 2 * width;
                            match read(tag, width)? {
                                0 => break,
                                0x6fff_fffb if read(tag + width, width)? & 0x0800_0000 != 0 => {
                                    return Some("application/x-pie-executable");
                                },
                                _ => {},
                            }
                        }
                    },
                    _ => {},
                }
            }
            Some("application/x-sharedlib")
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn appimage_marker_refines_elf_without_filename_heuristic() {
        for (kind, interp, ordinary) in [
            (2, false, "application/x-executable"),
            (3, true, "application/x-pie-executable"),
            (3, false, "application/x-sharedlib"),
        ] {
            let mut elf = [0u8; 120];
            elf[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
            elf[16] = kind;
            elf[32] = 64;
            elf[54] = 56;
            elf[56] = 1;
            elf[64] = if interp { 3 } else { 1 };
            for name in ["no-extension", "renamed.AppImage"] {
                assert_eq!(
                    super::super::resolve(None, super::super::ObjectKind::File, name, Some(&elf)),
                    ordinary,
                    "ordinary ELF with name {name}, type {kind}"
                );
            }
            for (marker, expected) in [
                (b"AI\x01", "application/x-iso9660-appimage"),
                (b"AI\x02", "application/vnd.appimage"),
                (b"AI\x03", ordinary),
            ] {
                elf[8..11].copy_from_slice(marker);
                assert_eq!(
                    super::super::resolve(
                        None,
                        super::super::ObjectKind::File,
                        "no-extension",
                        Some(&elf)
                    ),
                    expected,
                    "marker {marker:?}, type {kind}"
                );
                assert_eq!(super::classify(&elf[..10]), None, "truncated ELF marker {marker:?}");
            }
            elf[8..11].copy_from_slice(b"AI\x02");
            elf[16] = 1;
            assert_eq!(
                super::classify(&elf),
                Some("application/x-object"),
                "relocatable object with stray marker"
            );
            elf[16] = 4;
            assert_eq!(
                super::classify(&elf),
                Some("application/x-coredump"),
                "core with stray marker"
            );
        }
    }

    #[test]
    fn five_elf_roles_and_malformed_offsets() {
        for (kind, interp, mime) in [
            (1, false, "x-object"),
            (2, false, "x-executable"),
            (3, false, "x-sharedlib"),
            (3, true, "x-pie-executable"),
            (4, false, "x-coredump"),
        ] {
            let mut header = [0u8; 120];
            header[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
            header[16] = kind;
            header[32] = 64;
            header[54] = 56;
            header[56] = 1;
            header[64] = if interp { 3 } else { 1 };
            assert_eq!(
                super::super::resolve(
                    None,
                    super::super::ObjectKind::File,
                    "sample",
                    Some(&header)
                ),
                format!("application/{mime}"),
                "e_type {kind}, PT_INTERP {interp}"
            );
            assert_eq!(super::classify(&header[..17]), None, "truncated {kind}");
            header[32..40].fill(255);
            if kind == 3 {
                assert_eq!(super::classify(&header), None, "offset overflow");
            }
        }
    }
}
