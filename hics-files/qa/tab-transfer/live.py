"""Transfer a tab between two real Wayland clients inside a disposable headless labwc."""
from contextlib import ExitStack
import os
from pathlib import Path
import re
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
KEYS = MODE == "keyboard"
LOSS = MODE == "receiver-loss"
if not LOSS and MODE not in ("native", "fallback", "keyboard"):
    raise SystemExit("HICS_TAB_MODE must be native, fallback, keyboard or receiver-loss")


def stop(proc):
    if proc.poll() is None:
        proc.terminate()
        try:
            proc.wait(timeout=3)
        except sp.TimeoutExpired:
            proc.kill()
            proc.wait()


def build_pointer(run, env):
    src = ROOT / "tooling/filename-paste-policy/virtual-pointer"
    xml = src / "wlr-virtual-pointer-unstable-v1.xml"
    for mode, name in (("client-header", "virtual-pointer.h"),
                       ("private-code", "virtual-pointer-protocol.c")):
        sp.run(["wayland-scanner", mode, xml, run / name], env=env, check=True, timeout=10)
    binary = run / "virtual-pointer"
    sp.run(["cc", "-I", run, src / "virtual-pointer.c", run / "virtual-pointer-protocol.c",
            "-o", binary, "-lwayland-client"], env=env, check=True, timeout=30)
    return binary


def build_keyboard(run, env):
    # Old cached devices acknowledge key events without sending modifier state.
    src = ROOT / "tooling/filename-paste-policy/virtual-keyboard"
    for mode, name in (("client-header", "virtual-keyboard.h"),
                       ("private-code", "virtual-keyboard-protocol.c")):
        sp.run(["wayland-scanner", mode, src / "virtual-keyboard.xml", run / name],
               env=env, check=True, timeout=10)
    binary = run / "virtual-keyboard"
    sp.run(["cc", "-I", run, src / "virtual-keyboard-stream.c",
            run / "virtual-keyboard-protocol.c", "-o", binary,
            "-lwayland-client", "-lxkbcommon"], env=env, check=True, timeout=30)
    return binary


def keyboard_transfer(send, wait_for, output):
    # Linux evdev codes, US keymap from virtual-keyboard-stream.c.
    def chord(*keys):
        for key in keys:
            send(f"key {key} 1")
        for key in reversed(keys):
            send(f"key {key} 0")

    def palette(stage, letters):
        chord(29, 37)  # Ctrl+K
        wait_for(output / (stage + "-query"))
        for letter in letters:
            chord(letter)
        wait_for(output / (stage + "-selected"))
        chord(28)

    chord(29, 20)  # Ctrl+T
    wait_for(output / "second")
    palette("copy", [46, 24, 25, 21, 20, 30, 48])  # copytab
    wait_for(output / "copied")
    chord(56, 15)  # Alt+Tab to the existing receiver
    wait_for(output / "offered")
    paste = [25, 30, 31, 20, 18, 20, 30, 48]  # pastetab
    palette("paste", paste)
    wait_for(output / "opened")
    palette("replay", paste)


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
        if KEYS:
            rc.write_text(rc.read_text().replace("<windowRules>",
                '<keyboard><keybind key="A-Tab"><action name="NextWindow"/></keybind></keyboard><windowRules>'))
        launch("server", [LABWC, "-C", run, "-c", rc],
               LD_LIBRARY_PATH=str(LAB / "root/usr/lib"), WLR_BACKENDS="headless",
               WLR_HEADLESS_OUTPUTS="1", WLR_RENDERER="pixman")
        wait_for(run / "wayland-0")
        env["WAYLAND_DISPLAY"] = "wayland-0"
        kind = "virtual-keyboard" if KEYS else "virtual-pointer"
        executable = build_keyboard(run, env) if KEYS else build_pointer(run, env)
        device = launch(kind, [executable], True,
                        TMPDIR=str(FIX / "tmp" if KEYS else run))
        if not select.select([device.stdout], [], [], 5)[0] or device.stdout.readline().strip() != b"ready":
            raise RuntimeError(f"private {kind} unavailable")

        def send(command):
            device.stdin.write((command + "\n").encode())
            device.stdin.flush()
            if not select.select([device.stdout], [], [], 4)[0] or device.stdout.readline() != b"ok\n":
                raise RuntimeError("private seat failed to acknowledge " + command)
            if not KEYS:
                time.sleep(.15)

        for role in ("target", "source"):
            profile = output / role
            home = profile / "home"
            home.mkdir(parents=True)
            (home / ("marker #1" if role == "source" else "other")).write_text(role)
            prepare_config(profile / "config")
            launch(role, [binary, "--new-window"], HOME=str(home), HICS_ROLE=role,
                   XDG_CONFIG_HOME=str(profile / "config"), XDG_CACHE_HOME=str(profile / "cache"),
                   XDG_DATA_HOME=str(profile / "data"), XDG_STATE_HOME=str(profile / "state"),
                   HICS_HANDOFF=str(output),
                   HICS_TAB_LOSS="1" if LOSS else "0",
                   HICS_TAB_KEYS="1" if KEYS else "0", LANG="en_US.UTF-8" if KEYS else env["LANG"],
                   QT_QPA_PLATFORM="wayland", QT_QUICK_BACKEND="software",
                   QT_WAYLAND_DISABLE_WINDOWDECORATION="1", LD_PRELOAD=str(probe),
                   QT_QPA_PLATFORM_PLUGIN_PATH=str(QT / "plugins/platforms"),
                   LD_LIBRARY_PATH=str(QT / "lib") + ":/usr/lib", WAYLAND_DEBUG="client")
            wait_for(output / ("receiver" if role == "target" else "sender" if KEYS else "position"))
        if KEYS:
            keyboard_transfer(send, wait_for, output)
        else:
            x, y = map(int, (output / "position").read_text().split())
            send(f"move {x} {y}")
            send("button 272 1")
            for dx, dy in [(x, y + 30), (x, y + 170), (1100, 360), (1110, 365)]:
                send(f"move {dx} {dy}")
            if LOSS:
                # Close our receiver only after Wayland has routed the live offer.
                deadline = time.monotonic() + 8
                while True:
                    trace = (output / "target.log").read_bytes()
                    if (b"application/x-hics-tab-v1-" in trace
                            and re.search(rb"wl_data_device#\d+\.enter\(", trace)):
                        break
                    if time.monotonic() >= deadline:
                        raise TimeoutError("tab did not reach target")
                    time.sleep(.04)
                (output / "close-receiver").touch()
                if children["target"].wait(timeout=8):
                    raise RuntimeError("receiver exit failed")
            send("button 272 0")
            if LOSS:
                (output / "released").touch()
        for role in ("target", "source"):
            if children[role].wait(timeout=15):
                raise RuntimeError(role + " failed")
        if LOSS:
            trace = (output / "source.log").read_bytes()
            drag = re.search(rb"get_xdg_toplevel_drag\(new id (xdg_toplevel_drag_v1#\d+),", trace)
            if (not drag or drag[1] + b".attach(" not in trace or drag[1] + b".destroy(" not in trace
                    or b".start_drag(" not in trace or not (output / "retained").is_file()
                    or not (output / "origin.png").stat().st_size
                    or (output / "source/home/marker #1").read_text() != "source"
                    or list((output / "target/home").iterdir()) != [output / "target/home/other"]):
                raise RuntimeError("incomplete receiver loss evidence")
            print("PASS Wayland receiver closed during drag, preview destroyed and origin retained")
            return
        for artifact in ("accepted", "retained", "transfer.png", "origin.png"):
            if not (output / artifact).stat().st_size:
                raise RuntimeError(artifact)
        if ((output / "source/home/marker #1").read_text() != "source" or
                (output / "target/home/marker #1").exists()):
            raise RuntimeError("marker changed")
        if KEYS:
            if (sorted(p.name for p in (output / "source/home").iterdir()) != ["marker #1"] or
                    sorted(p.name for p in (output / "target/home").iterdir()) != ["other"] or
                    (output / "target/home/other").read_text() != "target" or
                    (output / "copied").read_bytes() != (output / "offered").read_bytes()):
                raise RuntimeError("target marker or clipboard offer changed")
            print("PASS Wayland tab keys: Ctrl+K, Alt+Tab, new tab, origin retained, replay rejected")
            return
        with (output / "source.log").open("rb") as trace:
            sp.run([sys.executable, "-B", ROOT / "qa/tab-drag/trace.py", MODE, output / "target.log"],
                   stdin=trace, check=True, env=env)
        print(f"PASS headless Wayland {MODE}, actual drop, target opened and source retained")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve(strict=True), Path(sys.argv[2]).resolve())
