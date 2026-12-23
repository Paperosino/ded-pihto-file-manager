"""Private notification receiver and independent disk checks for real GUI extraction."""
import os
from pathlib import Path
import subprocess
import sys
import zipfile

import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

DBusGMainLoop(set_as_default=True)
service = "org.freedesktop.Notifications"
root = Path(os.environ["D"])
home = root/"home"
case = os.environ["CASE"].removeprefix("notice-")
damaged = case in ("damaged", "discard", "manual")
undo = damaged or case == "stop"
name = "Мой #100% ?" if case == "escaped" else "bundle"
archive = home/(name+".zip")
with zipfile.ZipFile(archive, "w") as z:
    z.writestr("first", b"prefix")
    if damaged:
        for i in range(3):
            z.writestr(f"bad{i}", b"test-CRC")
    if case == "stop":
        for i in range(2500):
            z.writestr(f"data{i}", str(i))
    z.writestr("last", b"suffix")
if damaged:
    archive.write_bytes(archive.read_bytes().replace(b"test-CRC", b"fail-CRC"))
if case == "invalid":
    archive.write_bytes(b"invalid archive")
source = archive.read_bytes()
loop = GLib.MainLoop()


class Receiver(dbus.service.Object):
    calls = 0
    closed = 0
    valid = False

    @dbus.service.method(service, in_signature="susssasa{sv}i", out_signature="u")
    def Notify(self, app, previous, icon, title, body, actions, hints, expiry):
        self.calls += 1
        expected = "Повреждено записей: 3" if damaged else (
            "Распаковка отменена." if undo else "Распаковка завершена.")
        self.valid = (not previous and not body and title == expected and expiry == 10000 and
                      list(actions) == (["undo", "Отменить"] if undo else ["open", "Открыть папку"]))
        (root/"received").touch()
        GLib.timeout_add(60, self.exercise)
        return 81

    @dbus.service.method(service, in_signature="u", out_signature="")
    def CloseNotification(self, number):
        if number == 81:
            self.closed += 1

    @dbus.service.signal(service, signature="us")
    def ActionInvoked(self, number, command):
        pass

    @dbus.service.signal(service, signature="uu")
    def NotificationClosed(self, number, reason):
        pass

    def exercise(self):
        if not (root/"ready").exists():
            return True
        command = "undo" if undo else "open"
        self.ActionInvoked(82, command)
        self.ActionInvoked(81, "open" if undo else "undo")
        if case == "expired":
            self.NotificationClosed(81, 1)
        self.ActionInvoked(81, command)
        self.ActionInvoked(81, command)
        (root/"sent").touch()
        return False


bus = dbus.SessionBus()
receiver = Receiver(dbus.service.BusName(service, bus, do_not_queue=True),
                    "/org/freedesktop/Notifications")
env = dict(os.environ, LD_PRELOAD=sys.argv[1], EXPECTED=str(home/name))
with subprocess.Popen([sys.argv[2]], env=env) as child:
    def done():
        if child.poll() is None:
            return True
        loop.quit()
        return False
    GLib.timeout_add(80, done)
    loop.run()
    if child.returncode or archive.read_bytes()!=source:
        raise RuntimeError(f"extraction {case} failed, rc={child.returncode}")
if case == "invalid":
    if receiver.calls or (home/name).exists():
        raise RuntimeError("unpublished extraction announced")
else:
    if receiver.calls != 1 or not receiver.valid or receiver.closed != int(case != "expired"):
        raise RuntimeError(f"notice {case}: {receiver.calls}, {receiver.valid}, {receiver.closed}")
    dest = home/name
    if undo:
        if dest.exists():
            raise RuntimeError("published partial output")
        location = home if case == "discard" else root/"data/Trash/files"
        dest, = location.glob(".hics-extract-*.partial")
        if case != "discard" and list(home.glob(".hics-extract-*.partial")):
            raise RuntimeError("partial result still present after undo")
    elif case == "temporary":
        if dest.exists():
            raise RuntimeError("temporary extraction published beside archive")
        dest = Path((root/"opened").read_text())
        if dest.parent != Path("/var/tmp") or not dest.name.startswith("hics-extract-") or dest.stat().st_mode & 0o777 != 0o700:
            raise RuntimeError("unexpected temporary directory")
    if (dest/"first").read_bytes()!=b"prefix" or list(dest.glob("bad*")):
        raise RuntimeError("incorrect extracted data")
    if case!="stop" and (dest/"last").read_bytes()!=b"suffix":
        raise RuntimeError("incorrect final member")
print("PASS extraction notice", case)
