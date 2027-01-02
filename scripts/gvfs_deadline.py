"""A private GVfs peer that withholds replies only after a real request."""
import os
from pathlib import Path
import subprocess
import sys
import time

import dbus
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

out = Path(sys.argv[2])
DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
name = dbus.service.BusName("org.gtk.vfs.Daemon", bus=bus, do_not_queue=True)
mount = "/org/gtk/vfs/deadline"
seen = []
held = []
started = None
senders = {}
released = {}


def owner_changed(unique, previous, current):
    if current or previous != unique or unique not in senders:
        return
    stage, admitted = senders[unique]
    elapsed = time.monotonic() - admitted
    released[stage] = elapsed
    print(f"GVfs {stage} sender {unique} released after {elapsed:.3f}s", flush=True)


bus.add_signal_receiver(owner_changed, signal_name="NameOwnerChanged",
                        dbus_interface="org.freedesktop.DBus", bus_name="org.freedesktop.DBus",
                        path="/org/freedesktop/DBus")


class Tracker(dbus.service.Object):
    @dbus.service.method("org.gtk.vfs.MountTracker", in_signature="",
                         out_signature="a(sossssssbay(aya{sv})ay)",
                         async_callbacks=("reply", "error"))
    def ListMounts(self, reply, error):
        global started
        rows = [(bus.get_unique_name(), mount, "fixture", "", "", "", "", "", True,
                 b"", (b"/\0", {"type": dbus.ByteArray(b"localtest\0")}), b"")]

        def deliver():
            reply(rows)
            return False

        if seen == ["cancel"] and started is None:
            started = time.monotonic()
            GLib.timeout_add(6000, deliver)
        else:
            deliver()


class Mount(dbus.service.Object):
    @dbus.service.method("org.gtk.vfs.Mount", in_signature="ayssus", out_signature="",
                         sender_keyword="sender", async_callbacks=("reply", "error"))
    def Enumerate(self, path, callback, attributes, flags, uri, reply, error, sender=None):
        stage = ("cancel", "timeout", "success")[len(seen)]
        if not sender or not sender.startswith(":") or sender in senders:
            error(dbus.DBusException("missing or reused Enumerate sender"))
            return
        senders[sender] = (stage, time.monotonic())
        seen.append(stage)
        if stage == "timeout" and (started is None or time.monotonic() - started < 5.9):
            error(dbus.DBusException("missing first phase delay"))
            return
        (out / stage).touch(exist_ok=False)
        if stage != "success":
            held.append(reply)
            return
        # Do not let process teardown masquerade as cancellation. Both old calls
        # must have lost their client connections before the final Done.
        def finish():
            if "cancel" not in released or "timeout" not in released:
                if time.monotonic() - senders[sender][1] < 2:
                    return True
                error(dbus.DBusException(f"Enumerate senders still live: {released}"))
                return False
            reply()
            bus.call_async(sender, callback, "org.gtk.vfs.Enumerator", "Done", "", (),
                           None, None)
            return False

        GLib.timeout_add(25, finish)


tracker = Tracker(name, "/org/gtk/vfs/mounttracker")
peer = Mount(name, mount)
loop = GLib.MainLoop()
with subprocess.Popen([sys.argv[1]], cwd=out / "home",
                      env=dict(os.environ, LD_PRELOAD=str(out / "probe.so"),
                               GVFS_PROBE=str(out))) as app:
    def watch():
        if app.poll() is None:
            return True
        loop.quit()
        return False

    GLib.timeout_add(100, watch)
    try:
        loop.run()
    finally:
        if app.poll() is None:
            app.kill()
            app.wait()
    if app.returncode or seen != ["cancel", "timeout", "success"] or not (out / "done").exists():
        raise SystemExit(f"GVfs failed: exit={app.returncode}, stages={seen}")
if released.get("cancel", float("inf")) > 2 or released.get("timeout", float("inf")) > 27:
    raise SystemExit(f"GVfs abandoned Enumerate connections remained live: {released}")
print("PASS GVfs released both cancelled and timed-out Enumerate senders")
print("PASS GVfs cancelled, shared deadline and successful reopen")
