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
// LOCK: Handle clones arbitrate admission and revocation of the shared reader.
pub struct FileHandle(Arc<Mutex<Option<Arc<dyn ReadSource>>>>);
impl FileHandle {
    /// Wrap a backend's private implementation.
    pub fn new(source: impl ReadSource) -> Self {
        // LOCK: Handle clones arbitrate admission and revocation of the shared reader.
        Self(Arc::new(Mutex::new(Some(Arc::new(source)))))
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
        // Admission is atomic with close. Never invoke backend code under the slot lock.
        let source = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
            .ok_or_else(|| VfsError::InvalidInput("closed handle".into()))?;
        let request = source.read_at(offset, length as usize, child);
        drop(source);
        let data = request.await?;
        cx.check()?;
        if data.len() > length as usize {
            return Err(VfsError::InvalidInput("oversized read result".into()));
        }
        Ok(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::DirGeneration;

    struct Faulty;
    impl ReadSource for Faulty {
        fn read_at(&self, offset: u64, _: usize, _: OpContext) -> ReadRequest {
            if offset == 0 {
                std::panic::resume_unwind(Box::new("backend admission fault"));
            }
            Box::pin(async { Ok(vec![42]) })
        }
    }

    #[tokio::test]
    async fn backend_panic_does_not_poison_sibling_reads() -> Result<(), VfsError> {
        let handle = FileHandle::new(Faulty);
        let sibling = handle.clone();
        let cx = OpContext::new(DirGeneration(1));
        let child = cx.clone();
        let failed = tokio::spawn(async move { sibling.read_at(0, 1, child).await }).await;
        assert!(
            matches!(failed, Err(ref e) if e.is_panic()),
            "expected backend panic at offset 0, got {failed:?}"
        );
        assert!(!handle.0.is_poisoned(), "backend panic poisoned the admission slot");
        assert_eq!(handle.read_at(1, 1, cx.clone()).await?, [42], "sibling read at offset 1");
        handle.close();
        let closed = handle.read_at(1, 1, cx).await;
        assert!(
            matches!(closed, Err(VfsError::InvalidInput(_))),
            "read after close returned {closed:?}"
        );
        Ok(())
    }
}
