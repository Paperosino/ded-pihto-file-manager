//! Run under strace -f -e execve. All paths are private, including XDG trash.
use hics_fm_backend_local::{LocalBackend, trash};
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{Follow, OpContext, StatSync, VfsBackend};
use std::{fs, os::unix::ffi::OsStrExt, process::ExitCode, time::Instant};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn main() -> ExitCode {
    if let Some(code) = hics_fm_backend_local::mounted_read_process() {
        return code;
    }
    std::process::Termination::report(run())
}
fn run() -> Result<()> {
    hics_fm_backend_local::install_mount_reader();
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(batch())
}
fn cx() -> OpContext {
    OpContext::new(DirGeneration(1))
}
async fn batch() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let data = dir.path().join("data");
    fs::create_dir(&data)?;
    trash::install_data_home(&data)?;
    let mut inputs = Vec::new();
    for i in 0u32..100 {
        let path = dir.path().join(format!("case-{i}"));
        fs::write(&path, i.to_le_bytes())?;
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        let id = LocalBackend
            .stat(&uri, Follow::NoFollow, StatSync::Refresh, cx())
            .await?
            .local_identity
            .ok_or("identity")?;
        inputs.push((path, uri, id, i));
    }
    let (_, uri, id, _) = &inputs[0];
    hics_fm_backend_local::inspect_file(uri.clone(), *id, cx()).await?;
    LocalBackend.access_acl(uri, cx()).await?;
    let start = Instant::now();
    let mut receipts = Vec::new();
    for (_, uri, id, _) in &inputs {
        receipts.push(LocalBackend.trash_checked(uri, *id, cx()).await?);
    }
    let elapsed = start.elapsed();
    let entries = trash::panel_entries(true, cx()).await?;
    assert_eq!(entries.rows.len(), inputs.len(), "{:?}", entries.problems);
    assert!(entries.problems.is_empty(), "issues: {:?}", entries.problems);
    for ((path, _, _, i), receipt) in inputs.iter().zip(receipts) {
        assert!(!path.try_exists()?, "source retained: {path:?}");
        let payload =
            std::path::Path::new(std::ffi::OsStr::from_bytes(receipt.payload.local_bytes()));
        assert_eq!(fs::read(payload)?, i.to_le_bytes(), "payload {payload:?}");
        let row = entries
            .rows
            .iter()
            .find(|r| r.entry.object_path == payload)
            .ok_or("missing receipt")?;
        assert_eq!(&row.entry.original, path);
    }
    println!("PASS local checked trash count={} elapsed_us={}", inputs.len(), elapsed.as_micros());
    Ok(())
}
