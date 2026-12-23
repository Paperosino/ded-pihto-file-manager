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
moving = action.startswith(("move-", "cut-"))
mutation = moving or action.startswith("rename-")
loop = GLib.MainLoop()


class Service(dbus.service.Object):
    received = False

    @dbus.service.method(SERVICE, in_signature="susssasa{sv}i", out_signature="u")
    def Notify(self, app, previous, icon, title, body, actions, hints, expiry):
        if not actions:
            return 25
        expected = ["open", "Открыть папку"]
        expected = ["undo", "Отменить", *expected]
        if list(actions) != expected:
            raise ValueError(f"unexpected actions {actions!r}")
        if title != ("Файловые операции" if mutation else "Копирование завершено") or body or previous or expiry != 10000:
            raise ValueError("unexpected title, paths or replacement")
        if mutation:
            (base/"received").touch(exist_ok=False)
        self.received = True
        GLib.timeout_add(140, self.exercise)
        return 73

    @dbus.service.signal(SERVICE, signature="us")
    def ActionInvoked(self, number, command):
        pass

    @dbus.service.method(SERVICE, in_signature="u", out_signature="")
    def CloseNotification(self, number):
        if mutation and number == 73:
            marker = "consumed"
            if "retired-" in action:
                marker = "retired" if self is service else "wrong-owner"
            (base/marker).touch()

    @dbus.service.signal(SERVICE, signature="uu")
    def NotificationClosed(self, number, reason):
        pass

    def exercise(self):
        if mutation:
            if not (base/"ready").exists():
                return True
            command = "undo" if action.endswith(("undo","redo")) else "open"
            other = "open" if command == "undo" else "undo"
            if "retired-" in action:
                # The old peer remains connected and can still emit valid-looking actions.
                bus.release_name(SERVICE)
                self.new_bus = dbus.SessionBus(private=True)
                self.successor = Service(dbus.service.BusName(SERVICE, self.new_bus, do_not_queue=True),
                                         "/org/freedesktop/Notifications")
                self.successor.ActionInvoked(73, command)
            self.ActionInvoked(74, other)
            self.ActionInvoked(73, "unknown")
            if action.endswith(("closed", "expired")):
                self.NotificationClosed(73, 1 if action.endswith("expired") else 2)
            self.ActionInvoked(73, command)
            if "replay" in action:
                self.ActionInvoked(73, other)
            (base/"sent").touch()
            return False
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
if moving:
    src, dst = base/"home/A", base/"home/C"
    moved = {} if action.endswith("undo") else {"first": b"first data"}
    if action.endswith(("multi","redo")):
        moved["second"] = b"other data"
    before = {"first": b"first data", "second": b"other data"}
    for folder, wanted in [(dst, {"third": b"", **moved}),
                           (src, {k:v for k,v in before.items() if k not in moved})]:
        actual = {p.name:p.read_bytes() for p in folder.iterdir()}
        if actual != wanted:
            raise SystemExit(f"{action}: {folder} expected {wanted}, got {actual}")
elif mutation:
    original = {"first": b"first data", "second": b"other data"}
    renamed = {"first-1": b"first data", "second-2": b"other data"}
    actual = {p.name: p.read_bytes() for p in (base/"home/A").iterdir()}
    expected = original if action.endswith("undo") and "blocked" not in action and "retired-" not in action else renamed
    if actual != expected:
        raise SystemExit(f"{action}: expected {expected}, found {actual}")
if "retired-" in action and (not (base/"retired").exists() or (base/"wrong-owner").exists()):
    raise SystemExit("notification not retired on original peer")
print("PASS notification action", action)
