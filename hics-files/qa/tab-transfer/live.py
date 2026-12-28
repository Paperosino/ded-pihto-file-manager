"""Drag between two real Wayland clients inside a disposable headless labwc."""
from contextlib import ExitStack
import os
from pathlib import Path
import select
import subprocess as sp
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from view_profile import prepare_config

FIX = Path("/var/tmp/dpfm")
LAB = FIX / "primary-compositor-deps"
QT = FIX / "hics-qt-wayland-v2-6.12.1/runtime"
LABWC = Path(os.environ.get("HICS_TAB_LABWC", str(LAB / "labwc-build/labwc")))
MODE = os.environ.get("HICS_TAB_MODE", "fallback")
if MODE not in ("native", "fallback"):
    raise SystemExit("HICS_TAB_MODE must be native or fallback")


def stop(proc):
    if proc.poll() is None:
        proc.terminate()
        try:
            proc.wait(timeout=3)
        except sp.TimeoutExpired:
            proc.kill()
            proc.wait()


def main(binary, output):
    os.umask(0o077)
    for folder in (output.parent, FIX):
        kind = sp.check_output(["findmnt", "-n", "-o", "FSTYPE", "-T", folder], text=True)
        if kind.strip() in {"tmpfs", "ramfs", "devtmpfs"}:
            raise RuntimeError("disk output required")
    output.mkdir()
    with ExitStack() as stack:
        run = Path(stack.enter_context(tempfile.TemporaryDirectory(dir=FIX)))
        bus = "unix:path=" + str(run / "bus")
        env = dict(PATH="/usr/bin", LANG="C.UTF-8", HOME=str(run), TMPDIR=str(run),
                   XDG_RUNTIME_DIR=str(run), DBUS_SESSION_BUS_ADDRESS=bus)
        flags = sp.check_output(["pkg-config", "--cflags", "--libs", "Qt6Quick", "Qt6Test"],
                                text=True, env=env).split()
        probe = run / "live.so"
        sp.run(["g++", "-shared", "-fPIC", "-o", probe, Path(__file__).with_suffix(".cpp"),
                *flags], env=env, check=True, timeout=60)

        children = {}

        def launch(name, args, device=False, **extra):
            log = stack.enter_context((output / (name + ".log")).open("wb"))
            proc = sp.Popen(args, env=dict(env, **extra), cwd=extra.get("HOME", run),
                            stderr=log, stdout=sp.PIPE if device else log,
                            stdin=sp.PIPE if device else sp.DEVNULL)
            stack.callback(stop, proc)
            children[name] = proc
            return proc

        def wait_for(path):
            deadline = time.monotonic() + 15
            while not path.exists():
                for name, child in children.items():
                    if child.poll() is not None:
                        raise RuntimeError(f"{name} exited waiting for {path.name}")
                if time.monotonic() >= deadline:
                    raise TimeoutError(path.name)
                time.sleep(.04)

        launch("bus", ["dbus-daemon", "--session", "--nofork", "--address=" + bus])
        wait_for(run / "bus")
        # The first window remains exposed on the right, the second starts at (0,0).
        rc = run / "rc.xml"
        rc.write_text("""<labwc_config><windowRules>
          <windowRule identifier="*" serverDecoration="no">
            <action name="ResizeTo" width="850" height="700"/>
            <action name="MoveTo" x="0" y="0"/>
          </windowRule>
          <windowRule identifier="*" matchOnce="true">
            <action name="MoveTo" x="430" y="0"/>
          </windowRule>
        </windowRules></labwc_config>""")
        launch("server", [LABWC, "-C", run, "-c", rc],
               LD_LIBRARY_PATH=str(LAB / "root/usr/lib"), WLR_BACKENDS="headless",
               WLR_HEADLESS_OUTPUTS="1", WLR_RENDERER="pixman")
        wait_for(run / "wayland-0")
        env["WAYLAND_DISPLAY"] = "wayland-0"
        pointer = launch("pointer", [FIX / "native-v2-tools/virtual-pointer/virtual-pointer"], True)
        if not select.select([pointer.stdout], [], [], 5)[0] or pointer.stdout.readline().strip() != b"ready":
            raise RuntimeError("private virtual pointer unavailable")

        def send(command):
            pointer.stdin.write((command + "\n").encode())
            pointer.stdin.flush()
            if not select.select([pointer.stdout], [], [], 4)[0] or pointer.stdout.readline() != b"ok\n":
                raise RuntimeError("private seat failed to acknowledge " + command)
            time.sleep(.15)

        for role in ("target", "source"):
            profile = output / role
            home = profile / "home"
            home.mkdir(parents=True)
            (home / ("marker #1" if role == "source" else "other")).write_text(role)
            prepare_config(profile / "config")
            launch(role, [binary, "--new-window"], HOME=str(home), HICS_ROLE=role,
                   XDG_CONFIG_HOME=str(profile / "config"), XDG_CACHE_HOME=str(profile / "cache"),
                   XDG_DATA_HOME=str(profile / "data"), HICS_HANDOFF=str(output),
                   QT_QPA_PLATFORM="wayland", QT_QUICK_BACKEND="software",
                   QT_WAYLAND_DISABLE_WINDOWDECORATION="1", LD_PRELOAD=str(probe),
                   QT_QPA_PLATFORM_PLUGIN_PATH=str(QT / "plugins/platforms"),
                   LD_LIBRARY_PATH=str(QT / "lib") + ":/usr/lib", WAYLAND_DEBUG="client")
            wait_for(output / ("receiver" if role == "target" else "position"))
        x, y = map(int, (output / "position").read_text().split())
        send(f"move {x} {y}")
        send("button 272 1")
        for dx, dy in [(x, y + 30), (x, y + 170), (1100, 360), (1110, 365)]:
            send(f"move {dx} {dy}")
        send("button 272 0")
        for role in ("target", "source"):
            if children[role].wait(timeout=15):
                raise RuntimeError(role + " failed")
        for artifact in ("accepted", "retained", "transfer.png", "origin.png"):
            if not (output / artifact).stat().st_size:
                raise RuntimeError(artifact)
        if ((output / "source/home/marker #1").read_text() != "source" or
                (output / "target/home/marker #1").exists()):
            raise RuntimeError("marker changed")
        with (output / "source.log").open("rb") as trace:
            sp.run([sys.executable, "-B", ROOT / "qa/tab-drag/trace.py", MODE, output / "target.log"],
                   stdin=trace, check=True, env=env)
        print(f"PASS headless Wayland {MODE}, actual drop, target opened and source retained")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve(strict=True), Path(sys.argv[2]).resolve())
