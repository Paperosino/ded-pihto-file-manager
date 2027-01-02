"""Linux probe for the trash_sizes integration binary on O_TMPFILE filesystems."""

import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile


def main(binary):
    with tempfile.TemporaryDirectory() as scratch:
        root = Path(scratch)
        trace = root / "trace"
        case = [binary, "--exact", "failed_cache_publication_cleans_only_its_own_temporary"]
        env = {**os.environ, "TMPDIR": scratch}
        subprocess.run(
            ["strace", "-f", "-o", str(trace), "-e", "trace=openat2",
             "-e", "inject=openat2:error=EOPNOTSUPP:when=3+4", *case],
            env=env, timeout=15, check=True,
        )
        lines = trace.read_text().splitlines()
        failures = [line for line in lines if "INJECTED" in line]
        if len(failures) != 2 or any("O_TMPFILE" not in line for line in failures):
            raise SystemExit("injection missed anonymous cache opens")
        if sum(".directorysizes." in line and "O_EXCL" in line for line in lines) != 2:
            raise SystemExit("exclusive fallback not exercised")
        # First publication hits a directory. Kill the second, replacing a valid file.
        run = subprocess.run(
            ["strace", "-f", "-o", str(trace), "-e", "trace=fsync,openat2",
             "-e", "inject=fsync:signal=SIGKILL:when=2", *case],
            env=env, timeout=15, check=False,
        )
        log = trace.read_text()
        if (run.returncode != -signal.SIGKILL or log.count("fsync(") != 2
                or "O_TMPFILE" not in log or "killed by SIGKILL" not in log):
            raise SystemExit(f"unexpected interruption: {run.returncode}\n{log[-1500:]}")
        (folder,) = [p for p in root.iterdir() if p.is_dir()]
        (link,) = [p for p in folder.iterdir() if p.is_symlink()]
        if (sorted(p.name for p in folder.iterdir()) != [link.name, "directorysizes", "sentinel"]
                or (folder / "directorysizes").read_bytes() != b"old"
                or link.resolve() != folder / "sentinel" or link.read_bytes() != b"keep"):
            raise SystemExit("lost previous cache, modified sentinel or leaked stage")
        print("PASS directorysizes SIGKILL during fsync: previous cache and foreign link intact")


if __name__ == "__main__":
    main(sys.argv[1])
