"""Fresh same-directory tab and watcher regression in a private application."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from view_profile import decline_telemetry

root = Path(__file__).resolve().parents[1]
binary = Path(sys.argv[1]).resolve(strict=True)
with tempfile.TemporaryDirectory() as work:
    tmp = Path(work)
    home = tmp / "home"
    home.mkdir()
    for i in range(32):
        (home / f"row-{i}").touch()
    decline_telemetry(tmp)
    probe = tmp / "tabs.so"
    flags = subprocess.check_output(["pkg-config", "--cflags", "--libs", "Qt6Quick", "Qt6Test"], text=True)
    subprocess.run(["c++", "-shared", "-fPIC", "-std=c++20", "-O2",
                    root / "qa/view-perf/tabs.cpp", "-o", probe, *flags.split()], check=True)
    env = dict(PATH="/usr/bin:/bin", HOME=str(home), TMPDIR=work, XDG_RUNTIME_DIR=work,
               QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software",
               HICS_TAB_PROBE="1", LD_PRELOAD=str(probe))
    for name in ("DATA", "CACHE", "CONFIG", "STATE"):
        env[f"XDG_{name}_HOME"] = f"{tmp}/{name}"
    result = subprocess.run([binary], env=env, capture_output=True, timeout=30)
    marker = b"PASS same-folder tab kept 32 rows, received one insertion and isolated selection"
    if (result.returncode or marker not in result.stdout.splitlines()
            or b"hics-fm-qml:" in result.stderr or not (home / "added-by-watcher").is_file()):
        raise RuntimeError(f"exit {result.returncode}: {result.stderr[-1500:]!r}")
    print(marker.decode())
