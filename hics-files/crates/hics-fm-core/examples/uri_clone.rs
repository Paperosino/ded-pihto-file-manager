//! Release benchmark for the URI clone used in model and journal snapshots.
use hics_fm_core::Uri;
use std::{hint::black_box, time::Instant};

fn main() -> Result<(), hics_fm_core::UriError> {
    let source = Uri::parse(&format!("file:///{}", "%FF".repeat(4095)))?;
    let start = Instant::now();
    for _ in 0..1_000_000 {
        drop(black_box(black_box(&source).clone()));
    }
    println!(r#"{{"bench":"uri/clone_1m","ns":{}}}"#, start.elapsed().as_nanos());
    Ok(())
}
