//! Standalone CPU/syscall probes. No Cargo project or runtime needed.
#[path = "../../src/sys/stat_batch/name.rs"]
mod name;
#[path = "../../src/copy/privilege.rs"]
mod privilege;
#[path = "../../src/copy/targets.rs"]
mod targets;
use std::{ffi::CString, fs::File, hint::black_box, io, os::unix::fs::MetadataExt, time::Instant};

const WIDTH: usize = 63;

fn names(rows: &[&[u8]], packed: bool) -> io::Result<()> {
    for chunk in rows.chunks(WIDTH) {
        if packed {
            let slots = name::Packed::new(chunk, || [0u64; 32])?;
            for (name, row) in slots.requests() {
                black_box((name.as_ptr(), row.as_ptr()));
            }
            black_box(slots.outputs().count());
            black_box(slots);
        } else {
            let slots = chunk
                .iter()
                .map(|bytes| Ok((CString::new(*bytes)?, [0u64; 32])))
                .collect::<io::Result<Box<[_]>>>()?;
            for (name, row) in &slots {
                black_box((name.as_ptr(), row.as_ptr()));
            }
            black_box(slots.len());
            black_box(slots);
        }
    }
    Ok(())
}

fn ownership(file: &File, optimized: bool) -> io::Result<()> {
    let source = file.metadata()?;
    for _ in 0..5000 {
        let mode = black_box(0o100644);
        let same = || -> io::Result<bool> {
            let actual = file.metadata()?;
            Ok(actual.uid() == source.uid() && actual.gid() == source.gid())
        };
        let decision = if optimized {
            privilege::special_mode(mode, true, false, same)?
        } else if same()? {
            (mode & 0o6000, false)
        } else {
            (0, mode & 0o6000 != 0)
        };
        assert_eq!(decision, (0, false));
    }
    Ok(())
}

fn pairs(label: &str, run: impl Fn(bool) -> io::Result<()>) -> io::Result<()> {
    run(false)?;
    run(true)?;
    for round in 0..9 {
        let mut elapsed = [0; 2];
        for after in [round % 2 == 1, round % 2 == 0] {
            let start = Instant::now();
            run(after)?;
            elapsed[usize::from(after)] = start.elapsed().as_nanos();
        }
        println!("{label} {} {}", elapsed[0], elapsed[1]);
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let path = std::env::args_os().nth(1).ok_or(io::ErrorKind::InvalidInput)?;
    let file = File::create_new(&path)?;
    std::fs::remove_file(path)?;
    pairs("owner", |after| ownership(&file, after))?;
    for (label, step) in [("decimal", 1), ("mixed", 173)] {
        let rows: Vec<_> =
            (0..5000).map(|i| ((i * step) % 5000).to_string().into_bytes()).collect();
        pairs(label, |after| {
            for group in rows.chunks(64) {
                let mut names = group.iter().map(Vec::as_slice);
                if after {
                    assert!(targets::unique(names), "batch unexpectedly contains duplicates");
                } else {
                    let mut seen = std::collections::HashSet::with_capacity(group.len());
                    assert!(names.all(|name| seen.insert(name)), "reference set found duplicate input");
                }
            }
            Ok(())
        })?;
    }
    for (label, prefix) in [("short", "item-"), ("long", "a-long-uncompressed-backup-name-")] {
        let rows: Vec<_> = (0..10000).map(|i| format!("{prefix}{i}").into_bytes()).collect();
        let refs = rows.iter().map(Vec::as_slice).collect::<Vec<_>>();
        pairs(label, |after| names(&refs, after))?;
    }
    Ok(())
}
