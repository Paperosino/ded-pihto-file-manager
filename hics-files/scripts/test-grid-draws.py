"""Measure the isolated, stationary GridView of the real application on Qt RHI."""
import argparse
import os
from pathlib import Path
import re
import shlex
import subprocess

from PIL import Image


def validate(log):
    totals = []
    counts = []
    peak = None
    full = 0
    for line in log.splitlines():
        if line.startswith("FULL verified="):
            full = int(line.split("=")[1])
        elif line.startswith("GRID verified="):
            if len(counts) != int(bool(totals)) or peak is not None:
                raise ValueError("unexpected capture order")
            counts.append(int(line.split("=")[1]))
        elif line.startswith("ATLAS frame="):
            match = re.fullmatch(r"ATLAS frame=(\d+) draw=(\d+) indexed=(\d+) total=(\d+)", line)
            if not match or len(counts) != 1:
                raise ValueError(line)
            index, draw, indexed, total = map(int, match.groups())
            if index != len(totals)+1 or total != draw+indexed or not total:
                raise ValueError(line)
            totals.append(total)
        elif line.startswith("GRID peak="):
            if peak is not None or len(counts) != 2:
                raise ValueError(line)
            peak = int(line.split("=")[1])
    if len(totals) < 10 or peak != max(totals) or min(full, *counts) < 100:
        raise ValueError("incomplete grid measurement")
    print(f"stationary isolated grid, verified={counts}, frames={len(totals)}, peak={peak}")
    if peak > 4:
        raise SystemExit("grid exceeds four QRhi draws per frame")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path, help="new directory on disk")
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[1]
    app = args.binary.resolve(strict=True)
    out = args.output.resolve()
    fs = subprocess.check_output(["findmnt", "-no", "FSTYPE", "-T", out.parent], text=True).strip()
    if fs in {"", "tmpfs", "ramfs"} or any(c in str(out) for c in " :\n"):
        parser.error("use disk storage and a path suitable for LD_PRELOAD")
    out.mkdir(mode=0o700)
    home = out / "home"
    home.mkdir()
    for n in range(256):
        color = (n % 8 * 32, n // 8 % 8 * 32, n // 64 * 64 + 32)
        Image.new("RGB", (64, 64), color).save(home / f"{n:03}.png")
    env = dict(PATH="/usr/bin:/bin", HOME=str(home), TMPDIR=str(out),
               QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="rhi", QSG_RENDER_LOOP="basic",
               QSG_RHI_BACKEND="opengl", QSG_RENDERER_DEBUG="render", LIBGL_ALWAYS_SOFTWARE="1",
               QT_FORCE_STDERR_LOGGING="1", QT_MESSAGE_PATTERN="%{message}",
               DBUS_SESSION_BUS_ADDRESS=f"unix:path={out}/no-bus")
    # Qt offscreen can still use GLX. Keep the driver's X connection across HOME isolation.
    if os.environ.get("DISPLAY"):
        env["DISPLAY"] = os.environ["DISPLAY"]
        authority = Path(os.environ.get("XAUTHORITY") or Path.home() / ".Xauthority")
        if authority.is_file():
            env["XAUTHORITY"] = str(authority.resolve())
    for kind in ("CACHE", "DATA", "CONFIG", "STATE", "RUNTIME"):
        path = out / kind
        path.mkdir(mode=0o700)
        env["XDG_RUNTIME_DIR" if kind == "RUNTIME" else f"XDG_{kind}_HOME"] = str(path)

    def pkg(*args):
        return subprocess.check_output(["pkg-config", *args], text=True).strip()

    gui = Path(pkg("--variable=includedir", "Qt6Gui")) / "QtGui" / pkg("--modversion", "Qt6Gui")
    probe = out / "probe.so"
    subprocess.run(["g++", "-std=c++23", "-Wall", "-Wextra", "-Werror", "-fPIC", "-shared",
                    f"-I{gui}/QtGui", root / "scripts/grid-draws.cpp", root / "qa/atlas/count.cpp",
                    "-ldl", "-o", probe, *shlex.split(pkg("--cflags", "--libs", "Qt6Quick"))],
                   check=True, env=env)
    env.update(LD_PRELOAD=str(probe), HICS_GRID_DRAWS="1")
    log = out / "app.log"
    with log.open("wb") as stream:
        subprocess.run([app], cwd=out, env=env, stdout=stream, stderr=subprocess.STDOUT,
                       check=True, timeout=55)
    for name in ("full.png", "before.png", "after.png"):
        with Image.open(out / name) as shot:
            shot.verify()
    validate(log.read_text(errors="replace"))


if __name__ == "__main__":
    main()
