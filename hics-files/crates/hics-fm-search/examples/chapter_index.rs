//! Measure a fresh index and a single addition through the same indexed query.
use hics_fm_search::{SearchPaths, search};
use serde_json::Value;
use std::{env, fs, path::PathBuf, time::Instant};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
fn cpu_ticks() -> Result<u64> {
    let stat = fs::read_to_string("/proc/self/stat")?;
    let tail = stat.rsplit_once(')').ok_or("stat")?.1;
    let mut fields = tail.split_whitespace().skip(11);
    let user: u64 = fields.next().ok_or("utime")?.parse()?;
    Ok(user + fields.next().ok_or("stime")?.parse::<u64>()?)
}
fn main() -> Result<()> {
    let home = PathBuf::from(env::var_os("HOME").ok_or("home")?).canonicalize()?;
    if !home.starts_with("/var/tmp/dpfm") || !home.join(".chapter-index").is_file() {
        return Err("isolated fixture required".into());
    }
    let root = home.join("source");
    fs::create_dir(&root)?;
    for n in 0..100_000 {
        fs::File::create(root.join(format!("item-{n:06}.txt")))?;
    }
    let uri = hics_fm_core::Uri::from_absolute_bytes(root.as_os_str().as_encoded_bytes())?;
    let paths = SearchPaths::from_environment()?;
    let query = |needle: &str| -> Result<Value> {
        let mut previous = 0;
        loop {
            let v: Value =
                serde_json::from_str(&search(&paths, uri.as_str(), needle, false, || false)?)?;
            let count = v["visited"].as_u64().ok_or("no count")?;
            if v["errors"] != 0 || v["indexed"] != true {
                return Err("not indexed".into());
            }
            if v["partial"] == false {
                if v["rows"].as_array().map(Vec::len) != Some(1) || v["rows"][0]["name"] != needle {
                    return Err("incorrect results".into());
                }
                return Ok(v);
            }
            if count <= previous {
                return Err("stalled index".into());
            }
            previous = count;
        }
    };
    let cpu = cpu_ticks()?;
    let start = Instant::now();
    let first = query("item-099999.txt")?;
    let ns = start.elapsed().as_nanos();
    if first["visited"] != 100001 || first["reused"] == true {
        return Err(format!("not a fresh scan {first}").into());
    }
    println!("initial {ns} ticks={}", cpu_ticks()? - cpu);
    let needle = "new-chapter-entry.txt";
    let mut started = None;
    let mut result = None;
    let deadline = Instant::now() + std::time::Duration::from_secs(60);
    hics_fm_search::follow(
        &paths,
        uri.as_str(),
        needle,
        false,
        || Instant::now() >= deadline,
        |raw| {
            if let Some(t) = started {
                result = Some((Instant::now().duration_since(t), raw));
                return false;
            }
            let Ok(warm) = serde_json::from_str::<Value>(&raw) else { return false };
            if warm["reused"] != true || warm["rows"] != serde_json::json!([]) {
                return false;
            }
            started = Some(Instant::now());
            fs::File::create_new(root.join(needle)).is_ok()
        },
    )?;
    let (elapsed, raw) = result.ok_or("no update on warm subscription")?;
    let updated: Value = serde_json::from_str(&raw)?;
    if updated["refreshed"] != 1
        || updated["errors"] != 0
        || updated["partial"] != false
        || updated["rows"][0]["name"] != needle
        || updated["rows"].as_array().map(Vec::len) != Some(1)
    {
        return Err(format!("invalid refresh {updated}").into());
    }
    println!("update {} visited={}", elapsed.as_nanos(), updated["visited"]);
    Ok(())
}
