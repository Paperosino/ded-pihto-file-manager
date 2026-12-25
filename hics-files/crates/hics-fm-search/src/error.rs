//! error module for src.
/// Failure of a search, index operation or saved-search request.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum SearchError {
    /// Filesystem access failed.
    #[error("{0}")]
    Io(#[from] std::io::Error),
    /// Tantivy operation failed.
    #[error("{0}")]
    Index(#[from] tantivy::TantivyError),
    /// JSON serialization or decoding failed.
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    /// Exclusive catalog publication failed.
    #[error("catalog publication failed: {0}")]
    Publish(#[source] rustix::io::Errno),
    /// Invalid location.
    #[error("{0}")]
    Uri(#[from] hics_fm_core::UriError),
    /// Query syntax error.
    #[error("{0}")]
    Query(#[from] hics_fm_core::ParseError),
    /// Invalid entry name.
    #[error("{0}")]
    Name(#[from] hics_fm_core::NameError),
    /// Low-level filesystem call failed.
    #[error("{0}")]
    System(#[from] rustix::io::Errno),
    /// Invalid XML document.
    #[error("{0}")]
    Xml(#[from] quick_xml::Error),
    /// Invalid XML attribute.
    #[error("{0}")]
    Attribute(#[from] quick_xml::events::attributes::AttrError),
    /// Invalid UTF-8 data.
    #[error("{0}")]
    Encoding(#[from] std::str::Utf8Error),
    /// Numeric value outside supported range.
    #[error("{0}")]
    Integer(#[from] std::num::TryFromIntError),
    /// Unicode preparation failed.
    #[error("{0}")]
    Unicode(#[from] cxx::Exception),
    /// Directory watcher failed.
    #[error("{0}")]
    Watch(#[from] notify::Error),
    /// Entry outside the expected root.
    #[error("{0}")]
    Prefix(#[from] std::path::StripPrefixError),
    /// Temporary file could not be persisted.
    #[error("{0}")]
    Persist(#[from] tempfile::PersistError),
    /// Bookmark conversion failed.
    #[error("{0}")]
    Bookmark(#[from] gio::glib::BoolError),
    /// Caller cancelled the operation.
    #[error("cancelled")]
    Cancelled,
    /// Validation or consistency check failed.
    #[error("{0}")]
    Invalid(&'static str),
}

impl From<&'static str> for SearchError {
    fn from(message: &'static str) -> Self {
        match message {
            "cancelled" => Self::Cancelled,
            _ => Self::Invalid(message),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::SearchError;
    use std::{error::Error, io};

    #[test]
    fn preserves_io_source_and_distinguishes_cancellation() -> Result<(), SearchError> {
        let error = SearchError::from(io::Error::from_raw_os_error(libc::EACCES));
        let source = error.source().and_then(|cause| cause.downcast_ref::<io::Error>());
        assert_eq!(source.and_then(io::Error::raw_os_error), Some(libc::EACCES));
        assert!(
            matches!(SearchError::from("cancelled"), SearchError::Cancelled),
            "cancellation lost its dedicated variant"
        );
        assert!(
            matches!(
                crate::search(
                    &crate::SearchPaths::new("/config", "/cache")?,
                    "no-scheme",
                    "text",
                    true,
                    || false
                ),
                Err(SearchError::Uri(_))
            ),
            "search must preserve URI validation errors"
        );
        Ok(())
    }
}
