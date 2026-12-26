"""Run named, deterministic concurrency and in-memory extraction contracts."""
import argparse
import json
import os
import re
from pathlib import Path
import subprocess
import tempfile

from core_isolation import trace


def models():
    result = subprocess.run([
        "cargo", "test", "--offline", "--locked", "--manifest-path", "qa/loom/Cargo.toml",
        "--release", "--lib", "--", "--test-threads=1"], text=True, stdout=subprocess.PIPE, timeout=300,
        env={**os.environ, "LOOM_MAX_PREEMPTIONS": "2",
             "CARGO_TARGET_DIR": str(Path(os.environ.get("CARGO_TARGET_DIR", "target")).resolve() / "loom")})
    log = result.stdout
    if result.returncode:
        raise ValueError(log[-1500:])
    for name in ("discarded_callback_stops_subscription", "concurrent_hints_share_one_timer_and_flush",
                 "old_callback_never_updates_replacement",
                 "acknowledged_batches_keep_order_through_overflow"):
        if f"test tests::{name} ... ok" not in log.splitlines():
            raise ValueError(f"missing model {name}")
    print("PASS watch interleavings")


def archives():
    artifacts = subprocess.check_output([
        "cargo", "test", "--locked", "--offline", "-p", "hics-fm-backend-archive",
        "--lib", "--no-run", "--message-format=json"], timeout=600)
    binary, = [v["executable"] for v in map(json.loads, artifacts.splitlines())
               if v.get("executable") and v["target"]["name"] == "hics_fm_backend_archive"]
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        events, log, count = trace(work, [binary, "memory_contract::", "--test-threads=1"])
        # ZIP DOS timestamps use chrono::Local. Permit only read-only zone
        # lookup and metadata, not writes or arbitrary file opens.
        zone = re.compile(r'^\d+\s+(?:openat\(AT_FDCWD, "/etc/localtime", O_RDONLY\|O_CLOEXEC\)'
                          r'|statx\(AT_FDCWD, "/etc/localtime", |statx\(\d+, "", )')
        events = [line for line in events if not zone.match(line)]
        if events or count != 4 or set(work.iterdir()) != {work / "trace"}:
            raise ValueError("unexpected archive test count or host I/O")
        for name in ("zip_conflict_never_publishes_earlier_members",
                     "tar_link_refusal_preserves_entire_namespace",
                     "seven_zip_refusal_preserves_entire_namespace",
                     "bounded_sink_refuses_overflow_without_partial_append"):
            if f"test memory_contract::tests::{name} ... ok".encode() not in log.splitlines():
                raise ValueError(f"missing extraction test {name}")
    print("PASS archive memory effects")


def archive_fuzz_targets():
    """Run the three libFuzzer binaries and reject real filesystem writes."""
    root = Path(__file__).resolve().parents[1]
    targets = root / "fuzz/archive/fuzz_targets"
    for name in ("archive_zip", "archive_tar", "archive_7z"):
        source = targets / f"{name}.rs"
        text = source.read_text()
        if "fuzz_extract" not in text or "std::fs" in text or "File::" in text:
            raise ValueError(f"{name}: target must use the bounded FakeVfs path")
    with tempfile.TemporaryDirectory(prefix="archive-fuzz-", dir="/var/tmp/dpfm/tmp") as tmp:
        work = Path(tmp)
        target_dir = work / "target"
        env = {**os.environ, "CARGO_TARGET_DIR": str(target_dir), "CARGO_BUILD_JOBS": "1",
               "RUSTFLAGS": "-C debuginfo=0"}
        subprocess.run([
            "cargo", "+nightly", "build", "--offline", "--locked",
            "--manifest-path", str(root / "fuzz/archive/Cargo.toml"), "--bins",
        ], cwd=root, env=env, check=True, timeout=600, stdout=subprocess.PIPE)
        for name in ("archive_zip", "archive_tar", "archive_7z"):
            binary = target_dir / "debug" / name
            log = work / f"{name}.trace"
            run = subprocess.run([
                "strace", "-f", "-qq", "-e", "trace=%file", "-o", str(log),
                str(binary), "-runs=1", "-seed=31415", "-rss_limit_mb=2048", "-timeout=25",
            ], cwd=work, env=env, check=True, timeout=60, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
            if b"Done 2 runs" not in run.stdout:
                raise ValueError(f"{name}: target did not execute both inputs")
            for line in log.read_text(errors="replace").splitlines():
                if re.search(r"O_WRONLY|O_RDWR|O_CREAT|\bcreat\(|\bunlink\(|\brename\(|\bmkdir\(", line):
                    if not re.search(r"/dev/null|/proc/|/sys/", line):
                        raise ValueError(f"{name}: real filesystem write: {line[:200]}")
    print("PASS archive fuzz targets use FakeVfs")


if __name__ == "__main__":
    if os.geteuid() == 0:
        raise SystemExit("unprivileged runner required")
    parser = argparse.ArgumentParser()
    parser.add_argument("--archives-only", action="store_true")
    if not parser.parse_args().archives_only:
        models()
    archives()
    archive_fuzz_targets()
