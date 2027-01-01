"""E02. Isolated Desktop and real two-output Wayland with two GTK callers."""
import ast
import contextlib
import os
from pathlib import Path
import subprocess
import sys
import time

root = Path(os.environ["PROVIDER_OUT"])
if not Path(os.environ["XDG_RUNTIME_DIR"]).samefile(root / "run"):
    raise RuntimeError("private runtime required")
qa = Path(__file__).parent
children = []


@contextlib.contextmanager
def process(args, **variables):
    proc = subprocess.Popen(args, env=dict(os.environ, **variables))
    children.append(proc)
    try:
        yield proc
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=3)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()


def wait(name):
    file = root / name
    end = time.monotonic() + 10
    while time.monotonic() < end:
        for proc in children:
            if proc.poll() is not None:
                raise RuntimeError((proc.args, proc.returncode))
        if file.is_socket() or (file.exists() and (name.endswith(".focus") or file.stat().st_size)):
            return file
        time.sleep(0.03)
    raise RuntimeError("timeout " + name)


def send(who, tag):
    temp = root / (who + ".tmp")
    temp.write_text(tag)
    temp.rename(root / (who + ".command"))


def result(tag, status):
    code, uris = ast.literal_eval(wait(tag + ".result").read_text())
    if code != status or (uris != [(root / "home").as_uri()] if status == 0 else uris):
        raise RuntimeError((tag, code, uris))
    print("PASS response", tag, status, flush=True)


with contextlib.ExitStack() as stack:
    start = lambda *a, **kw: stack.enter_context(process(a, **kw))
    start(sys.argv[2] + "/bin/labwc", "-C", str(root / "config"), "-c", str(root / "config/rc.xml"),
          LD_LIBRARY_PATH=sys.argv[2] + "/lib", WLR_BACKENDS="headless", WLR_RENDERER="pixman",
          WLR_HEADLESS_OUTPUTS="2")
    wait("run/wayland-0")
    start(os.environ["HICS_WTYPE"], "-s", "88000", "-k", "F24")
    for path, service in [("/usr/lib/xdg-permission-store", "org.freedesktop.impl.portal.PermissionStore"),
                          ("/usr/lib/xdg-document-portal", "org.freedesktop.portal.Documents"),
                          (sys.argv[1], "org.freedesktop.impl.portal.desktop.hicsfiles"),
                          ("/usr/lib/xdg-desktop-portal", "org.freedesktop.portal.Desktop")]:
        env = dict(LD_PRELOAD=str(root / "driver.so"), HICS_FM_PORTAL_PROVIDER="1",
                   QT_QPA_PLATFORM="wayland", QT_QUICK_BACKEND="software",
                   WAYLAND_DEBUG="client") if path == sys.argv[1] else {}
        start(path, **env)
        subprocess.run(["gdbus", "wait", "--session", "-t", "10", service], check=True, timeout=12)
    clients = {}
    for who, screen in [("B", "1"), ("A", "0")]:
        clients[who] = start(sys.executable, "-B", qa / "parent-client.py", who, screen)
        wait(who + ".focus")
    for who, tag in [("A", "Alpha"), ("B", "Beta"), ("A", "Keyboard"), ("B", "Exit"), ("A", "Leave")]:
        if tag == "Keyboard":
            (root / "A.focus").unlink(missing_ok=True)
            subprocess.run([os.environ["HICS_WTYPE"], "-M", "alt", "-k", "Tab", "-m", "alt"], check=True)
            wait("A.focus")
        elif tag != "Alpha":
            (root / (who + ".focus")).unlink(missing_ok=True)
            subprocess.run([root / "pointer", "left" if who == "A" else "right"], check=True)
            wait(who + ".focus")
        send(who, tag)
        output = wait(tag + ".screen").read_text()
        expected = wait(who + ".output").read_text()
        print("picker", tag, output, "parent", expected, flush=True)
        if output not in {wait("A.output").read_text(), wait("B.output").read_text()}:
            raise RuntimeError("picker outside test outputs")
        # Alt+Tab does not move the cursor. The compositor chooses placement.
        if tag != "Keyboard" and output != expected:
            raise RuntimeError("picker output mismatch")
        if tag == "Alpha":
            send("B", "Busy")
            result("Busy", 2)
        if tag == "Exit":
            send(who, "exit")
            if clients[who].wait(timeout=4) != 0:
                raise RuntimeError("client exit failed")
            children.remove(clients[who])
            wait("Exit.hidden")
            print("PASS exited client picker closed", flush=True)
        elif tag == "Leave":
            send(who, "close")
            result(tag, 1)
        else:
            wait(who + ".focus").unlink()
            (root / (tag + ".reply")).touch()
            result(tag, 0 if tag == "Alpha" else 1)
            wait(who + ".focus")
            print("PASS focus", tag, flush=True)
