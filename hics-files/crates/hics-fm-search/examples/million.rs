//! Disk-only end-to-end benchmark. Use scripts/search-million.py to isolate the cache.
use serde_json::Value;
use std::{env, fs, path::PathBuf, time::Instant};
fn key(n: u32) -> String {
    format!("doc-{:08x}", n.wrapping_mul(2654435761))
}
fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let root = PathBuf::from(env::var_os("HOME").ok_or("missing fixture")?);
    if !root.starts_with("/var/tmp/dpfm") || !root.join(".million-fixture").is_file() {
        return Err("private fixture required".into());
    }
    println!("data_limit={}", hics_fm_search::limit_index_heap()?);
    let uri = format!("file://{}", root.display());
    let query = |n| -> Result<(Value, f64), Box<dyn std::error::Error + Send + Sync>> {
        let start = Instant::now();
        let result = hics_fm_search::search(
            &hics_fm_search::SearchPaths::from_environment()?,
            &uri,
            &key(n),
            false,
            || false,
        )?;
        Ok((serde_json::from_str(&result)?, start.elapsed().as_secs_f64() * 1000.))
    };
    if env::args().nth(1).as_deref() == Some("build") {
        let start = Instant::now();
        for part in 0..1000u32 {
            let dir = root.join(format!("group-{part:04}"));
            fs::create_dir(&dir)?;
            for n in 0..1000u32 {
                fs::File::create_new(dir.join(format!("{}.txt", key(part * 1000 + n))))?;
            }
        }
        println!("create_seconds={:.3}", start.elapsed().as_secs_f64());
        let start = Instant::now();
        let visited = std::cell::Cell::new(0_u64);
        let needle = key(999999);
        let raw = hics_fm_search::search(
            &hics_fm_search::SearchPaths::from_environment()?,
            &uri,
            &needle,
            true,
            || {
                visited.set(visited.get() + 1);
                false
            },
        )?;
        let elapsed = start.elapsed().as_secs_f64();
        let walk: Value = serde_json::from_str(&raw)?;
        if walk["indexed"] != false
            || walk["scanIncomplete"] != false
            || walk["errors"] != 0
            || walk["visited"] != 1_001_001
            || walk["rows"].as_array().map(Vec::len) != Some(1)
            || walk["rows"][0]["name"] != format!("{needle}.txt")
            || visited.get() < 1_001_001
        {
            return Err(format!("invalid unindexed walk {walk}").into());
        }
        println!("walk visited=1001001 indexed=false elapsed={elapsed:.6}");
        let start = Instant::now();
        let mut previous = 0;
        loop {
            let (v, _) = query(999999)?;
            let count = v["visited"].as_u64().ok_or("invalid counter")?;
            println!(
                "visited={count} resumed={} elapsed={:.3}",
                v["resumed"],
                start.elapsed().as_secs_f64()
            );
            if count <= previous || v["errors"] != 0 {
                return Err("scan failed to progress".into());
            }
            previous = count;
            if v["partial"] == false {
                assert_eq!(count, 1_001_001);
                assert_eq!(v["rows"][0]["name"], format!("{}.txt", key(999999)));
                break;
            }
        }
    } else {
        let mut timings = Vec::new();
        for i in 0..=50 {
            let n = (i * 19997) % 1_000_000;
            let (result, ms) = query(n)?;
            assert_eq!(result["reused"], true);
            assert_eq!(result["partial"], false);
            assert_eq!(result["rows"].as_array().map(Vec::len), Some(1));
            assert_eq!(result["rows"][0]["name"], format!("{}.txt", key(n)));
            if i == 0 {
                println!("cold_reader_ms={ms:.3}");
            } else {
                timings.push(ms);
            }
        }
        timings.sort_by(f64::total_cmp);
        println!(
            "warm_n=50 p50_ms={:.3} p95_ms={:.3} max_ms={:.3}",
            timings[24], timings[47], timings[49]
        );
        for digits in [4usize, 2] {
            let mut expected = std::collections::HashMap::new();
            for n in 0..1_000_000 {
                let label = key(n);
                *expected.entry(label[..4 + digits].to_string()).or_insert(0usize) += 1;
            }
            let mut ms = Vec::new();
            let mut counts = Vec::new();
            for n in 0..50u32 {
                let label = key(n * 19997);
                let prefix = &label[..4 + digits];
                let start = Instant::now();
                let response = hics_fm_search::search(
                    &hics_fm_search::SearchPaths::from_environment()?,
                    &uri,
                    prefix,
                    false,
                    || false,
                )?;
                ms.push(start.elapsed().as_secs_f64() * 1000.);
                let v: Value = serde_json::from_str(&response)?;
                let rows = v["rows"].as_array().ok_or("rows")?;
                assert_eq!(v["partial"], false);
                assert_eq!(rows.len(), expected[prefix]);
                assert!(
                    rows.iter()
                        .all(|r| r["name"].as_str().is_some_and(|name| name.starts_with(prefix)))
                );
                counts.push(rows.len());
            }
            ms.sort_by(f64::total_cmp);
            counts.sort_unstable();
            println!(
                "prefix_digits={digits} hits={}..{} n=50 p50_ms={:.3} p95_ms={:.3} max_ms={:.3}",
                counts[0], counts[49], ms[24], ms[47], ms[49]
            );
        }
    }
    for line in fs::read_to_string("/proc/self/status")?
        .lines()
        .filter(|s| s.starts_with("VmHWM:") || s.starts_with("VmData:"))
    {
        println!("{line}");
    }
    Ok(())
}
