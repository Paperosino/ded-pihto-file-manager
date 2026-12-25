//! Backend-owned random access. No public raw object or downcast.
use crate::{OpContext, VfsError};
use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
};

/// Result of a bounded read on a backend worker.
pub type ReadRequest = Pin<Box<dyn Future<Output = Result<Vec<u8>, VfsError>> + Send + Sync>>;

/// Implemented by the backend on its private file type.
/// Boxed futures keep dynamic dispatch object-safe and preserve cancellation
/// across backends without committing callers to a concrete executor.
pub trait ReadSource: Send + Sync + 'static {
    /// Start a positional read without changing a shared cursor.
    fn read_at(&self, offset: u64, length: usize, cx: OpContext) -> ReadRequest;
}

/// An opaque read capability. Closing any clone revokes new reads on all
/// clones. Already admitted reads retain their own resource until completion.
///
/// ```compile_fail
/// use hics_fm_vfs::FileHandle;
/// fn expose(h: &FileHandle) { let _ = h.downcast::<std::fs::File>(); }
/// ```
#[derive(Clone)]
// LOCK: Handle clones arbitrate one take of the non-cloneable reader.
pub struct FileHandle(Arc<Mutex<Option<Box<dyn ReadSource>>>>);
impl FileHandle {
    /// Wrap a backend's private implementation.
    pub fn new(source: impl ReadSource) -> Self {
        // LOCK: Handle clones arbitrate one take of the non-cloneable reader.
        Self(Arc::new(Mutex::new(Some(Box::new(source)))))
    }

    /// Revoke access and release the owned resource exactly once.
    pub fn close(&self) {
        let old = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
        drop(old);
    }

    /// # Errors: returns an error when the operation fails.
    /// Read at most one MiB per request. A short read can indicate EOF.
    /// Abandoning a pending read cancels its own scope, never sibling requests.
    pub async fn read_at(
        &self,
        offset: u64,
        length: u32,
        cx: OpContext,
    ) -> Result<Vec<u8>, VfsError> {
        cx.check()?;
        if length > 1024 * 1024 || offset.checked_add(u64::from(length)).is_none() {
            return Err(VfsError::InvalidInput("invalid read range".into()));
        }
        let child = cx.child();
        let _cancel = child.cancellation.clone().drop_guard();
        let request = {
            let slot = self.0.lock().map_err(|_| VfsError::Worker("file lock poisoned".into()))?;
            slot.as_ref().ok_or_else(|| VfsError::InvalidInput("closed handle".into()))?.read_at(
                offset,
                length as usize,
                child,
            )
        };
        let data = request.await?;
        cx.check()?;
        if data.len() > length as usize {
            return Err(VfsError::InvalidInput("oversized read result".into()));
        }
        Ok(data)
    }
}
