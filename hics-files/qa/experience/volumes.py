"""Private UDisks ObjectManager for F01. No host service or real unmount."""
import os
import subprocess
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

SERVICE = "org.freedesktop.UDisks2"
ROOT = "/org/freedesktop/UDisks2"
FS = SERVICE + ".Filesystem"


class Manager(dbus.service.Object):
    third = False

    @dbus.service.method("org.freedesktop.DBus.ObjectManager", out_signature="a{oa{sa{sv}}}")
    def GetManagedObjects(self):
        rows = {}
        for name in ("alpha", "beta", "external", "system", "ignore", "pseudo"):
            points = [] if name == "external" and not self.third else [
                dbus.ByteArray(f"/work/{name}\0".encode())]
            block = dict(DeviceNumber=dbus.UInt64(42), IdLabel="Data", IdUUID=name,
                         Device=dbus.ByteArray(f"/dev/{name}\0".encode()),
                         HintSystem=name == "system", HintIgnore=name == "ignore",
                         IdType="proc" if name == "pseudo" else "ext4")
            rows[ROOT + "/block_devices/" + name] = {
                SERVICE + ".Block": block, FS: {"MountPoints": dbus.Array(points, signature="ay")}}
        return rows

    @dbus.service.signal("org.freedesktop.DBus.Properties", signature="sa{sv}as")
    def PropertiesChanged(self, interface, changed, invalidated):
        pass

    @dbus.service.method("test.Storage", in_signature="b")
    def External(self, mounted):
        self.third = mounted
        self.PropertiesChanged(FS, {}, ["MountPoints"])


DBusGMainLoop(set_as_default=True)
owner = dbus.service.BusName(SERVICE, bus=dbus.SystemBus())
manager = Manager(owner, ROOT)
loop = GLib.MainLoop()
app = subprocess.Popen(["/app"], env=dict(os.environ, LD_PRELOAD="/probe.so"))
GLib.child_watch_add(app.pid, lambda pid, status: (
    setattr(app, "returncode", os.waitstatus_to_exitcode(status)), loop.quit()))
loop.run()
raise SystemExit(app.returncode)
