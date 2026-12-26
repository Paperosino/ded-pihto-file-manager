//! Compatibility command for existing scripts.
#![forbid(unsafe_code)]
mod host;
fn main() -> std::process::ExitCode {
    hics_fm_cli::run_cli(host::runtime)
}
