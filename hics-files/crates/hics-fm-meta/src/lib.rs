//! Local user metadata. All blocking operations require an explicit cache directory.
#![forbid(unsafe_code)]
mod cache;
mod codec;
pub mod columns;
mod file;
mod image_header;
pub mod opened;
pub mod own;
pub mod rename;
pub mod thumbs;

/// Failure of a metadata request.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Invalid input, unsafe storage or unsupported object.
    #[error("{0}")]
    Invalid(&'static str),
    /// A concurrent writer invalidated the snapshot.
    #[error("metadata changed concurrently")]
    Conflict,
    /// The file was modified, but verification or indexing did not finish.
    #[error("attribute written, check file before retrying: {0}")]
    Written(#[source] Box<Error>),
    /// Local filesystem failure.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// SQLite failure.
    #[error(transparent)]
    Database(#[from] rusqlite::Error),
}
impl From<rustix::io::Errno> for Error {
    fn from(e: rustix::io::Errno) -> Self {
        Self::Io(e.into())
    }
}
type Result<T> = std::result::Result<T, Error>;
