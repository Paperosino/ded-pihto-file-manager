#!/usr/bin/env python3
"""Check the real negative preview fixtures on Linux with strace and a disk-backed TMPDIR."""
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile


def main():
    root = Path(__file__).resolve().parents[1]
    scratch = Path(os.environ["TMPDIR"]).resolve()
    fs = subprocess.check_output(["findmnt", "-n", "-o", "FSTYPE", "-T", scratch], text=True).strip()
    if fs in {"tmpfs", "ramfs"}:
        raise SystemExit("Use a disk-backed TMPDIR for the archive and trace")
    build = subprocess.check_output(
        ["cargo", "test", "--offline", "--locked", "-p", "hics-fm-qt", "--lib",
         "--no-run", "--message-format=json"], cwd=root, text=True)
    binary, = (obj["executable"] for obj in map(json.loads, build.splitlines())
               if obj.get("executable") and obj["profile"]["test"])
    with tempfile.TemporaryDirectory(dir=scratch) as temp:
        trace = Path(temp) / "thumbnail.trace"
        subprocess.run(["strace", "-ff", "-s", "256", "-o", trace,
                        "-e", "trace=process,read,pread64", binary, "--exact",
                        "preview::thumbnail_runtime::tests::real_helper_rejects_active_content_archives_and_oversized_headers"],
                       cwd=root, check=True)
        # One log per task avoids interleaved unfinished/resumed reads.
        lines = [(path.suffix, line) for path in sorted(Path(temp).glob("thumbnail.trace.*"))
                 for line in path.read_text(errors="replace").splitlines()]
    children = {}
    for pid, call in lines:
        if call.startswith(("fork(", "vfork(", "execveat(")):
            raise SystemExit("unexpected spawn method")
        if call.startswith("execve("):
            if call.startswith(f'execve("{binary}",'):
                continue
            if not re.match(r'execve\("[^"]*/hics-fm-preview", \["[^"]+", "--thumbnail-source(?:-auto|-all)?"\],', call):
                raise SystemExit("unexpected helper or command arguments")
            children[pid] = 0
        if pid in children and re.match(r'(read|pread64)\(0,', call):
            size = re.search(r' = (\d+)$', call)
            if size:
                children[pid] += int(size[1])
    if len(children) != 5 or not all(0 < n <= 1024 * 1024 for n in children.values()):
        raise SystemExit(f"expected five bounded fd 0 reads by distinct helpers, got {children}")
    print("PASS five isolated helper invocations, bytes read per input", list(children.values()))


if __name__ == "__main__":
    main()
