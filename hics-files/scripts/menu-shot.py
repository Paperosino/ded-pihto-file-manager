#!/usr/bin/env python3
"""Review frames of the blob surfaces: context menu.

Opens the file context menu in a private fixture home, waits for the M03 transition to
finish, captures the menu plate and reports whether the membrane actually painted.
Used to review VIS-187 (membrane tied to real shapes) without a manual run.

The capture goes through `--smoke-test` because the app owns the window; the probe code
lives in `HICS_FM_SMOKE_MENU_SHOT`.
"""
from __future__ import annotations

import argparse
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, default=Path("/tmp/dpfm-menu.png"))
    parser.add_argument("--binary", type=Path, default=ROOT / "target/debug/hics-fm-app")
    parser.add_argument("--narrow", action="store_true")
    args = parser.parse_args()

    home = Path(subprocess.run(
        ["mktemp", "-d", "/tmp/dpfm-menu.XXXX"], capture_output=True, text=True, check=True
    ).stdout.strip())
    (home / "file2.txt").write_bytes(b"menu fixture\n")
    (home / "file10.txt").write_bytes(b"menu fixture two\n")
    environment = {
        "HOME": str(home),
        "XDG_CONFIG_HOME": str(home / "config"),
        "XDG_CACHE_HOME": str(home / "cache"),
        "XDG_STATE_HOME": str(home / "state"),
        "XDG_DATA_HOME": str(home / "data"),
        "HICS_FM_SMOKE_MENU_SHOT": "1",
        "HICS_FM_SMOKE_OUTPUT": str(args.output),
        "HICS_FM_EXPECTED_ROWS": "2",
        "QT_QPA_PLATFORM": "offscreen",
        "QT_QUICK_BACKEND": "opengl",
        "EGL_PLATFORM": "surfaceless",
        "QT_FORCE_STDERR_LOGGING": "1",
    }
    if args.narrow:
        environment["HICS_FM_SMOKE_NARROW"] = "1"
    result = subprocess.run(
        [str(args.binary), "--smoke-test"],
        env={**os.environ, **environment},
        capture_output=True,
        text=True,
        timeout=120,
    )
    sys.stdout.write(result.stdout)
    sys.stdout.write(result.stderr)
    return result.returncode


if __name__ == "__main__":
    raise SystemExit(main())