//! Real single-operation timings. Fixture generation and verification are outside the clock.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_ops::{BatchRenameEntry, Limits, OperationEngine};
use hics_fm_vfs::{
    CopyFileOptions, CopyMethod, CopyProgress, Follow, OpContext, StatSync, VfsBackend, VfsError,
};
use std::{
    fs,
    io::Write,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}
fn uri(path: &Path) -> Result<Uri> {
    Ok(Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())?)
}
async fn undo(p: &Path) -> Result<()> {
    let source = p.join("old");
    let target = p.join("new");
    fs::write(&source, b"original")?;
    let engine =
        OperationEngine::open(p.join("state/journal"), Arc::new(LocalBackend), Limits::default())
            .await?;
    let stat = |path: Uri| async move {
        LocalBackend.stat(&path, Follow::NoFollow, StatSync::Refresh, context()).await
    };
    let plan = BatchRenameEntry {
        source: uri(&source)?,
        target: uri(&target)?,
        expected_source: stat(uri(&source)?).await?.local_identity.ok_or("source")?,
        expected_parent: stat(uri(p)?).await?.local_identity.ok_or("parent")?,
    };
    let op = engine.rename_batch(vec![plan], context()).await?;
    if source.try_exists()? || fs::read(&target)? != b"original" {
        return Err("rename failed".into());
    }
    let start = Instant::now();
    engine.undo_batch(op.op, context()).await?;
    let ns = start.elapsed().as_nanos();
    if target.try_exists()?
        || fs::read(&source)? != b"original"
        || !engine.drain(Duration::from_secs(5)).await
    {
        return Err("undo failed".into());
    }
    println!("undo {ns}");
    Ok(())
}
async fn clones(p: &Path) -> Result<()> {
    let mut jobs = Vec::new();
    for i in 0..1000u32 {
        let path = p.join(format!("src{i}"));
        fs::write(&path, i.to_le_bytes().repeat(1024))?;
        jobs.push((uri(&path)?, uri(&p.join(format!("dst{i}")))?));
    }
    let start = Instant::now();
    for (a, b) in jobs {
        let mut options = CopyFileOptions::private_data();
        options.reflink = true;
        if LocalBackend.copy_file(&a, &b, options, context()).await?.method != CopyMethod::Reflink {
            return Err("not reflink".into());
        }
    }
    let ns = start.elapsed().as_nanos();
    for i in 0..1000u32 {
        if fs::read(p.join(format!("dst{i}")))? != i.to_le_bytes().repeat(1024) {
            return Err("bad content".into());
        }
    }
    println!("reflink {ns}");
    Ok(())
}
fn peak() -> Result<u64> {
    let text = fs::read_to_string("/proc/self/status")?;
    let kb = text
        .lines()
        .find_map(|l| l.strip_prefix("VmHWM:"))
        .and_then(|v| v.split_whitespace().next())
        .ok_or("no peak")?;
    Ok(kb.parse::<u64>()? * 1024)
}
async fn transfer(p: &Path, cancel: bool) -> Result<()> {
    let source = p.join("payload");
    let target = p.join("out");
    let mut file = fs::File::create(&source)?;
    let block = vec![42u8; 65536];
    for _ in 0..2048 {
        file.write_all(&block)?;
    }
    drop(file);
    let mut ctx = context();
    let token = ctx.cancellation.clone();
    let progress = Arc::new(CopyProgress::default());
    ctx.copy_progress = Some(progress.clone());
    let mut options = CopyFileOptions::private_data();
    options.reflink = false;
    let (a, b) = (uri(&source)?, uri(&target)?);
    let baseline = peak()?;
    let job = LocalBackend.copy_file(&a, &b, options, ctx);
    if cancel {
        tokio::pin!(job);
        loop {
            tokio::select! {
                result=&mut job=>return Err(format!("missed active transfer: {result:?}").into()),
                ()=tokio::time::sleep(Duration::from_millis(1))=>if progress.snapshot().logical_bytes>0{break;}
            }
        }
        let start = Instant::now();
        token.cancel();
        if !matches!(job.await, Err(VfsError::Cancelled)) {
            return Err("wrong outcome".into());
        }
        let ns = start.elapsed().as_nanos();
        if target.try_exists()? || fs::read_dir(p)?.count() != 1 {
            return Err("partial publication".into());
        }
        println!("cancel {ns}");
    } else {
        let receipt = job.await?;
        let bytes = peak()?.checked_sub(baseline).ok_or("peak decreased")?;
        if receipt.method != CopyMethod::Buffered
            || receipt.logical_bytes != 134217728
            || fs::metadata(target)?.len() != receipt.logical_bytes
        {
            return Err("short copy".into());
        }
        println!("memory {bytes}");
    }
    Ok(())
}
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let p = temp.path();
    match std::env::args().nth(1).as_deref() {
        Some("undo") => undo(p).await,
        Some("reflink") => clones(p).await,
        Some("memory") => transfer(p, false).await,
        Some("cancel") => transfer(p, true).await,
        _ => Err("missing scenario".into()),
    }
}
