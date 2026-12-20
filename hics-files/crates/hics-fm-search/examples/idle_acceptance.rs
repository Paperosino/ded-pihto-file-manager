//! Disk-isolated background worker for scripts/idle-acceptance.py.
use std::{
    env,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let home = env::var("HOME")?;
    if !Path::new(&home).starts_with("/var/tmp/dpfm")
        || !Path::new(&home).join(".idle-fixture").is_file()
    {
        return Err("private home required".into());
    }
    let stop = Arc::new(AtomicBool::new(false));
    let done = stop.clone();
    let job = std::thread::spawn(move || {
        hics_fm_search::maintain(
            &hics_fm_search::SearchPaths::from_environment()?,
            || done.load(Ordering::Acquire),
            || println!("committed"),
        )
    });
    std::io::stdin().read_line(&mut String::new())?;
    stop.store(true, Ordering::Release);
    job.thread().unpark();
    job.join().map_err(|_| "worker stopped unexpectedly")??;
    Ok(())
}
