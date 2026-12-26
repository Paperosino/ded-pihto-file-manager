//! Worker, journal and retirement failures preserve their original cause.
use hics_fm_ops::{JournalError, OperationError, RetirementExecutionError};
use std::error::Error;
use std::io;

#[test]
fn worker_failures_preserve_source_and_context() -> Result<(), Box<dyn std::error::Error>> {
    let cause = io::Error::from_raw_os_error(libc::EIO);
    let operation =
        OperationError::worker_failure("copy.join", io::Error::from_raw_os_error(libc::EIO));
    assert_eq!(
        operation
            .source()
            .and_then(|e| e.downcast_ref::<io::Error>())
            .and_then(io::Error::raw_os_error),
        Some(libc::EIO)
    );
    let retirement: RetirementExecutionError<()> = RetirementExecutionError::WorkerFailure {
        op: "retirement.join",
        source: hics_fm_vfs::WorkerCause::new(cause),
    };
    assert_eq!(
        retirement
            .source()
            .and_then(|e| e.downcast_ref::<io::Error>())
            .and_then(io::Error::raw_os_error),
        Some(libc::EIO)
    );
    let journal = JournalError::Entropy(io::Error::from_raw_os_error(libc::EIO));
    assert_eq!(
        journal
            .source()
            .and_then(|e| e.downcast_ref::<io::Error>())
            .and_then(io::Error::raw_os_error),
        Some(libc::EIO)
    );
    Ok(())
}
