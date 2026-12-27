"""Private host backend. The real xdg-desktop-portal handles all requests and grants."""
import contextlib
import os
from pathlib import Path
import subprocess
import sys

import dbus
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

if (os.environ.get('HOME') != str(Path.cwd() / 'home')
        or not Path(os.environ['XDG_RUNTIME_DIR']).samefile(Path.cwd() / 'run')):
    raise RuntimeError('use frontend.sh with a private runtime')
DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
base = Path.cwd()
app = 'org.hics.Files'
folder = base / 'home/selected'
folder.mkdir()
source = folder / 'a b.txt'
source.write_bytes(b'portal proof')
markers = base / 'home/.var/app' / app / 'data/markers'
markers.mkdir(parents=True)
sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from view_profile import prepare_config
prepare_config(markers.parents[1] / "config")
calls = []
opens = []
iface = 'org.freedesktop.impl.portal.FileChooser'


class ScriptedSelection(dbus.service.Object):
    @dbus.service.method('org.freedesktop.DBus.Properties', in_signature='s', out_signature='a{sv}')
    def GetAll(self, name):
        return {'version': dbus.UInt32(4)} if name == iface else {}

    @dbus.service.method('org.freedesktop.impl.portal.AppChooser', in_signature='ossasa{sv}', out_signature='ua{sv}')
    def ChooseApplication(self, handle, app_id, parent, choices, options):
        # Deliberately cancel the secondary application chooser.
        opens.append(app_id)
        return 1, dbus.Dictionary({}, signature='sv')

    @dbus.service.method(iface, in_signature='osssa{sv}', out_signature='ua{sv}', sender_keyword='sender')
    def OpenFile(self, handle, app_id, parent, title, options, sender=None):
        if (sender != bus.get_name_owner('org.freedesktop.portal.Desktop') or app_id != app
                or not title or not handle.startswith('/org/freedesktop/portal/desktop/request/')
                or options.get('multiple') or len(calls) >= 2
                or bool(options.get('directory')) != bool(calls)):
            raise ValueError(f'wrong portal request {app_id} {options}')
        choice = folder if calls else source
        calls.append(handle)
        return 0, {'uris': dbus.Array([choice.as_uri()], signature='s')}


@contextlib.contextmanager
def process(cmd):
    proc = subprocess.Popen(cmd)
    try:
        yield proc
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=3)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()


name = dbus.service.BusName('org.freedesktop.impl.portal.desktop.fixture', bus=bus, do_not_queue=True)
backend = ScriptedSelection(name, '/org/freedesktop/portal/desktop')
with contextlib.ExitStack() as stack:
    for binary, service in [('xdg-permission-store', 'org.freedesktop.impl.portal.PermissionStore'),
                            ('xdg-document-portal', 'org.freedesktop.portal.Documents'),
                            ('xdg-desktop-portal', 'org.freedesktop.portal.Desktop')]:
        stack.enter_context(process(['/usr/lib/' + binary]))
        ready = stack.enter_context(process(['gdbus', 'wait', '--session', '-t', '12', service]))
        wait = GLib.MainLoop()
        def poll_name():
            if ready.poll() is None:
                return True
            wait.quit()
            return False
        GLib.timeout_add(60, poll_name)
        wait.run()
        if ready.returncode != 0:
            raise RuntimeError(f'{service} did not start')
    env = dict(PORTAL_CASE=markers, PORTAL_MODE='frontend', ORIGINAL_FILE=source,
               QT_QPA_PLATFORM='offscreen', QT_QUICK_BACKEND='software', QML_IMPORT_PATH='/app/qml',
               QT_PLUGIN_PATH='/app/plugins', LD_PRELOAD='/app/lib/driver.so')
    child = stack.enter_context(process(['setpriv', '--ambient-caps=-all', '--inh-caps=-all', 'flatpak', 'run', '--user',
                                         *[f'--env={k}={v}' for k, v in env.items()], app]))
    loop = GLib.MainLoop()

    def poll():
        if child.poll() is None:
            return True
        loop.quit()
        return False

    GLib.timeout_add(60, poll)
    GLib.timeout_add_seconds(25, loop.quit)
    loop.run()
    if child.poll() != 0 or len(calls) != 2 or len(set(calls)) != 2 or opens != [app]:
        raise RuntimeError(f'Flatpak status {child.poll()}, requests {calls}, openers {opens}')
