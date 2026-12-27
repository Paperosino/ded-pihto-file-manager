"""Private UDisks and a real offscreen application, no host devices or mounts."""
import os
from pathlib import Path
import subprocess
import sys
import time
from xml.sax.saxutils import escape

import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

SERVICE = "org.freedesktop.UDisks2"
ROOT = "/org/freedesktop/UDisks2"
MANAGER = "org.freedesktop.DBus.ObjectManager"
DRIVE = ROOT + "/drives/removable"
FS = SERVICE + ".Filesystem"
BLOCK = SERVICE + ".Block"


class Volume(dbus.service.Object):
    def __init__(self, owner, name, calls):
        self.name = name
        self.path = ROOT + "/block_devices/" + name
        self.calls = calls
        self.mounted = name == "mounted"
        super().__init__(owner, self.path)

    def properties(self):
        points = [dbus.ByteArray(b"/mock/media\0")] if self.mounted else []
        return {BLOCK: {
            "HintSystem": self.name == "system", "HintIgnore": False, "HintAuto": True,
            "Drive": dbus.ObjectPath(DRIVE), "DeviceNumber": dbus.UInt64(42),
            "IdUUID": self.name, "IdType": "vfat", "IdUsage": "filesystem",
        }, FS: {"MountPoints": dbus.Array(points, signature="ay")}}

    @dbus.service.method(FS, in_signature="a{sv}", out_signature="s")
    def Mount(self, options):
        self.calls.append((self.name, dict(options)))
        self.mounted = True
        return "/mock/media"


class Manager(dbus.service.Object):
    @dbus.service.signal(MANAGER, signature="oa{sa{sv}}")
    def InterfacesAdded(self, path, properties):
        pass

    @dbus.service.method(MANAGER, out_signature="a{oa{sa{sv}}}")
    def GetManagedObjects(self):
        return {DRIVE: {SERVICE + ".Drive": {
            "Removable": True, "MediaAvailable": True,
        }}} | {volume.path: volume.properties() for volume in self.volumes}


def exercise(bus, app):
    owner = dbus.service.BusName(SERVICE, bus=bus)
    manager = Manager(owner, ROOT)
    calls = []
    manager.volumes = [Volume(owner, name, calls)
                       for name in ("silent", "system", "mounted", "swapped", "valid", "last")]
    stats = dbus.Interface(bus.get_object("org.freedesktop.DBus", "/org/freedesktop/DBus"),
                           "org.freedesktop.DBus.Debug.Stats")
    loop = GLib.MainLoop()
    deadline = time.monotonic() + 25
    sent = False

    def poll():
        nonlocal sent
        if app.poll() is not None or time.monotonic() >= deadline or any(c[0] == "last" for c in calls):
            loop.quit()
            return False
        if sent:
            return True
        # The real observer subscribes after the first frame. Avoid racing its setup.
        if not any(SERVICE in rule and ROOT in rule
                   for rules in stats.GetAllMatchRules().values() for rule in rules):
            return True
        sent = True
        for volume in manager.volumes[1:]:
            props = volume.properties()
            if volume.name == "swapped":
                props[BLOCK]["IdUUID"] = "old-device"
            manager.InterfacesAdded(volume.path, props)
            if volume.name == "valid":
                manager.InterfacesAdded(volume.path, props)
        return True

    GLib.timeout_add(25, poll)
    loop.run()
    expected = [(name, {"auth.no_user_interaction": True}) for name in ("valid", "last")]
    if not sent or calls != expected or app.poll() is not None:
        raise RuntimeError(f"automount lifecycle failed: subscribed={sent}, calls={calls!r}")
    print("PASS private UDisks: two new filesystems only; no prompts, duplicates or stale targets")


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    root = Path(sys.argv[2]).resolve()
    root.mkdir(mode=0o700)
    env = {"PATH": "/usr/bin", "LANG": "C.UTF-8", "QT_QPA_PLATFORM": "offscreen",
           "QT_QUICK_BACKEND": "software", "GIO_USE_VFS": "local"}
    for key in ("HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_CONFIG_HOME",
                "XDG_STATE_HOME", "XDG_RUNTIME_DIR", "TMPDIR"):
        (root / key).mkdir(mode=0o700)
        env[key] = str(root / key)
    folder = root / "XDG_CONFIG_HOME/hics-fm"
    folder.mkdir(mode=0o700)
    (folder / "config.toml").write_text(
        "version=1\n[telemetry]\nenabled=false\n[storage]\nauto_mount_removable=true\n")
    address = "unix:path=" + str(root / "bus")
    env.update(DBUS_SYSTEM_BUS_ADDRESS=address, DBUS_SESSION_BUS_ADDRESS=address)
    config = root / "bus.xml"
    config.write_text(f"""<busconfig><type>session</type><listen>{escape(address)}</listen>
        <policy context="default"><allow user="*"/><allow own="*"/>
        <allow send_destination="*"/><allow receive_sender="*"/></policy></busconfig>""")
    DBusGMainLoop(set_as_default=True)
    with subprocess.Popen(["dbus-daemon", "--nofork", "--config-file=" + str(config),
                           "--print-address=1"], stdout=subprocess.PIPE, env=env) as daemon:
        try:
            if not daemon.stdout.readline().startswith(address.encode()):
                raise RuntimeError("private bus unavailable")
            bus = dbus.bus.BusConnection(address)
            with (root / "app.log").open("xb") as log, subprocess.Popen(
                    [binary], cwd=env["HOME"], env=env, stdout=log, stderr=log) as app:
                try:
                    exercise(bus, app)
                finally:
                    app.terminate()
                    try:
                        app.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        app.kill()
        finally:
            daemon.terminate()


if __name__ == "__main__":
    main()
