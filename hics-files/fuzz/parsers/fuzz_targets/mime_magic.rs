#![no_main]
use hics_fm_backend_local::{MimeCache, ObjectKind, resolve_mime};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // Input frames a cache image, name and content. Mutate the image itself so that
    // offsets, recursion, masks, list counts and version rejection reach production code.
    let Some(header) = data.get(..4) else { return };
    let rest = &data[4..];
    let cache_len = usize::from(u16::from_be_bytes([header[0], header[1]])).min(rest.len());
    let (cache_bytes, rest) = rest.split_at(cache_len);
    let name_len = usize::from(u16::from_be_bytes([header[2], header[3]])).min(rest.len());
    let (name, content) = rest.split_at(name_len);
    let name = String::from_utf8_lossy(name);
    let cache = MimeCache::parse(cache_bytes.to_vec()).ok();
    let _ = resolve_mime(cache.as_ref(), ObjectKind::File, &name, Some(content));
    if let Some(cache) = cache.as_ref() {
        let _ = cache.by_magic(content);
    }
    // Keep malformed major-version coverage while allowing random mutations to exercise
    // offsets behind a supported header without relying on a host MIME database.
    let mut supported = cache_bytes.to_vec();
    if let Some(major) = supported.get_mut(..2) {
        major.copy_from_slice(&[0, 1]);
        if let Ok(cache) = MimeCache::parse(supported) {
            let _ = resolve_mime(Some(&cache), ObjectKind::File, &name, Some(content));
        }
    }
});
