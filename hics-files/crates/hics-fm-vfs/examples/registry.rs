//! Two independently registered providers for one scheme. No remote I/O.
use hics_fm_core::Uri;
use hics_fm_vfs::{
    BackendRegistry, DirStream, Follow, ListOptions, OpContext, StatSync, StatxLike, VfsBackend,
    VfsError,
};
use std::{future::Future, pin::Pin, sync::Arc};

struct Offline;
impl VfsBackend for Offline {
    fn stat(
        &self,
        _: &Uri,
        _: Follow,
        _: StatSync,
        cx: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<StatxLike, VfsError>> + Send + Sync>> {
        Box::pin(async move {
            cx.check()?;
            Err(VfsError::BackendUnavailable { scheme: "sftp".into(), reason: "offline" })
        })
    }

    fn list(&self, _: &Uri, _: ListOptions, cx: OpContext) -> Result<DirStream, VfsError> {
        cx.check()?;
        Err(VfsError::BackendUnavailable { scheme: "sftp".into(), reason: "offline" })
    }
}

fn main() -> Result<(), VfsError> {
    let mut registry = BackendRegistry::default();
    let first: Arc<dyn VfsBackend> = Arc::new(Offline);
    let second: Arc<dyn VfsBackend> = Arc::new(Offline);
    registry.register("sftp", "fallback", -1, first.clone())?;
    registry.register("SFTP", "native", 10, second.clone())?;
    assert!(
        Arc::ptr_eq(&registry.resolve("sftp", None)?, &second),
        "default resolution returned the wrong backend instance"
    );
    assert!(
        Arc::ptr_eq(&registry.resolve("Sftp", Some("fallback"))?, &first),
        "explicit fallback ignored for mixed-case Sftp"
    );
    Ok(())
}

#[test]
fn user_preference_overrides_backend_priority() -> Result<(), VfsError> {
    main()
}

#[test]
fn invalid_and_unregistered_schemes_are_rejected() -> Result<(), VfsError> {
    let mut registry = BackendRegistry::default();
    assert!(
        matches!(registry.resolve("FTP", None), Err(VfsError::BackendUnavailable { scheme, reason: "unregistered_scheme" }) if scheme=="ftp"),
        "unknown FTP scheme did not return backend unavailable"
    );
    for input in ["", "4ftp", "sftp://user:secret@host", "ftp:", "ümlaut"] {
        assert!(
            matches!(registry.resolve(input, None), Err(VfsError::InvalidInput(_))),
            "invalid scheme misclassified: {input:?}"
        );
    }
    let chosen: Arc<dyn VfsBackend> = Arc::new(Offline);
    registry.register("sftp", "b", i32::MIN, Arc::new(Offline))?;
    registry.register("sftp", "a", i32::MIN, chosen.clone())?;
    assert!(
        registry.register("SFTP", "a", i32::MAX, Arc::new(Offline)).is_err(),
        "duplicate SFTP registration accepted at max priority"
    );
    assert!(
        matches!(
            registry.resolve("sftp", Some("absent")),
            Err(VfsError::BackendUnavailable { reason: "preferred_backend_missing", .. })
        ),
        "missing named provider silently fell back"
    );
    assert!(
        Arc::ptr_eq(&registry.resolve("sftp", None)?, &chosen),
        "priority selection lost the expected provider"
    );
    Ok(())
}
