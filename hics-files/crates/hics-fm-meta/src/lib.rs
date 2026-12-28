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

// Stable import paths. Keep existing module paths for downstream compatibility.
pub use columns::{PropertyId, Provider, Value};
pub use opened::record as record_open;
pub use own::{edit, edit_inspected, inspect, metadata, names, portable_tags, tag_colors, tag_key};
pub use rename::Plan as RenamePlan;
pub use thumbs::{
    budget as thumbnail_budget, recency as thumbnail_recency, touch as touch_thumbnail,
};

/// Failure of a metadata request.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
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
    /// The NFS server refused an attribute write before publication.
    #[error("The NFS server restricts changes to file metadata.")]
    NfsMetadataDenied,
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

#[cfg(test)]
mod tests {
    #[test]
    fn root_facade_preserves_the_public_contract() {
        let _: Option<super::rename::Plan> = None::<super::RenamePlan>;
        let _: Option<super::columns::Value> = None::<super::Value>;
        assert_eq!(super::thumbnail_budget(Some(32)), super::thumbs::budget(Some(32)));
    }
}
