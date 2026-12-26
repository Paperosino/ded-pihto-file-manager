//! Runtime ownership stays with the command binaries. Synchronous commands
//! and sandbox child entry points never start an executor.
use hics_fm_cli::RuntimeMode;

pub(super) fn runtime(mode: RuntimeMode) -> std::io::Result<tokio::runtime::Runtime> {
    use tokio::runtime::Builder;
    match mode {
        RuntimeMode::Local => Builder::new_current_thread().enable_all().build(),
        RuntimeMode::Parallel => {
            let cpus = std::thread::available_parallelism()?.get();
            Builder::new_multi_thread()
                .worker_threads(cpus)
                .max_blocking_threads(cpus.clamp(2, 8))
                .enable_all()
                .build()
        },
        _ => Err(std::io::Error::other("unsupported command runtime")),
    }
}
