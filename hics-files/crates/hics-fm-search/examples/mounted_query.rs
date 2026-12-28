//! Exercise the real saved-query path against the private mounted-mkdir fixture.
use hics_fm_core::DirGeneration;
use hics_fm_search::saved::portable_checked;
use hics_fm_vfs::{OpContext, VfsError};
use std::{
    fs,
    process::ExitCode,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn main() -> ExitCode {
    if let Some(code) = hics_fm_backend_local::mounted_read_process() {
        return code;
    }
    std::thread::Builder::new()
        .name("query-probe".into())
        .spawn(|| std::process::Termination::report(run()))
        .map_or_else(|_| ExitCode::FAILURE, |worker| worker.join().unwrap_or(ExitCode::FAILURE))
}
fn run() -> Result<()> {
    hics_fm_backend_local::install_mount_reader();
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(exercise())
}

async fn exercise() -> Result<()> {
    let dir = std::path::PathBuf::from(std::env::args_os().nth(1).ok_or("missing fixture")?);
    if !dir.is_absolute() {
        return Err("absolute fixture required".into());
    }
    for case in ["cancel", "timeout"] {
        let name = format!("query-{case}.hicsquery");
        let marker = dir.join("backing").join(format!("entered-{name}"));
        let release = dir.join("backing").join(format!("release-{name}"));
        let path = dir.join("mount").join(&name);
        let mut cx = OpContext::new(DirGeneration(1));
        cx.deadline = Some(Instant::now() + Duration::from_secs(2));
        let token = cx.cancellation.clone();
        let stopped = async {
            while !marker.try_exists()? {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            if case == "cancel" {
                token.cancel();
            }
            Ok::<_, std::io::Error>(())
        };
        let (result, entered) = tokio::time::timeout(Duration::from_secs(4), async {
            tokio::join!(portable_checked(&path, cx), stopped)
        })
        .await?;
        entered?;
        fs::write(&release, b"ok")?;
        match (case, result) {
            ("cancel", Err(VfsError::Cancelled)) | ("timeout", Err(VfsError::Timeout)) => (),
            _ => return Err("unexpected query result".into()),
        }
        println!("PASS supervised portable query {case}");
    }
    let query = dir.join("valid.hicsquery");
    fs::write(
        &query,
        format!(
            "[[search]]\nid='find'\nname='Find'\nquery='needle'\nscope='subtree:{}'\nicon='folder'\nshow_in_places=true\n",
            dir.display()
        ),
    )?;
    assert_eq!(portable_checked(&query, OpContext::new(DirGeneration(2))).await?.id, "find");
    println!("PASS local query after mounted query cancellation and timeout");
    let alias = dir.join("query-link");
    std::os::unix::fs::symlink(&query, &alias)?;
    let cx = || OpContext::new(DirGeneration(3));
    assert!(portable_checked(&alias, cx()).await.is_err());
    let file = fs::OpenOptions::new().append(true).open(&query)?;
    let padding = 1024 * 1024 - usize::try_from(file.metadata()?.len())?;
    use std::io::Write;
    (&file).write_all(&vec![b' '; padding])?;
    assert_eq!(portable_checked(&query, cx()).await?.id, "find");
    (&file).write_all(b" ")?;
    assert!(matches!(portable_checked(&query, cx()).await, Err(VfsError::InvalidInput(_))));
    println!("PASS portable query exact limit overflow and final link");
    guard_scope(&dir)
}

fn guard_scope(dir: &std::path::Path) -> Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let paths = hics_fm_search::SearchPaths::new(dir.join("config"), dir.join("cache"))?;
    let alias = dir.join("scope-link");
    std::os::unix::fs::symlink("mount", &alias)?;
    let marker = dir.join("backing/scope-lookup");
    for parent in [dir.join("mount"), alias] {
        let path = parent.join("forbidden-scope");
        let uri = hics_fm_core::Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        let report = hics_fm_search::search(&paths, uri.as_str(), "needle", true, || false)?;
        let result: serde_json::Value = serde_json::from_str(&report)?;
        assert_eq!(result["rootUnavailable"], true);
        assert!(!marker.try_exists()?);
    }
    // Prove the marker would actually have detected the forbidden lookup.
    assert!(fs::metadata(dir.join("mount/forbidden-scope")).is_err());
    assert!(marker.try_exists()?);
    println!("PASS search rejected direct and aliased mounted scope before lookup");
    Ok(())
}
