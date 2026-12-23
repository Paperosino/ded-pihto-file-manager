"""Exercise Qt and GIO against a private bus without any activatable services."""
from fixture_checks import fixture_check
import os
from pathlib import Path
import subprocess
import time
from xml.sax.saxutils import escape

import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

ROOT = '/org/freedesktop/UDisks2'
FS = 'org.freedesktop.UDisks2.Filesystem'


class Volume(dbus.service.Object):
    mounted = False

    def __init__(self, bus, path):
        super().__init__(bus, ROOT + '/block_devices/test')
        self.path = path
        self.calls = []

    @dbus.service.method(FS, in_signature='a{sv}', out_signature='s')
    def Mount(self, options):
        fixture_check(not options and not self.mounted)
        if not self.calls:
            self.calls.append('denied')
            raise dbus.exceptions.DBusException('denied', name='org.freedesktop.UDisks2.Error.NotAuthorized')
        self.calls.append('mount')
        self.mounted = True
        return str(self.path)

    @dbus.service.method(FS, in_signature='a{sv}', out_signature='')
    def Unmount(self, options):
        fixture_check(not options and self.mounted)
        self.calls.append('unmount')
        if self.calls.count('unmount') == 1:
            self.held = (self.path / 'test.txt').open('rb')
            raise dbus.exceptions.DBusException('busy', name='org.freedesktop.UDisks2.Error.DeviceBusy')
        self.held.close()
        self.mounted = False


DRIVE = 'org.freedesktop.UDisks2.Drive'
DRIVE_PATH = ROOT + '/drives/test'


class Drive(dbus.service.Object):
    @dbus.service.method(DRIVE, in_signature='a{sv}', out_signature='')
    def Eject(self, options):
        fixture_check(not options and not self.volume.mounted)
        self.volume.calls.append('eject')


class Manager(dbus.service.Object):
    @dbus.service.method('org.freedesktop.DBus.ObjectManager', out_signature='a{oa{sa{sv}}}')
    def GetManagedObjects(self):
        paths = [dbus.ByteArray(os.fsencode(self.volume.path) + b'\0')] if self.volume.mounted else []
        if 'eject' in self.volume.calls:
            return {}
        return {DRIVE_PATH: {DRIVE: {'Ejectable': True, 'Removable': True}}} | {ROOT + '/block_devices/' + name: {
            'org.freedesktop.UDisks2.Block': {
                'Drive': dbus.ObjectPath('/' if system else DRIVE_PATH),
                'HintSystem': system, 'HintIgnore': False, 'DeviceNumber': dbus.UInt64(self.volume.path.stat().st_dev),
                'Size': dbus.UInt64(4000000000), 'IdType': 'ext4',
                'Device': dbus.ByteArray(b'/dev/mock\0'), 'IdUUID': 'fixture', 'IdLabel': 'Test volume'},
            FS: {'MountPoints': dbus.Array(paths, signature='ay')}}
            for name, system in [('test', False), ('system', True)]}


def run_storage(env, binary, case):
    pressure = os.environ.get("HICS_FM_TEST_NETWORK_PRESSURE") == "1"
    if pressure:
        env.update(HICS_FM_TEST_NETWORK_PRESSURE="1", HICS_FM_POOL_BLOCKING="8")
    if os.environ.get("HICS_TEST_NO_SFTP") == "1":
        env["HICS_TEST_NO_SFTP"] = "1"
    else:
        policy = case / "config/hics-files/network.toml"
        policy.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
        policy.write_text("[backends]\nsftp='gvfs'\n")
        policy.chmod(0o600)
    address = 'unix:path=' + str(case / 'mock-bus')
    config = case / 'bus.conf'
    config.write_text(f"""<busconfig><type>session</type><listen>{escape(address)}</listen>
        <policy context="default"><allow user="*"/><allow own="*"/>
        <allow send_destination="*"/><allow receive_sender="*"/></policy></busconfig>""")
    env.update(HICS_FM_TEST_HOLDER_PID=str(os.getpid()), DBUS_SYSTEM_BUS_ADDRESS=address, DBUS_SESSION_BUS_ADDRESS=address, GIO_USE_VFS='local')
    DBusGMainLoop(set_as_default=True)
    with subprocess.Popen(['dbus-daemon', '--nofork', '--config-file=' + str(config),
                           '--print-address=1'], stdout=subprocess.PIPE, env=env) as daemon:
        try:
            fixture_check(daemon.stdout.readline().startswith(address.encode()))
            bus = dbus.bus.BusConnection(address)
            owner = dbus.service.BusName('org.freedesktop.UDisks2', bus=bus)
            manager = Manager(owner, ROOT)
            manager.volume = Volume(owner, case / 'home/Volume')
            drive = Drive(owner, DRIVE_PATH)
            drive.volume = manager.volume
            loop = GLib.MainLoop()
            deadline = time.monotonic() + 42
            with (case / 'storage.log').open('wb') as log, subprocess.Popen(
                    [binary, '--smoke-test'], env=env, stdout=log, stderr=log) as app:
                def poll():
                    if app.poll() is None and time.monotonic() < deadline:
                        return True
                    loop.quit()
                    return False
                GLib.timeout_add(25, poll)
                try:
                    loop.run()
                finally:
                    if app.poll() is None:
                        app.kill()
            data = (case / 'storage.log').read_bytes()
            # Scan even on failure. Never echo the tail of an untrusted log.
            diagnostic = case / 'storage-diagnostic.log'
            with diagnostic.open('wb') as log:
                status = subprocess.run([binary, '--diagnose'], env=env, stdout=log,
                                        stderr=log, timeout=10).returncode
            scanner = Path(__file__).resolve().parents[1] / 'ci/check-artifacts.sh'
            subprocess.run([scanner, case / 'storage.log', diagnostic], check=True)
            fixture_check(status, '==', 0)
            fixture_check(app.returncode, '==', 0)
            fixture_check(b'PASS: private storage lifecycle' in data, invariant='storage lifecycle')
            if pressure:
                fixture_check(b'PASS cancelled queued server connection' in data,
                              invariant='cancel a queued server request using the toolbar')
                fixture_check(b'PASS network saturation: 8 reads, queued sentinel, 2 connection permits, drained' in data,
                              invariant='UDisks completed with network workers blocked')
                print('PASS storage under network saturation')
            fixture_check(manager.volume.calls, '==', ['denied', 'mount', 'unmount', 'unmount', 'eject'])
        finally:
            daemon.terminate()
