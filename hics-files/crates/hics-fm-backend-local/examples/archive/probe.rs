//! Backend timings, excluding process startup and fixture preparation.
use hics_fm_backend_archive::{Address, Archive, ExtractionOptions, archive_process};
use hics_fm_core::DirGeneration;
use hics_fm_vfs::OpContext;
use std::{fs::File, process::Command, time::Instant};

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

pub(super) fn run() -> Result {
    if cfg!(debug_assertions) {
        return Err("archive budgets require --release".into());
    }
    let exe = std::env::current_exe()?;
    let cli = exe
        .parent()
        .and_then(|dir| dir.parent())
        .ok_or("missing release directory")?
        .join("hics-fm-cli");
    let status = Command::new("python3")
        .args(["-I", "-B", "-c", include_str!("archive_budgets.py")])
        .arg(exe)
        .arg(cli)
        .status()?;
    if !status.success() {
        return Err("archive budget check failed".into());
    }
    Ok(())
}

pub(super) fn probe() -> Result {
    if let Some(ok) = archive_process() {
        return if ok { Ok(()) } else { Err("archive worker failed".into()) };
    }
    let args: Vec<_> = std::env::args().skip(2).collect();
    let [uri, mode] = args.as_slice() else {
        return Err("expected archive URI and operation".into());
    };
    let addr = Address::parse(uri, 1)?;
    let start = Instant::now();
    let archive = Archive::open(addr)?;
    let open = start.elapsed();
    if archive.truncated() {
        return Err("truncated archive".into());
    }
    if mode == "list" {
        let listing = Instant::now();
        let entries = archive.list()?;
        println!("{} {} {}", open.as_nanos(), listing.elapsed().as_nanos(), entries.len());
    } else {
        let mut options = ExtractionOptions::default();
        options.max_total_bytes = 1000 * (5 << 20);
        let ctx = OpContext::new(DirGeneration(1));
        let extraction = archive.plan(options, &ctx)?;
        let planned = start.elapsed();
        extraction.write(&File::open(mode)?, &ctx, |_| Ok(()))?;
        let total = start.elapsed();
        // Keep logging outside the budget and the single-number stdout protocol.
        eprintln!(
            "archive-extract open_ns={} plan_ns={} write_ns={} total_ns={}",
            open.as_nanos(),
            (planned - open).as_nanos(),
            (total - planned).as_nanos(),
            total.as_nanos()
        );
        println!("{}", total.as_nanos());
    }
    Ok(())
}
