//! Observe a real source sibling decline inside OperationEngine. No injected responses.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_ops::{Journal, Limits, OperationEngine, State};
use hics_fm_vfs::{
    CopyFileOptions, CopyProgress, CopyReceipt, DirStream, FilesystemSpace, Follow, ListOptions,
    OpContext, StatGroup, StatSync, StatxLike, VfsBackend, VfsError,
};
use std::{
    fs,
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{Arc, Mutex},
    time::Duration,
};

type Request<T> = Pin<Box<dyn Future<Output = Result<T, VfsError>> + Send + Sync>>;
type TestResult = Result<(), Box<dyn std::error::Error>>;

#[derive(Debug, PartialEq)]
enum Step {
    Group(Vec<Uri>, bool),
    Single(Uri),
    Copied(Uri, u64, u64, Option<u64>),
}

#[derive(Clone, Default)]
struct Trace {
    // LOCK: Share ordered observations between the engine worker and the test.
    steps: Arc<Mutex<Vec<Step>>>,
}

impl Trace {
    fn record(&self, step: Step) {
        self.steps.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(step);
    }
}

impl VfsBackend for Trace {
    fn list(&self, u: &Uri, o: ListOptions, c: OpContext) -> Result<DirStream, VfsError> {
        LocalBackend.list(u, o, c)
    }

    fn filesystem_space(&self, dir: &Uri, c: OpContext) -> Request<FilesystemSpace> {
        LocalBackend.filesystem_space(dir, c)
    }

    fn stat_siblings(&self, u: &[Uri], s: StatSync, n: usize, c: OpContext) -> Option<StatGroup> {
        let group = LocalBackend.stat_siblings(u, s, n, c);
        self.record(Step::Group(u.to_vec(), group.is_some()));
        group
    }

    fn stat(&self, u: &Uri, f: Follow, s: StatSync, c: OpContext) -> Request<StatxLike> {
        self.record(Step::Single(u.clone()));
        LocalBackend.stat(u, f, s, c)
    }

    fn copy_file(
        &self,
        from: &Uri,
        to: &Uri,
        options: CopyFileOptions,
        c: OpContext,
    ) -> Request<CopyReceipt> {
        let progress = c.copy_progress.clone();
        let copy = LocalBackend.copy_file(from, to, options, c);
        let trace = self.clone();
        let source = from.clone();
        Box::pin(async move {
            let receipt = copy.await?;
            if let Some(progress) = progress {
                let row = progress.snapshot();
                trace.record(Step::Copied(source, row.attempt, row.logical_bytes, row.total_bytes));
            }
            Ok(receipt)
        })
    }
}

fn uri(p: &Path) -> Result<Uri, hics_fm_core::UriError> {
    Uri::from_absolute_bytes(p.as_os_str().as_encoded_bytes())
}

async fn mixed(second: &Path, expected_bytes: &[u8]) -> TestResult {
    let root = tempfile::tempdir()?;
    let dst = root.path().join("out");
    fs::create_dir(&dst)?;
    let first = root.path().join("first");
    fs::write(&first, b"first")?;
    let length = u64::try_from(expected_bytes.len())?;
    let mut ctx = OpContext::new(DirGeneration(1));
    ctx.batch_directory = Some((uri(&dst)?, Arc::new(fs::File::open(&dst)?)));
    ctx.copy_progress = Some(Arc::new(CopyProgress::default()));
    let parent = LocalBackend
        .stat(&uri(&dst)?, Follow::NoFollow, StatSync::Refresh, ctx.child())
        .await?
        .local_identity;
    let sources = [uri(&first)?, uri(second)?];
    let targets = [uri(&dst.join("a"))?, uri(&dst.join("b"))?];
    let mut requests = Vec::new();
    let mut expected =
        vec![Step::Group(targets.to_vec(), true), Step::Group(sources.to_vec(), false)];
    for ((source, target), (attempt, size)) in
        sources.iter().zip(&targets).zip([(1, 5), (2, length)])
    {
        let mut options = CopyFileOptions::private_data();
        options.expected_source = LocalBackend
            .stat(source, Follow::NoFollow, StatSync::Refresh, ctx.child())
            .await?
            .local_identity;
        options.expected_target_parent = parent;
        requests.push((source.clone(), target.clone(), options, size));
        expected.push(Step::Single(source.clone()));
        expected.push(Step::Copied(source.clone(), attempt, size, Some(size)));
        expected.push(Step::Single(target.clone()));
    }
    let trace = Arc::new(Trace::default());
    let log = root.path().join("journal");
    let engine = OperationEngine::open(log.clone(), trace.clone(), Limits::default()).await?;
    let results = engine.copy_regular_window(requests, vec![], ctx).await?;
    assert!(engine.drain(Duration::from_secs(3)).await, "journal must drain");
    drop(engine);
    let journal = Journal::open_existing(&log, Limits::default())?;
    assert_eq!(results.len(), 2, "mixed window must finish without caller replay");
    for (result, target) in results.into_iter().zip(targets) {
        let receipt = result?;
        assert_eq!(receipt.target, target);
        assert_eq!(journal.state(receipt.op), Some(State::Committed));
    }
    assert_eq!(*trace.steps.lock().unwrap_or_else(std::sync::PoisonError::into_inner), expected);
    assert_eq!(fs::read(dst.join("a"))?, b"first");
    assert_eq!(fs::read(dst.join("b"))?, expected_bytes);
    assert_eq!(fs::read_dir(dst)?.count(), 2);
    Ok(())
}

#[tokio::test]
async fn different_parents_decline_source_probe_without_caller_replay() -> TestResult {
    let other = tempfile::tempdir()?;
    let sample = other.path().join("sample");
    fs::write(&sample, [0x5a; 4096])?;
    mixed(&sample, &[0x5a; 4096]).await
}

#[tokio::test]
async fn mixed_mounts_fall_back_to_individual_source_observations() -> TestResult {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let samples = [("HICS_FM_FAT_SAMPLE", "vfat"), ("HICS_FM_NTFS_SAMPLE", "ntfs3")];
    match std::env::var("HICS_FM_COPY_MOUNTS_GUEST") {
        Err(std::env::VarError::NotPresent)
            if samples.iter().all(|(name, _)| std::env::var_os(name).is_none()) =>
        {
            let other = tempfile::tempdir()?;
            let path = other.path().join(OsStr::from_bytes(b"raw-\xff %23"));
            let bytes = b"\0mixed\xff\n";
            fs::write(&path, bytes)?;
            return mixed(&path, bytes).await;
        },
        Ok(flag) if flag == "1" => {},
        _ => return Err("invalid or incomplete HICS_FM_COPY_MOUNTS_GUEST profile".into()),
    }
    let plan = hics_fm_vfs::mounts::cached_plan()?;
    for (name, filesystem) in samples {
        let path = PathBuf::from(std::env::var_os(name).ok_or(name)?);
        assert!(path.is_absolute(), "{name} must be an absolute path");
        let volume = plan.at(&path).ok_or("missing guest volume")?;
        assert_eq!(volume.key.filesystem.as_slice(), filesystem.as_bytes());
        mixed(&path, &[0x5a; 4096]).await?;
    }
    println!("verified OPS mixed sources vfat ntfs3");
    Ok(())
}
