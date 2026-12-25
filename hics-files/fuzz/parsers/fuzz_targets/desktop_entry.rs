#![no_main]
use libfuzzer_sys::fuzz_target;
fuzz_target!(|data: &[u8]| hics_fm_qt::fuzz_desktop_entry(data));
