//! Link the production GVfs command without the unrelated search and local commands.
#![forbid(unsafe_code)]
#[path = "../src/gvfs.rs"]
mod gvfs;
#[path = "../src/host.rs"]
mod host;
use hics_fm_cli::{RuntimeFactory, RuntimeMode};
#[path = "../src/usage.rs"]
mod usage;
use usage::Usage;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new("gvfs")) {
        return Err(Usage("expected gvfs").into());
    }
    gvfs::run(host::runtime, args)
}
