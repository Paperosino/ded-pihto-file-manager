#![no_main]
use hics_fm_backend_local::{parse_metadata, runtime_metadata};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // These are the production cache's byte-slice parsers. Never open a PNG as a path or
    // run the decoder helper, and never write mutated bytes into a real thumbnail cache.
    let _ = parse_metadata(data);
    let _ = runtime_metadata(data);
});
