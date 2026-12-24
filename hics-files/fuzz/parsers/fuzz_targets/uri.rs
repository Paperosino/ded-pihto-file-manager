#![no_main]
use hics_fm_core::{EntryName, Uri};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data) {
        if let Ok(uri) = Uri::parse(text) {
            assert_eq!(Uri::parse(uri.as_str()), Ok(uri));
        }
    }
    if let Ok(uri) = Uri::from_absolute_bytes(data) {
        assert_eq!(Uri::parse(uri.as_str()), Ok(uri));
    }
    if let Ok(name) = EntryName::new(data.to_vec()) {
        assert_eq!(EntryName::from_escaped_text(&name.edit_text()).ok(), Some(name));
    }
});
