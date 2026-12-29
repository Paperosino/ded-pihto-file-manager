//! F-01 disk fixtures. Benchmarks cover the local VFS, excluding GUI and journal.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{CopyFileOptions, OpContext, VfsBackend};
use serde_json::json;
use std::{
    env, fs,
    io::{self, Read, Write},
    path::Path,
    process::Command,
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Copy)]
struct TreeGen {
    count: usize,
    bytes: usize,
    seed: u64,
}

struct Sample {
    ns: u64,
    windows: usize,
    batched: usize,
}
impl TreeGen {
    fn new(name: &str, seed: u64) -> Result<Self> {
        let (count, bytes) = match name {
            "many-small" => (5000, 4096),
            "many-large" => (1000, 5 << 20),
            "many-tiny" => (100_000, 1024),
            "single-nvme" => (1, 10 << 30),
            _ => return Err("unknown testkit copy fixture".into()),
        };
        Ok(Self { count, bytes, seed })
    }
    fn total(self) -> usize {
        self.count * self.bytes
    }
    fn fill(self, index: usize, buf: &mut [u8]) -> Result<()> {
        // SplitMix64 produces repeatable, distinct blocks even on a compressing filesystem.
        let mut x = self.seed.wrapping_add(u64::try_from(index)?.rotate_left(32));
        for word in buf.as_chunks_mut::<8>().0 {
            x = x.wrapping_add(0x9e3779b97f4a7c15);
            let mut z = x;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
            word.copy_from_slice(&(z ^ (z >> 31)).to_le_bytes());
        }
        Ok(())
    }
    fn blocks(
        self,
        index: usize,
        buf: &mut [u8],
        mut visit: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> Result<()> {
        let mut remaining = self.bytes;
        let mut key = index;
        while remaining != 0 {
            let size = remaining.min(buf.len());
            let chunk =
                buf.get_mut(..size).filter(|s| !s.is_empty()).ok_or("empty copy fixture buffer")?;
            self.fill(key, chunk)?;
            visit(chunk)?;
            remaining -= size;
            key += self.count;
        }
        Ok(())
    }
    fn populate(self, dir: &Path) -> Result<()> {
        let mut buf = vec![0; self.bytes.min(8 << 20)];
        for i in 0..self.count {
            let mut file = fs::File::create_new(dir.join(i.to_string()))?;
            self.blocks(i, &mut buf, |block| file.write_all(block))?;
        }
        Ok(())
    }
    fn check(self, dir: &Path) -> Result<()> {
        if fs::read_dir(dir)?.count() != self.count {
            return Err("wrong file count".into());
        }
        let mut buf = vec![0; self.bytes.min(8 << 20)];
        let mut actual = vec![0; buf.len()];
        for i in 0..self.count {
            let file = dir.join(i.to_string());
            let meta = file.symlink_metadata()?;
            if !meta.is_file() || meta.len() != u64::try_from(self.bytes)? {
                return Err(format!(
                    "invalid file {i}, expected {} bytes, seed {}",
                    self.bytes, self.seed
                )
                .into());
            }
            let mut reader = fs::File::open(file)?;
            self.blocks(i, &mut buf, |expected| {
                let bytes = actual
                    .get_mut(..expected.len())
                    .ok_or_else(|| io::Error::other("short verification buffer"))?;
                reader.read_exact(bytes)?;
                if bytes != expected {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("invalid file {i}, seed {}", self.seed),
                    ));
                }
                Ok(())
            })?;
        }
        Ok(())
    }
}

fn version(tool: &str) -> Result<String> {
    let output = Command::new(tool).arg("--version").env("LC_ALL", "C").output()?;
    if !output.status.success() {
        return Err(format!("{tool} --version failed").into());
    }
    Ok(std::str::from_utf8(&output.stdout)?.lines().next().ok_or("missing version")?.to_owned())
}
fn uri(p: &Path) -> Result<Uri> {
    Ok(Uri::from_absolute_bytes(p.as_os_str().as_encoded_bytes())?)
}

async fn sample(tree: TreeGen, src: &Path, tool: &str, cold: bool) -> Result<Sample> {
    let mut windows = 0;
    let mut batched = 0;
    let dest = tempfile::tempdir_in(src.parent().ok_or("missing parent")?)?;
    let mut files = Vec::with_capacity(tree.count);
    for i in 0..tree.count {
        let path = src.join(i.to_string());
        if cold {
            let f = fs::File::open(&path)?;
            f.sync_all()?;
            rustix::fs::fadvise(&f, 0, None, rustix::fs::Advice::DontNeed)?;
        } else {
            io::copy(&mut fs::File::open(&path)?, &mut io::sink())?;
        }
        files.push((uri(&path)?, uri(&dest.path().join(i.to_string()))?));
    }
    let target = uri(dest.path())?;
    let mut ctx = OpContext::new(DirGeneration(1));
    let start = Instant::now();
    if tool == "vfs" {
        ctx.batch_directory = hics_fm_backend_local::batch_directory(target.clone(), ctx.child())
            .await
            .map(|fd| (target, fd));
        for window in files.chunks(64) {
            if tree.bytes <= 1024 * 1024 {
                let results = LocalBackend.copy_private_window(window, ctx.child()).await?;
                if !results.is_empty() {
                    let attempted = results.len();
                    for result in results {
                        std::hint::black_box(result?);
                    }
                    if attempted != window.len() {
                        return Err("short VFS window without failure".into());
                    }
                    windows += 1;
                    batched += attempted;
                    continue;
                }
            }
            for (from, to) in window {
                std::hint::black_box(
                    LocalBackend
                        .copy_file(from, to, CopyFileOptions::private_data(), ctx.child())
                        .await?,
                );
            }
        }
    } else {
        let mut cmd = Command::new(tool);
        if tool == "cp" {
            cmd.args(["-R", "--reflink=auto", "--"]);
        } else {
            cmd.args(["-r", "--"]);
        }
        let status = cmd.arg(src.join(".")).arg(dest.path()).status()?;
        if !status.success() {
            return Err(format!("{tool} failed: {status}").into());
        }
    }
    let ns = u64::try_from(start.elapsed().as_nanos())?;
    tree.check(dest.path())?;
    drop(ctx);
    dest.close()?;
    Ok(Sample { ns, windows, batched })
}

async fn run(seed: u64) -> Result<()> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    let [action, name] = args.as_slice() else {
        return Err(
            "usage: verify|verify-cold|bench|cold many-small|many-large|many-tiny|single-nvme"
                .into(),
        );
    };
    let tree = TreeGen::new(name, seed)?;
    let cold = matches!(action.as_str(), "cold" | "verify-cold");
    let verify = matches!(action.as_str(), "verify" | "verify-cold");
    if !verify
        && (!matches!(action.as_str(), "bench" | "cold")
            || env::var("HICS_F01_RUNNER").as_deref() != Ok("dedicated")
            || cfg!(debug_assertions))
    {
        return Err("timing requires a dedicated release runner; use verify for correctness".into());
    }
    let root = env::temp_dir().canonicalize()?;
    let space = rustix::fs::statvfs(&root)?;
    if rustix::fs::statfs(&root)?.f_type == libc::TMPFS_MAGIC
        || space.f_bavail.saturating_mul(space.f_frsize)
            < 2 * u64::try_from(tree.total())? + (1 << 30)
    {
        return Err("need disk space for source, output and 1 GiB reserve".into());
    }
    let mut report = json!({
        "name": name, "files": tree.count, "bytes": tree.total(), "seed": seed,
        "versions": {"cp":version("cp")?, "rsync":version("rsync")?},
        "mode":action, "unstable":cold
    });
    let fields = report.as_object_mut().ok_or("invalid benchmark report")?;
    if !verify {
        let meta=Command::new("python3").args(["-B","-c","import json,os,perf_gate; print(json.dumps(perf_gate.environment(os.environ['TMPDIR'])))"])
            .env("TMPDIR",&root)
            .current_dir("scripts").output()?;
        if !meta.status.success() {
            return Err(String::from_utf8_lossy(&meta.stderr).into_owned().into());
        }
        fields.insert("environment".into(), serde_json::from_slice(&meta.stdout)?);
    }
    let source = tempfile::tempdir_in(root)?;
    tree.populate(source.path())?;
    tree.check(source.path())?;
    let tools = ["vfs", "cp", "rsync"];
    let mut samples = [Vec::new(), Vec::new(), Vec::new()];
    if !verify {
        for tool in tools {
            let mut warm = Duration::ZERO;
            while warm < Duration::from_secs(3) {
                warm += Duration::from_nanos(sample(tree, source.path(), tool, cold).await?.ns);
            }
        }
    }
    let mut batches = Vec::new();
    for round in 0..if verify { 1 } else { 30 } {
        for offset in 0..3 {
            let i = (round + offset) % 3;
            let tool = *tools.get(i).ok_or("invalid benchmark rotation")?;
            let measurement = sample(tree, source.path(), tool, cold).await?;
            samples.get_mut(i).ok_or("missing benchmark series")?.push(measurement.ns);
            if tool == "vfs" {
                batches.push(json!({
                    "ns": measurement.ns,
                    "windows": measurement.windows,
                    "items": measurement.batched,
                    "fallback": tree.count - measurement.batched,
                }));
            }
        }
    }
    tree.check(source.path())?;
    source.close()?;
    fields.insert("vfs_batches".into(), json!(batches));
    if verify {
        for (tool, data) in tools.into_iter().zip(&samples) {
            fields.insert(tool.into(), json!({"runs": 1, "samples_ns": data}));
        }
    }
    if !verify {
        for (tool, data) in tools.into_iter().zip(samples) {
            fields.insert(tool.into(), timing_sample(data)?);
        }
    }
    writeln!(io::stdout().lock(), "{report}")?;
    Ok(())
}

fn timing_sample(mut data: Vec<u64>) -> Result<serde_json::Value> {
    data.sort_unstable();
    let series: &[u64; 30] = data.as_slice().try_into()?;
    let [.., p95, _] = series;
    let (lower, upper) = series.split_at_checked(15).ok_or("missing median")?;
    let median =
        lower.last().zip(upper.first()).map(|(&a, &b)| a.midpoint(b)).ok_or("missing median")?;
    Ok(json!({"runs":30,"median_ns":median,"p95_ns":p95,"samples_ns":data}))
}

#[tokio::main(worker_threads = 2)]
async fn main() -> Result<()> {
    let seed = match env::var("HICS_F01_SEED") {
        Ok(s) => s.parse()?,
        Err(env::VarError::NotPresent) => 0xf01,
        Err(e) => return Err(e.into()),
    };
    run(seed).await.map_err(|e| format!("F-01 seed {seed}: {e}").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nvme_fixture_uses_distinct_blocks_and_a_short_tail() -> Result<()> {
        let tree = TreeGen::new("single-nvme", 87)?;
        assert_eq!(tree.total(), 10 << 30);
        let small = TreeGen { bytes: 40, ..tree };
        let mut chunks = Vec::new();
        small.blocks(0, &mut [0; 16], |block| {
            chunks.push(block.to_vec());
            Ok(())
        })?;
        assert_eq!(chunks.iter().map(Vec::len).collect::<Vec<_>>(), [16, 16, 8]);
        assert_ne!(chunks.first(), chunks.get(1));
        let dir = tempfile::tempdir()?;
        small.populate(dir.path())?;
        small.check(dir.path())?;
        let path = dir.path().join("0");
        assert!(
            small.blocks(0, &mut [], |_| Ok(())).is_err(),
            "empty scratch must not loop forever"
        );
        let mut bytes = fs::read(&path)?;
        *bytes.last_mut().ok_or("short fixture")? ^= 1;
        fs::write(&path, bytes)?;
        assert!(small.check(dir.path()).is_err(), "last-byte corruption must fail verification");
        Ok(())
    }

    #[test]
    fn sample_contract() -> Result<()> {
        let sample = timing_sample((1..=30).rev().collect())?;
        assert_eq!(sample.get("median_ns"), Some(&json!(15)), "rounded down midpoint");
        assert_eq!(sample.get("p95_ns"), Some(&json!(29)), "nearest rank");
        assert_eq!(
            timing_sample(vec![u64::MAX; 30])?.get("median_ns"),
            Some(&json!(u64::MAX)),
            "no overflow"
        );
        for count in [29, 31] {
            assert!(timing_sample(vec![0; count]).is_err(), "unexpected count {count}");
        }
        Ok(())
    }
    #[test]
    fn seed_replays_and_detects_same_size_corruption() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let tree = TreeGen { count: 4, bytes: 4096, seed: 87 };
        tree.populate(dir.path())?;
        tree.check(dir.path())?;
        let other = TreeGen { seed: 88, ..tree };
        assert!(other.check(dir.path()).is_err(), "seed 88 reproduced seed 87 unexpectedly");
        let file = dir.path().join("2");
        let mut bytes = fs::read(&file)?;
        bytes[3] ^= 1;
        fs::write(file, bytes)?;
        let failure =
            tree.check(dir.path()).err().ok_or("seed 87 accepted modified byte in file 2")?;
        assert!(
            failure.to_string().contains("seed 87"),
            "missing replay seed for file 2 in {failure}"
        );
        Ok(())
    }

    #[test]
    fn workload_dimensions_cover_both_reference_trees() -> Result<()> {
        for (name, count, bytes) in [("many-small", 5000, 4096), ("many-large", 1000, 5_242_880)] {
            let tree = TreeGen::new(name, 87)?;
            assert_eq!((tree.count, tree.bytes), (count, bytes), "F-01 dimensions for {name}");
        }
        Ok(())
    }
}
