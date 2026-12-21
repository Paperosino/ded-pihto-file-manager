"""Private notification service. Exercise action routing without desktop side effects."""
import os
import subprocess
import sys
from pathlib import Path
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

SERVICE = "org.freedesktop.Notifications"
DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
base = Path(os.environ["FIXTURE"])
action = "undo" if base.name == "replaced" else base.name
loop = GLib.MainLoop()


class Service(dbus.service.Object):
    received = False

    @dbus.service.method(SERVICE, in_signature="susssasa{sv}i", out_signature="u")
    def Notify(self, app, previous, icon, title, body, actions, hints, expiry):
        if not actions:
            return 25
        if list(actions) != ["undo", "Отменить", "open", "Открыть папку"]:
            raise ValueError(f"unexpected actions {actions!r}")
        if title != "Копирование завершено" or body or previous or expiry != 10000:
            raise ValueError("unexpected title, paths or replacement")
        self.received = True
        GLib.timeout_add(140, self.exercise)
        return 73

    @dbus.service.signal(SERVICE, signature="us")
    def ActionInvoked(self, number, command):
        pass

    @dbus.service.method(SERVICE, in_signature="u", out_signature="")
    def CloseNotification(self, number):
        pass

    def exercise(self):
        self.ActionInvoked(74, "undo" if action == "open" else "open")
        self.ActionInvoked(73, "unknown")
        self.ActionInvoked(73, action)
        return False


service = Service(dbus.service.BusName(SERVICE, bus, do_not_queue=True), "/org/freedesktop/Notifications")
env = dict(os.environ, LD_PRELOAD=sys.argv[1], NOTIFY_ACTION=action)
with subprocess.Popen([sys.argv[2]], env=env) as child:
    def done():
        if child.poll() is None:
            return True
        loop.quit()
        return False
    GLib.timeout_add(100, done)
    loop.run()
    if child.returncode or not service.received:
        raise SystemExit(f"notification action {action} failed rc={child.returncode} received={service.received}")
print("PASS notification action", action)
