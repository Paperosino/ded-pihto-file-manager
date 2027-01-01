"""Exercise the real picker on an isolated bus with two successive Desktop owners."""
import os
from pathlib import Path
import subprocess
import sys
from urllib.parse import quote

import dbus
from dbus.mainloop.glib import DBusGMainLoop

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from view_profile import prepare_config

SERVICE = "org.freedesktop.impl.portal.desktop.hicsfiles"
DESKTOP = "org.freedesktop.portal.Desktop"
ROOT = "/org/freedesktop/portal/desktop"
CHOOSER = "org.freedesktop.impl.portal.FileChooser"
REQUEST = "org.freedesktop.impl.portal.Request"
HANDLE = dbus.ObjectPath(ROOT + "/request/1_88/contract")


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def arguments(options, path=HANDLE):
    return path, "org.example.Contract", "", "Choose file", options


def denied(call):
    try:
        call()
    except dbus.DBusException as error:
        if error.get_dbus_name() == "org.freedesktop.DBus.Error.AccessDenied":
            return
        raise
    raise RuntimeError("foreign request accepted")


def open_sync(bus, options, member="OpenFile", path=HANDLE):
    return bus.call_blocking(SERVICE, ROOT, CHOOSER, member, "osssa{sv}",
                             arguments(options, path), timeout=3)


def close(bus, path=HANDLE):
    bus.call_blocking(SERVICE, path, REQUEST, "Close", "", (), timeout=3)


def begin(bus):
    result = []
    options = {"multiple": True, "filters": dbus.Array([], signature="(sa(us))"),
               "choices": dbus.Array([], signature="(ssa(ss)s)")}
    pending = bus.call_async(SERVICE, ROOT, CHOOSER, "OpenFile", "osssa{sv}",
                             arguments(options), lambda r, v: result.append((r, v)),
                             lambda error: result.append(error), timeout=4)
    require(open_sync(bus, {}) == (2, {}), "duplicate handle accepted")
    other = dbus.ObjectPath(ROOT + "/request/1_88/other")
    queued = []
    waiting = bus.call_async(SERVICE, ROOT, CHOOSER, "OpenFile", "osssa{sv}",
                             arguments({}, other), lambda r, v: queued.append((r, v)),
                             lambda error: queued.append(error), timeout=4)
    close(bus, other)
    waiting.block()
    require(queued == [(1, {})] and not result, "queued cancellation mixed requests")
    return pending, result


def bounded_queue(bus, foreign):
    active, original = begin(bus)
    entries = []
    for index in range(8):
        path = dbus.ObjectPath(ROOT + f"/request/1_88/queued{index}")
        replies = []
        pending = bus.call_async(SERVICE, ROOT, CHOOSER, "OpenFile", "osssa{sv}",
                                 arguments({}, path), lambda r, v, out=replies: out.append((r, v)),
                                 replies.append, timeout=5)
        entries.append((path, pending, replies))
        if index == 0:
            require(open_sync(bus, {}, path=path) == (2, {}), "queued handle reused")
    require(open_sync(bus, {}, path=dbus.ObjectPath(ROOT + "/request/1_88/overflow"))
            == (2, {}), "unbounded request queue")
    denied(lambda: close(foreign, entries[2][0]))
    for path, pending, replies in reversed(entries):
        close(bus, path)
        pending.block()
        require(replies == [(1, {})] and not original, "wrong cancellation in full queue")
    close(bus)
    active.block()
    require(original == [(1, {})], "lost active request")


def cancel_and_check(bus, foreign):
    pending, result = begin(bus)
    denied(lambda: close(foreign))
    close(bus)
    pending.block()
    require(result == [(1, {})], f"Close did not cancel exactly once: {result}")
    try:
        close(bus)
    except dbus.DBusException as error:
        if error.get_dbus_name() not in ("org.freedesktop.DBus.Error.UnknownObject",
                                         "org.freedesktop.DBus.Error.UnknownMethod"):
            raise
    else:
        raise RuntimeError("retired request still exported")


def exercise(binary):
    root = Path.cwd()
    require(os.environ["HOME"] == str(root / "home") and
            os.environ["DBUS_SESSION_BUS_ADDRESS"].split(",")[0] == "unix:path=" + quote(str(root / "bus")),
            "private runtime required")
    DBusGMainLoop(set_as_default=True)
    first = dbus.SessionBus(private=True)
    second = dbus.SessionBus(private=True)
    require(first.request_name(DESKTOP) == 1, "cannot claim private Desktop")
    with subprocess.Popen([binary], env=dict(os.environ, HICS_FM_PORTAL_PROVIDER="1")) as proc:
        try:
            subprocess.run(["gdbus", "wait", "--session", "-t", "12", SERVICE],
                           check=True, timeout=14)
            origin = first.get_name_owner(SERVICE)
            denied(lambda: open_sync(second, {}))
            filters = dbus.Array([("Test", [(dbus.UInt32(0), "*.txt")])], signature="(sa(us))")
            for member, options in [
                ("OpenFile", {"multiple": "bad", "directory": True}),
                ("OpenFile", {"filters": filters, "current_filter": dbus.Struct(
                    ("Mismatch", [(dbus.UInt32(0), "*.txt")]), signature="sa(us)")}),
                ("OpenFile", {"filters": dbus.Array(
                    [("Bad", [(dbus.UInt32(2), "*.txt")])], signature="(sa(us))")}),
                ("SaveFile", {"filters": dbus.Array(
                    [("Bad", [(dbus.UInt32(1), "image")])], signature="(sa(us))")}),
                ("OpenFile", {"choices": dbus.Array(
                    [("switch", "Choice", [], "invalid")], signature="(ssa(ss)s)")}),
                ("OpenFile", {"directory": "true"}),
                ("OpenFile", {"current_folder": dbus.ByteArray(b"/unterminated")}),
                ("SaveFile", {"current_name": "../unsafe"}),
                ("SaveFile", {"current_name": "a\u202eb"}),
                ("SaveFile", {"current_name": "я" * 128}),
                ("SaveFiles", {}),
                ("SaveFiles", {"files": dbus.Array([dbus.ByteArray(b"x"),], signature="ay")}),
                ("SaveFiles", {"files": dbus.Array([dbus.ByteArray(b"x\0")] * 2, signature="ay")}),
                ("SaveFiles", {"files": dbus.Array([dbus.ByteArray(b"../one.txt\0")], signature="ay")}),
            ]:
                require(open_sync(first, options, member) == (2, {}),
                        f"unexpected success or data in {member} rejection")
            bounded_queue(first, second)
            cancel_and_check(first, second)
            cancel_and_check(first, second)
            stale, _ = begin(first)
            require(first.release_name(DESKTOP) == 1, "cannot release first owner")
            require(second.request_name(DESKTOP) == 1, "cannot acquire successor")
            denied(lambda: open_sync(first, {}))
            cancel_and_check(second, first)
            stale.cancel()
            require(second.get_name_owner(SERVICE) == origin and proc.poll() is None,
                    "provider restarted during owner change")
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=3)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait(timeout=3)


def launch(binary, directory):
    base = Path(directory).resolve()
    binary = Path(binary).resolve(strict=True)
    base.mkdir(mode=0o700)
    env = dict(PATH="/usr/bin", LANG="ru_RU.UTF-8", QT_QPA_PLATFORM="offscreen",
               QT_QUICK_BACKEND="software", DBUS_SYSTEM_BUS_ADDRESS="unix:path=" + str(base / "none"))
    for key in ("HOME", "XDG_RUNTIME_DIR", "XDG_CACHE_HOME", "XDG_CONFIG_HOME",
                "XDG_DATA_HOME", "XDG_STATE_HOME", "TMPDIR"):
        env[key] = base / key.lower()
        env[key].mkdir(mode=0o700)
    prepare_config(env["XDG_CONFIG_HOME"])
    config = base / "bus.conf"
    config.write_text(f"""<busconfig><type>session</type><listen>unix:path={quote(str(base / "bus"))}</listen>
<auth>EXTERNAL</auth><policy context="default"><allow send_destination="*"/>
<allow receive_sender="*"/><allow own="*"/></policy></busconfig>""")
    subprocess.run(["dbus-run-session", "--config-file=" + str(config), "--",
                    sys.executable, "-B", Path(__file__).resolve(), "--private", binary],
                   env=env, cwd=base, check=True, timeout=50)
    print("PASS provider contract Close reuse owner change unsupported options")


if __name__ == "__main__":
    if sys.argv[1] == "--private":
        exercise(sys.argv[2])
    else:
        launch(*sys.argv[1:])
