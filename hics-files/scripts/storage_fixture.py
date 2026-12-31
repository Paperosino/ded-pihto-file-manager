"""Exercise Qt and GIO against a private bus without any activatable services."""
from fixture_checks import fixture_check
from contextlib import ExitStack
import os
from pathlib import Path
import stat
import subprocess
import time
from xml.sax.saxutils import escape

import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

ROOT = '/org/freedesktop/UDisks2'
FS = 'org.freedesktop.UDisks2.Filesystem'


def check_mount_request(message):
    fixture_check(message.get_destination(), '==', 'org.freedesktop.UDisks2')
    fixture_check(message.get_path(), '==', ROOT + '/block_devices/test')
    fixture_check(message.get_interface(), '==', FS)
    fixture_check(message.get_member(), '==', 'Mount')
    fixture_check(message.get_allow_interactive_authorization(), '==', True)
    fixture_check(message.get_no_reply(), '==', False)


POLKIT = 'org.freedesktop.PolicyKit1'
AUTHORITY = POLKIT + '.Authority'
AUTH_PATH = '/org/freedesktop/PolicyKit1/Authority'
ACTION = 'org.freedesktop.udisks2.filesystem-mount'
CHECK = '(sa{sv})sa{ss}us'


class Authority(dbus.service.Object):
    def __init__(self, udisks, volume):
        super().__init__()
        self.udisks = udisks
        self.volume = volume
        self.decisions = []

    @dbus.service.method(AUTHORITY, in_signature=CHECK, out_signature='(bba{ss})',
                         sender_keyword='sender')
    def CheckAuthorization(self, subject, action, details, flags, token, sender=None):
        fixture_check(sender, '==', self.udisks)
        fixture_check(self.volume.pending is not None)
        fixture_check(subject, '==', ('system-bus-name', {'name': self.volume.pending}))
        fixture_check(action, '==', ACTION)
        fixture_check(details, '==', {'device': '/dev/mock'})
        fixture_check(flags, '==', 1)
        fixture_check(token, '==', '')
        fixture_check(len(self.decisions), '<', 2)
        allowed = len(self.decisions) == 1
        self.decisions.append((self.volume.pending, allowed))
        return allowed, False, {}


class Volume(dbus.service.Object):
    def __init__(self, path):
        super().__init__()
        self.path = path
        self.calls = []
        self.requests = []
        self.pending = None
        self.mounted = False
        self.original = self.snapshot()
        self.cancel_case = None
        self.late_error = None

    def snapshot(self):
        item = self.path / 'test.txt'
        fixture_check(list(self.path.iterdir()), '==', [item])
        directory = self.path.lstat()
        info = item.lstat()
        fixture_check(stat.S_ISREG(info.st_mode) and info.st_size == len(b'fixture'))
        return (directory.st_dev, directory.st_ino, directory.st_ctime_ns,
                info.st_dev, info.st_ino, info.st_mode, info.st_ctime_ns, item.read_bytes())

    def mount_points(self):
        return [dbus.ByteArray(os.fsencode(self.path) + b'\0')] if self.mounted else []

    def check_unmounted(self):
        fixture_check(self.mount_points(), '==', [])
        fixture_check(self.snapshot(), '==', self.original)

    @dbus.service.method(FS, in_signature='a{sv}', out_signature='s', message_keyword='message',
                         connection_keyword='connection', async_callbacks=('reply', 'fail'))
    def Mount(self, options, reply, fail, message=None, connection=None):
        check_mount_request(message)
        fixture_check(not options and self.pending is None)
        self.check_unmounted()
        if self.cancel_case and not self.calls:
            marker = self.cancel_case / 'mount-pending'
            if self.late_error is None:
                self.late_error = fail
                marker.touch(exist_ok=False)
                return
            # The retry is a bus-level barrier. Deliver the stale error only now.
            self.late_error(dbus.exceptions.DBusException(
                'stale mount', name='org.freedesktop.UDisks2.Error.DeviceBusy'))
            self.late_error = None
            self.cancel_case = None
            marker.unlink()
        # Inject the exact remote error before a second policy consultation.
        if self.calls == ['denied']:
            self.calls.append('bus-denied')
            fail(dbus.exceptions.DBusException(
                'access denied', name='org.freedesktop.DBus.Error.AccessDenied'))
            return
        self.pending = message.get_sender()
        fixture_check(self.pending and self.pending.startswith(':'))
        self.requests.append(self.pending)

        def decided(*results):
            self.pending = None
            try:
                self.check_unmounted()
                ((allowed, challenge, details),) = results
                fixture_check(isinstance(allowed, (bool, dbus.Boolean)))
                fixture_check(not challenge and not details)
            except Exception as error:
                fail(error)
                return
            if not allowed:
                self.calls.append('denied')
                fail(dbus.exceptions.DBusException(
                    'denied', name='org.freedesktop.UDisks2.Error.NotAuthorized'))
                return
            self.calls.append('mount')
            self.mounted = True
            reply(str(self.path))

        def failed(error):
            self.pending = None
            fail(error)

        subject = ('system-bus-name', {'name': dbus.String(self.pending, variant_level=1)})
        connection.call_async(POLKIT, AUTH_PATH, AUTHORITY, 'CheckAuthorization', CHECK,
                              (subject, ACTION, {'device': '/dev/mock'}, 1, ''),
                              decided, failed, timeout=3.0)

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
    removal_case = None

    @dbus.service.method(DRIVE, in_signature='a{sv}', out_signature='', async_callbacks=('done', 'fail'))
    def Eject(self, options, done, fail):
        fixture_check(not options and not self.volume.mounted)
        calls = self.volume.calls
        if self.removal_case is None:
            calls.append('eject')
            done()
            return
        if 'eject-denied' not in calls:
            calls.append('eject-denied')
            fail(dbus.exceptions.DBusException('denied', name='org.freedesktop.UDisks2.Error.NotAuthorized'))
            return
        if 'eject-retained' not in calls:
            calls.append('eject-retained')
            done()  # Successful method return, but GetManagedObjects still lists it.
            return
        calls.append('eject-request')
        (self.removal_case / 'eject-pending').touch(exist_ok=False)

        def release():
            if not (self.removal_case / 'eject-release').exists():
                return True
            calls.append('eject')
            done()
            return False

        GLib.timeout_add(20, release)


class Manager(dbus.service.Object):
    @dbus.service.method('org.freedesktop.DBus.ObjectManager', out_signature='a{oa{sa{sv}}}')
    def GetManagedObjects(self):
        paths = self.volume.mount_points()
        if 'eject' in self.volume.calls:
            return {}
        return {DRIVE_PATH: {DRIVE: {'Ejectable': True, 'Removable': True}}} | {ROOT + '/block_devices/' + name: {
            'org.freedesktop.UDisks2.Block': {
                'Drive': dbus.ObjectPath('/' if system else DRIVE_PATH),
                'HintSystem': system, 'HintIgnore': False, 'DeviceNumber': dbus.UInt64(self.volume.path.stat().st_dev),
                'Size': dbus.UInt64(4000000000), 'IdType': 'ext4',
                'Device': dbus.ByteArray(b'/dev/mock\0'), 'IdUUID': 'fixture', 'IdLabel': 'Test volume'},
            FS: {'MountPoints': dbus.Array([] if system else paths, signature='ay')}}
            for name, system in [('test', False), ('system', True)]}


def run_storage(env, binary, case, *, keyboard=None):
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
        # Close both private connections before terminating their bus. BusName
        # finalizers can otherwise try ReleaseName after daemon shutdown.
        with ExitStack() as cleanup:
            cleanup.callback(daemon.terminate)

            def service(name):
                connection = dbus.bus.BusConnection(address)
                cleanup.callback(connection.close)
                fixture_check(connection.request_name(name, dbus.bus.NAME_FLAG_DO_NOT_QUEUE),
                              '==', dbus.bus.REQUEST_NAME_REPLY_PRIMARY_OWNER)
                return connection

            fixture_check(daemon.stdout.readline().startswith(address.encode()))
            bus = service('org.freedesktop.UDisks2')
            manager = Manager(bus, ROOT)
            manager.volume = Volume(case / 'home/Volume')
            if keyboard is not None:
                manager.volume.cancel_case = case
            manager.volume.add_to_connection(bus, ROOT + '/block_devices/test')
            policy_bus = service(POLKIT)
            authority = Authority(bus.get_unique_name(), manager.volume)
            authority.add_to_connection(policy_bus, AUTH_PATH)
            drive = Drive(bus, DRIVE_PATH)
            drive.volume = manager.volume
            drive.removal_case = case if keyboard is not None else None
            loop = GLib.MainLoop()
            deadline = time.monotonic() + 42
            command = [binary, '--smoke-test'] if keyboard is None else [binary]
            client = env if keyboard is None else dict(env, LD_PRELOAD=str(keyboard))
            with (case / 'storage.log').open('wb') as log, subprocess.Popen(
                    command, env=client, stdout=log, stderr=log) as app:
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
            if keyboard is None:
                fixture_check(b'PASS: private storage lifecycle' in data, invariant='storage lifecycle')
            else:
                fixture_check(manager.volume.cancel_case is None and manager.volume.late_error is None)
                fixture_check(data.count(b'UX003 mount keyboard ready_ns='), '==', 1)
                marker = b'PASS: keyboard mount denied retry busy unmount eject'
                fixture_check(data.splitlines().count(marker), '==', 1)
                for error in (b'hics-fm-qml:', b'Ambiguous shortcut', b'Binding loop'):
                    fixture_check(error, 'not in', data)
            if pressure:
                fixture_check(b'PASS cancelled queued server connection' in data,
                              invariant='cancel a queued server request using the toolbar')
                fixture_check(b'PASS network saturation: 8 reads, queued sentinel, 2 connection permits, drained' in data,
                              invariant='UDisks completed with network workers blocked')
                print('PASS storage under network saturation')
            fixture_check(len(manager.volume.requests), '==', 2)
            fixture_check(authority.decisions, '==', list(zip(manager.volume.requests, [False, True])))
            fixture_check(manager.volume.pending is None)
            manager.volume.check_unmounted()
            prefix = ['denied', 'bus-denied', 'mount', 'unmount', 'unmount']
            if keyboard is not None:
                prefix.extend(['eject-denied', 'eject-retained', 'eject-request'])
                fixture_check(data.splitlines().count(b'PASS drive motion pending retained denied confirmed'), '==', 1)
            fixture_check(manager.volume.calls, '==', prefix + ['eject'])
