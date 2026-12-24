#![no_main]
use hics_fm_backend_local::trash::{parse_info, parse_info_with_base};
use libfuzzer_sys::fuzz_target;
use std::path::{Component, Path};

fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data) {
        let base = Path::new("/fuzz-mount");
        for (path, _) in [parse_info(text), parse_info_with_base(text, base)].into_iter().flatten()
        {
            assert!(path.is_absolute());
            assert!(!path.components().any(|part| matches!(part, Component::ParentDir)));
            assert!(!path.as_os_str().as_encoded_bytes().contains(&0));
        }
    }
});
