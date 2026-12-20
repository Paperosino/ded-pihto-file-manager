//! Shared request references must not require shared access to worker state.
use hics_fm_core::DirGeneration;
use hics_fm_vfs::{OpContext, VfsError, blocking, boxed_request};
use std::{cell::Cell, sync::Arc};

fn shareable<T: Send + Sync>(_: &T) {}

#[tokio::test]
async fn request_accepts_exclusively_owned_capture() -> Result<(), VfsError> {
    let count = Cell::new(41);
    let request = blocking::run(OpContext::new(DirGeneration(1)), move |_| {
        count.set(count.get() + 1);
        Ok(count.into_inner())
    });
    shareable(&request);
    assert_eq!(request.await?, 42);
    Ok(())
}

#[test]
fn dropping_unpolled_request_releases_capture() {
    let owner = Arc::new(1);
    let probe = Arc::downgrade(&owner);
    let state = Cell::new(Some(owner));
    let request = boxed_request(async move { Ok(state.take()) });
    shareable(&request);
    assert_eq!(probe.strong_count(), 1);
    drop(request);
    assert_eq!(probe.strong_count(), 0);
}
