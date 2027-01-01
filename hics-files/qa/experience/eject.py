"""Private UDisks fixture. No host device paths or system bus."""
import os
import subprocess
import sys
import time
from pathlib import Path

import dbus
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from storage_fixture import DRIVE_PATH, DRIVE, ROOT, FS
from view_profile import prepare_config


class Volume(dbus.service.Object):
    def __init__(self, manager, index):
        self.manager = manager
        self.index = index
        self.id = ROOT + "/block_devices/test" + str(index)
        self.path = manager.case / "home" / ("Volume" + str(index))
        self.path.mkdir()
        (self.path / "sentinel").write_bytes(b"held")
        self.mounted = manager.mode != "offline"
        super().__init__(manager.bus, self.id)

    def properties(self):
        points = [dbus.ByteArray(os.fsencode(self.path) + b"\0")] if self.mounted else []
        return {"org.freedesktop.UDisks2.Block": {
            "Drive": dbus.ObjectPath(DRIVE_PATH), "HintSystem": False, "HintIgnore": False,
            "DeviceNumber": dbus.UInt64(self.path.stat().st_dev), "IdType": "ext4",
            "Device": dbus.ByteArray(b"/dev/mock\0"), "IdUUID": str(self.index),
            "IdLabel": "Partition " + str(self.index)},
            FS: {"MountPoints": dbus.Array(points, signature="ay")}}

    @dbus.service.method(FS, in_signature="a{sv}", out_signature="", async_callbacks=("done", "fail"))
    def Unmount(self, options, done, fail):
        m = self.manager
        if options or not self.mounted:
            raise RuntimeError("forced or repeated unmount")
        m.calls.append("unmount" + str(self.index))
        if m.mode == "busy" and len(m.calls) == 1:
            m.held = (self.path / "sentinel").open("rb")
            fail(dbus.exceptions.DBusException("busy", name="org.freedesktop.UDisks2.Error.DeviceBusy"))
            return
        if m.mode == "busy" and len(m.calls) == 2:
            m.held.close()
        if m.mode == "denied" and self.index == 1:
            fail(dbus.exceptions.DBusException("denied", name="org.freedesktop.UDisks2.Error.NotAuthorized"))
            return
        if m.mode == "lost":
            m.gone = True
        if m.mode == "slow":
            (m.case / "waiting").touch()
            def complete():
                if not (m.case / "release").exists():
                    return True
                self.mounted = False
                done()
                return False
            GLib.timeout_add(25, complete)
            return
        self.mounted = False
        done()


class Drive(dbus.service.Object):
    @dbus.service.method(DRIVE, in_signature="a{sv}", out_signature="")
    def Eject(self, options):
        m = self.manager
        if options or m.gone or any(v.mounted for v in m.volumes):
            raise RuntimeError("unsafe eject")
        m.calls.append("eject")
        m.gone = True


class Manager(dbus.service.Object):
    @dbus.service.method("org.freedesktop.DBus.ObjectManager", out_signature="a{oa{sa{sv}}}")
    def GetManagedObjects(self):
        if self.gone:
            return {}
        return {DRIVE_PATH: {DRIVE: {"Ejectable": self.mode != "unsupported", "Removable": True}},
                **{v.id: v.properties() for v in self.volumes}}


def run(app, case, probe, mode, expected):
    case.mkdir()
    env = dict(PATH="/usr/bin:/bin", LANG="C.UTF-8", QT_QPA_PLATFORM="offscreen",
               QT_QUICK_BACKEND="software", GIO_USE_VFS="local", EJECT_CASE=mode)
    for key in ("HOME", "XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_RUNTIME_DIR",
                "XDG_CACHE_HOME", "XDG_STATE_HOME", "TMPDIR"):
        directory = case / ("home" if key == "HOME" else key)
        directory.mkdir()
        env[key] = str(directory)
    m = None
    env["EJECT_HOLDER"] = f'{Path("/proc/self/comm").read_text().strip()} (PID {os.getpid()})'
    prepare_config(Path(env["XDG_CONFIG_HOME"]))
    daemon = subprocess.Popen(["dbus-daemon", "--session", "--nofork", "--print-address=1"],
                              stdout=subprocess.PIPE, env=env)
    try:
        address = daemon.stdout.readline().decode().strip()
        if not address.startswith("unix:"):
            raise RuntimeError("private bus failed")
        env.update(DBUS_SYSTEM_BUS_ADDRESS=address, DBUS_SESSION_BUS_ADDRESS=address, LD_PRELOAD=str(probe))
        bus = dbus.bus.BusConnection(address)
        bus.request_name("org.freedesktop.UDisks2")
        m = Manager(bus, ROOT)
        m.held = None
        m.bus, m.mode, m.case, m.calls, m.gone = bus, mode, case, [], False
        m.volumes = [Volume(m, i) for i in range(2 if mode in ("two", "denied", "offline") else 1)]
        drive = Drive(bus, DRIVE_PATH)
        drive.manager = m
        loop = GLib.MainLoop()
        log = case / "app.log"
        with log.open("wb") as stream, subprocess.Popen([app], env=env, cwd=case/"home",
                stdout=stream, stderr=stream) as client:
            deadline = time.monotonic() + 30
            def check_exit():
                if client.poll() is None and time.monotonic() < deadline:
                    return True
                loop.quit()
                return False
            GLib.timeout_add(30, check_exit)
            loop.run()
            if client.poll() is None:
                client.kill()
            rc = client.wait()
        bus.close()
        text = log.read_text()
        if rc or "PASS safe removal" not in text or "hics-fm-qml:" in text or m.calls != expected:
            raise RuntimeError((mode, rc, m.calls, text[-1000:]))
        print("PASS", mode, m.calls, flush=True)
    finally:
        if m is not None and m.held is not None:
            m.held.close()
        daemon.terminate()
        daemon.wait()


if __name__ == "__main__":
    os.umask(0o077)
    DBusGMainLoop(set_as_default=True)
    binary, base = map(lambda arg: Path(arg).resolve(), sys.argv[1:])
    base.mkdir()
    probe = base / "probe.so"
    flags = subprocess.check_output(["pkg-config", "--cflags", "--libs", "Qt6Quick", "Qt6Test"], text=True).split()
    subprocess.run(["g++", "-shared", "-fPIC", "-std=c++20", "-DEJECT_PROBE",
                    "qa/keyboard/storage-devices.cpp", "-o", probe, *flags], check=True)
    failures = []
    for mode, expected in dict(offline=["eject"], one=["unmount0", "eject"], two=["unmount0", "unmount1", "eject"],
            busy=["unmount0", "unmount0", "eject"], denied=["unmount0", "unmount1"], lost=["unmount0"],
            slow=["unmount0", "eject"], unsupported=["unmount0"]).items():
        try:
            run(binary, base/mode, probe, mode, expected)
        except RuntimeError as err:
            failures.append(str(err))
    if failures:
        raise SystemExit("\n".join(failures))
