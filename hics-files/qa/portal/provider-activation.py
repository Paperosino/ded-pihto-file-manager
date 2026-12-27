"""Activate the installed chooser on our own disposable bus and check teardown."""
import os
from pathlib import Path
import select
import signal
import subprocess
import sys
import dbus

binary = Path(sys.argv[1])
name = "org.freedesktop.impl.portal.desktop.hicsfiles"
executable = Path(os.environ["XDG_DATA_HOME"]).parent / "bin/hics-fm-app"
if not executable.samefile(binary):
    raise RuntimeError("wrong binary staged")
with subprocess.Popen(["dbus-daemon", "--session", "--nofork", "--print-address=1"],
                      stdout=subprocess.PIPE, text=True) as daemon:
    try:
        bus = dbus.bus.BusConnection(daemon.stdout.readline().strip())
        control = dbus.Interface(bus.get_object("org.freedesktop.DBus", "/org/freedesktop/DBus"),
                                 "org.freedesktop.DBus")
        if control.NameHasOwner(name):
            raise RuntimeError("expected cold activation")
        control.StartServiceByName(name, dbus.UInt32(0), timeout=15)
        pid = int(control.GetConnectionUnixProcessID(name))
        fd = os.pidfd_open(pid)
        if control.NameHasOwner("org.freedesktop.FileManager1"):
            raise RuntimeError("chooser claimed FileManager1")
    finally:
        daemon.terminate()
poller = select.poll()
poller.register(fd, select.POLLIN)
if not poller.poll(6000):
    signal.pidfd_send_signal(fd, signal.SIGTERM)
    raise RuntimeError("provider survived session bus shutdown")
print("PASS cold activation and bus shutdown")
