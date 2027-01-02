#![no_main]
use dpfm_backend_archive::{ArchiveFormat, fuzz_extract};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| fuzz_extract(data, ArchiveFormat::SevenZip));
