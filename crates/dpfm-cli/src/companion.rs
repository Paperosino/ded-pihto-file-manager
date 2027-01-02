//! Public DPFM companion command.
#![forbid(unsafe_code)]
mod host;
fn main() -> std::process::ExitCode {
    dpfm_cli::run_cli(host::runtime)
}
