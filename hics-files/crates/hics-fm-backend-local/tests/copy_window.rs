//! Window admission, prefix and directory ownership.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{OpContext, VfsError};
use std::{fs, path::Path, sync::Arc};
type TestResult = Result<(), Box<dyn std::error::Error>>;
fn uri(path: &Path) -> Result<Uri, hics_fm_core::UriError> {
    Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())
}
type Window = (OpContext, Vec<(Uri, Uri)>);
fn fixture(root: &Path) -> Result<Window, Box<dyn std::error::Error>> {
    let dst = root.join("out");
    fs::create_dir(&dst)?;
    let mut ctx = OpContext::new(DirGeneration(1));
    ctx.batch_directory = Some((uri(&dst)?, Arc::new(fs::File::open(&dst)?)));
    let mut files = vec![];
    for name in ["a", "b", "c"] {
        fs::write(root.join(name), name)?;
        files.push((uri(&root.join(name))?, uri(&dst.join(name))?));
    }
    Ok((ctx, files))
}
#[tokio::test]
async fn private_window_stops_at_conflict_and_keeps_prefix() -> TestResult {
    let dir = tempfile::tempdir()?;
    let (ctx, files) = fixture(dir.path())?;
    let dst = dir.path().join("out");
    fs::write(dst.join("b"), b"old")?;
    let results = LocalBackend.copy_private_window(&files, ctx).await?;
    assert!(matches!(results.as_slice(), [Ok(_), Err(_)]), "unexpected prefix {results:?}");
    assert_eq!(fs::read(dst.join("a"))?, b"a");
    assert_eq!(fs::read(dst.join("b"))?, b"old");
    assert_eq!(fs::read_dir(dst)?.count(), 2);
    Ok(())
}
#[tokio::test]
async fn private_window_declines_then_honours_cancel() -> TestResult {
    let dir = tempfile::tempdir()?;
    let (ctx, mut files) = fixture(dir.path())?;
    let oversized = vec![files[0].clone(); 65];
    assert!(
        LocalBackend.copy_private_window(&oversized, ctx.child()).await?.is_empty(),
        "oversized window started"
    );
    files[2].1 = uri(&dir.path().join("wrong"))?;
    assert!(
        LocalBackend.copy_private_window(&files, ctx.child()).await?.is_empty(),
        "mixed targets started"
    );
    ctx.cancellation.cancel();
    assert!(
        matches!(
            LocalBackend.copy_private_window(&files[..2], ctx).await,
            Err(VfsError::Cancelled)
        ),
        "cancel ignored"
    );
    assert_eq!(fs::read_dir(dir.path().join("out"))?.count(), 0);
    Ok(())
}
#[tokio::test]
async fn private_window_rejects_replaced_target_parent() -> TestResult {
    let dir = tempfile::tempdir()?;
    let (ctx, files) = fixture(dir.path())?;
    let dst = dir.path().join("out");
    let old = dir.path().join("old");
    fs::rename(&dst, &old)?;
    fs::create_dir(&dst)?;
    let results = LocalBackend.copy_private_window(&files, ctx).await?;
    assert!(matches!(results.as_slice(), [Err(_)]), "replacement accepted {results:?}");
    assert_eq!(fs::read_dir(dst)?.count() + fs::read_dir(old)?.count(), 0);
    Ok(())
}
