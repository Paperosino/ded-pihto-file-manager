"""Private notification receiver, independent TAR reader and no-clobber checks."""
import os
from pathlib import Path
import subprocess
import sys
import tarfile

import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

DBusGMainLoop(set_as_default=True)
service = "org.freedesktop.Notifications"
root = Path(os.environ["D"])
home = root/"home"
case = os.environ["CASE"]
source = home/("Мой #100% ?.txt" if case == "escaped" else "a.txt")
target = home/(source.name+".tar")
part = home/(target.name+".part")
silent = case in ("cancel","conflict","replace","part","nonempty")
if case in ("directory","nonempty"):
    source.mkdir()
    if case == "nonempty":
        (source/"child").write_bytes(b"private")
else:
    source.write_bytes(b"exact")
if case == "multiple":
    (home/"b.txt").write_bytes(b"second")
original = source.stat()
loop = GLib.MainLoop()


class Receiver(dbus.service.Object):
    calls = 0
    closed = []
    valid = False

    @dbus.service.method(service, in_signature="susssasa{sv}i", out_signature="u")
    def Notify(self, app, previous, icon, title, body, actions, hints, expiry):
        self.calls += 1
        self.valid = (not previous and not body and title == "TAR-архив создан." and expiry == 10000
                      and list(actions) == ["open","Открыть папку"] and target.is_file()
                      and not part.exists() and hints.get("desktop-entry") == "org.hics.Files")
        (root/"received").touch()
        GLib.timeout_add(70, self.exercise)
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
        if not (root/"ready").exists():
            return True
        self.ActionInvoked(82, "open")
        self.ActionInvoked(81, "undo")
        if case == "expired":
            self.NotificationClosed(81, 1)
        self.ActionInvoked(81, "open")
        self.ActionInvoked(81, "open")
        (root/"sent").touch()
        return False


bus = dbus.SessionBus()
receiver = Receiver(dbus.service.BusName(service, bus, do_not_queue=True),
                    "/org/freedesktop/Notifications")
with subprocess.Popen([sys.argv[2]], env=dict(os.environ, LD_PRELOAD=sys.argv[1])) as child:
    def done():
        if child.poll() is None:
            return True
        loop.quit()
        return False
    GLib.timeout_add(80, done)
    loop.run()
    if child.returncode or not (root/"result.png").is_file():
        raise RuntimeError(f"TAR {case}: rc={child.returncode}")

if receiver.calls != int(not silent) or (not silent and not receiver.valid):
    raise RuntimeError("incorrect TAR notification")
if receiver.closed != ([] if silent or case == "expired" else [81]):
    raise RuntimeError(f"unexpected retirement: {receiver.closed}")
if case == "replace":
    if source.read_bytes()!=b"replacement":
        raise RuntimeError("changed replacement")
    source = home/"original"
if not os.path.samestat(original,source.stat()) or (source.is_file() and source.read_bytes()!=b"exact"):
    raise RuntimeError("changed source")
if case == "nonempty" and (source/"child").read_bytes()!=b"private":
    raise RuntimeError("lost child")
if case == "part":
    if part.read_bytes()!=b"keep":
        raise RuntimeError("overwrote reserved part")
elif part.exists():
    raise RuntimeError("left abandoned part")
if case == "conflict":
    if target.read_bytes()!=b"keep":
        raise RuntimeError("overwrote target")
elif silent:
    if target.exists():
        raise RuntimeError("unexpected archive")
else:
    with tarfile.open(target,"r:") as archive:
        expected = [source.name]
        if case == "multiple":
            expected.append("b.txt")
        if sorted(archive.getnames())!=sorted(expected):
            raise RuntimeError(f"wrong members: {archive.getnames()}")
        for name in expected:
            item = archive.getmember(name)
            if case == "directory":
                if not item.isdir():
                    raise RuntimeError("lost empty directory")
            elif archive.extractfile(item).read()!=(b"exact" if name==source.name else b"second"):
                raise RuntimeError("wrong member bytes")
print("PASS TAR notification", case)
