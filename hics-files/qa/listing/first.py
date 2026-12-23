"""Verify mount cleanup ordering using only isolated, empty runtime fixtures."""
import fcntl
import subprocess
import sys
import tempfile
from contextlib import ExitStack
from pathlib import Path

with tempfile.TemporaryDirectory() as work, ExitStack() as locks:
    root = Path(work)
    base = root / "hics-fm"
    base.mkdir(mode=0o700)
    names = []
    # First four paths are stale. The last four must survive both sweepers.
    for i in [1, 2]:
        for name, marker in [(f"01ARZ3NDEKTSV4RRFFQ69G5FA{i}", ".archive-{}"),
                             (f"12345678-1234-1234-1234-123456789ab{i}", "{}.bridge")]:
            (base / name).mkdir(mode=0o700)
            path = base / marker.format(name)
            path.touch(mode=0o600)
            names.extend([name, path.name])
            if i == 2:
                lock = locks.enter_context(path.open())
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    env = dict(PATH="/usr/bin", HOME=work, XDG_RUNTIME_DIR=work, MARKERS=":".join(names),
               QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software", TMPDIR=work,
               LD_PRELOAD=sys.argv[2])
    for key in ["CONFIG", "DATA", "CACHE", "STATE"]:
        env[f"XDG_{key}_HOME"] = str(root / key)
    result = subprocess.run([sys.argv[1]], env=env, timeout=25, check=True,
                            stderr=subprocess.PIPE, text=True)
    print(result.stderr, file=sys.stderr, end="")
    for line in ("PASS intact before first swap", "PASS stale removed and locked preserved"):
        if result.stderr.splitlines().count(line) != 1:
            raise SystemExit(f"missing cleanup observation {line}")
    if [name for name in names if (base / name).exists()] != names[4:]:
        raise SystemExit("unexpected cleanup state after shutdown")
