"""Linux CI guard for REQ-ARC-004 and REQ-TEST-020."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import tomllib

CORE = Path("crates/hics-fm-core")
FORBIDDEN = re.compile(
    r"\b(?:std|tokio)::(?:fs|net|process::Command)\b|\b(?:libc|rustix|tempfile)\b"
    r"|\bstd::\{[^}]*(?:\bfs\b|\bnet\b)|process::Command|include_(?:bytes|str)!"
    r"|\.(?:exists|try_exists|is_file|canonicalize|read_dir)\("
)


def check_source():
    manifest = tomllib.loads((CORE / "Cargo.toml").read_text())
    allowed = {"num-traits", "unicode-segmentation", "regex", "hics-fm-unicode", "thiserror"}
    if (manifest["dependencies"].keys() - allowed or manifest.get("dev-dependencies")
            or manifest.get("build-dependencies") or manifest.get("target")):
        raise ValueError("review new core dependencies for I/O")
    for path in CORE.rglob("*.rs"):
        code = re.sub(r"(?m)^\s*//.*$", "", path.read_text())
        match = FORBIDDEN.search(re.sub(r"\s*::\s*", "::", code))
        if match:
            raise ValueError(f"{path}: {match.group()}")
    print("PASS core source isolation", flush=True)


def trace(work, command):
    log = work / "trace"
    env = dict(PATH=os.environ["PATH"], LC_ALL="C", HOME=str(work), TMPDIR=str(work))
    # Avoid glibc heap trimming reading /proc/sys/vm/overcommit_memory on free.
    env["GLIBC_TUNABLES"] = "glibc.malloc.trim_threshold=67108864"
    run = subprocess.run(["strace", "-f", "-qq", "-e", "trace=%file,%network,write",
                          "-s", "120", "-o", str(log), *command],
                         cwd=work, env=env, stdout=subprocess.PIPE, check=True, timeout=60)
    data = log.read_text(errors="replace")
    start = re.search(r'write\(1, "[^"]*running (\d+) tests?\\n', data)
    if not start or not int(start[1]):
        raise ValueError("missing test start in trace")
    events = [line for line in data[start.end():].splitlines()[1:]
              if not re.match(r"^\d+\s+write\([12],", line)]
    return events, run.stdout, int(start[1])


def main():
    check_source()
    artifacts = subprocess.check_output([
        "cargo", "test", "--offline", "--locked", "-p", "hics-fm-core",
        "--lib", "--tests", "--no-run", "--message-format=json"])
    bins = {item["target"]["name"]: item["executable"]
            for item in map(json.loads, artifacts.splitlines()) if item.get("executable")}
    required = {"hics_fm_core"} | {p.stem for p in (CORE / "tests").glob("*.rs")}
    if required - bins.keys():
        raise ValueError(f"missing binaries {required - bins.keys()}")
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        control = 'import os;os.write(1,b"running 1 test\\n");open("control","w").close()'
        events, _, _ = trace(work, [sys.executable, "-IS", "-c", control])
        if not any('"control"' in line and "open" in line for line in events):
            raise ValueError("missed deliberate filesystem access")
        for name, binary in sorted(bins.items()):
            events, output, count = trace(work, [binary, "--test-threads=1"])
            if events:
                raise ValueError(f"{name}: {events[:3]}")
            if f"test result: ok. {count} passed; 0 failed; 0 ignored".encode() not in output:
                raise ValueError(f"{name}: incomplete test run")
            print(name, count)
    print("PASS core syscall isolation")


if __name__ == "__main__":
    main()
