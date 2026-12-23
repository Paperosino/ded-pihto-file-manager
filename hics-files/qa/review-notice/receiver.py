"""Private desktop notification peer for retained cross-volume moves."""
import os
from pathlib import Path
import subprocess
import sys

import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

DBusGMainLoop(set_as_default=True)
service = "org.freedesktop.Notifications"
case = os.environ["HICS_FM_TEST_REVIEW_NOTICE"]
frame = os.environ["HICS_FM_SMOKE_OUTPUT"]
loop = GLib.MainLoop()


class Receiver(dbus.service.Object):
    calls = 0
    closed = []
    valid = False

    @dbus.service.method(service, in_signature="susssasa{sv}i", out_signature="u")
    def Notify(self, app, previous, icon, title, body, actions, hints, expiry):
        self.calls += 1
        self.valid = (not previous and not body and title == "Требуется проверка" and expiry == 10000
                      and list(actions) == ["open", "Журнал операций"]
                      and hints.get("desktop-entry") == "org.hics.Files")
        if not self.valid:
            print("unexpected notice", title, body, actions, expiry, flush=True)
        return 81

    @dbus.service.method(service, in_signature="u", out_signature="")
    def CloseNotification(self, number):
        self.closed.append(int(number))

    @dbus.service.signal(service, signature="us")
    def ActionInvoked(self, number, command):
        pass

    @dbus.service.signal(service, signature="uu")
    def NotificationClosed(self, number, reason):
        pass

    def exercise(self):
        if not Path(frame+".ready").exists() or (not self.calls and case != "denied"):
            return True
        self.ActionInvoked(82, "open")
        self.ActionInvoked(81, "undo")
        if case == "expired":
            self.NotificationClosed(81, 1)
        self.ActionInvoked(81, "open")
        self.ActionInvoked(81, "open")
        Path(frame+".sent").touch()
        return False


bus = dbus.SessionBus()
receiver = Receiver(dbus.service.BusName(service, bus, do_not_queue=True),
                    "/org/freedesktop/Notifications")
env = os.environ.copy()
if "REVIEW_PRELOAD" in env:
    env["LD_PRELOAD"] = env.pop("REVIEW_PRELOAD")
with subprocess.Popen(sys.argv[1:], env=env) as child:
    def done():
        if child.poll() is None:
            return True
        loop.quit()
        return False
    GLib.timeout_add(80, done)
    GLib.timeout_add(70, receiver.exercise)
    loop.run()
    if child.returncode or not Path(frame+".sent").exists():
        raise RuntimeError(f"review {case}: rc={child.returncode}")

if receiver.calls != int(case != "denied") or (case != "denied" and not receiver.valid):
    raise RuntimeError(f"incorrect review notification count or content {receiver.calls}")
if receiver.closed != ([] if case in ("expired", "denied") else [81]):
    raise RuntimeError(f"wrong closed notifications {receiver.closed}")
