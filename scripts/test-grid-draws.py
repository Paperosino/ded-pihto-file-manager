"""Measure the isolated, stationary GridView of the real application on Qt RHI."""
import argparse
import os
from pathlib import Path
import shlex
import subprocess

from PIL import Image


from grid_draw_oracle import validate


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
    # Exercise reuse in a separate process, preserving a clean profile for
    # the full-size measurement and never inheriting a saved scroll position.
    scroll = out / "scroll.log"
    scroll_env = dict(env, HICS_GRID_SCROLL="1")
    for key in ("XDG_CONFIG_HOME", "XDG_STATE_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME"):
        folder = out / ("scroll-" + key)
        folder.mkdir(mode=0o700)
        scroll_env[key] = str(folder)
    with scroll.open("wb") as stream:
        subprocess.run([app], cwd=out, env=scroll_env, stdout=stream, stderr=subprocess.STDOUT,
                       check=True, timeout=55)
    log = out / "app.log"
    with log.open("wb") as stream:
        subprocess.run([app], cwd=out, env=env, stdout=stream, stderr=subprocess.STDOUT,
                       check=True, timeout=55)
    for name in ("full.png", "before.png", "after.png"):
        with Image.open(out / name) as shot:
            shot.verify()
    raw = scroll.read_text(errors="replace") + "\n" + log.read_text(errors="replace")
    for line in raw.splitlines():
        if line.startswith(("SCROLL step=", "DEVICE type=", "FULL verified=", "GRID verified=", "ATLAS frame=", "GRID peak=")):
            print(line)
    counts, frames, peak = validate(raw)
    print(f"stationary isolated grid, verified={counts}, frames={frames}, peak={peak}")


if __name__ == "__main__":
    main()
