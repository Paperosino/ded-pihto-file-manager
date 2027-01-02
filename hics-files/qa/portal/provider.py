"""Private host services with a real provider, a real requester and no scripted D-Bus replies."""
import contextlib
import os
from pathlib import Path
import subprocess
import sys

import dbus
from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from view_profile import prepare_config

base = Path.cwd()
if (os.environ.get('HOME') != str(base / 'home')
        or not Path(os.environ['XDG_RUNTIME_DIR']).samefile(base / 'run')):
    raise RuntimeError('use provider.sh with a private runtime')
binary, output = sys.argv[1:]
prepare_config(base / 'config')
source = base / 'home/request #1.txt'
source.write_bytes(b'file proof')
for name in ['photo.png', 'photo.jpg', 'denied.png']:
    Image.new("RGB", (4, 3), "blue").save(base / "home" / name)
(base / 'home/other.txt').write_bytes(b'another proof')
folder = base / 'home/Shared'
folder.mkdir()
extra = base / "home/Second"
extra.mkdir()
for root in (base / "home", folder):
    (root / "z #1.txt").write_bytes(b"existing")
(extra / "child.txt").write_bytes(b"another proof")
(folder / 'child.txt').write_bytes(b'directory proof')

@contextlib.contextmanager
def process(cmd, env=None):
    child = subprocess.Popen(cmd, env=env)
    try:
        yield child
    finally:
        if child.poll() is None:
            child.terminate()
            try:
                child.wait(timeout=3)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait()

service = 'org.freedesktop.impl.portal.desktop.hicsfiles'
provider_env = dict(os.environ, LD_PRELOAD=str(base / 'driver.so'), HICS_FM_PORTAL_PROVIDER='1',
                    QT_QPA_PLATFORM='offscreen', QT_QUICK_BACKEND='software', PROVIDER_OUT=output)
with contextlib.ExitStack() as stack:
    for program, name in [('/usr/lib/xdg-permission-store', 'org.freedesktop.impl.portal.PermissionStore'),
                          ('/usr/lib/xdg-document-portal', 'org.freedesktop.portal.Documents'),
                          (binary, service),
                          ('/usr/lib/xdg-desktop-portal', 'org.freedesktop.portal.Desktop')]:
        proc = stack.enter_context(process([program], provider_env if name == service else None))
        subprocess.run(['gdbus', 'wait', '--session', '-t', '12', name], check=True, timeout=14)
        if proc.poll() is not None:
            raise RuntimeError(f'{name} failed to start')
    bus = dbus.SessionBus()
    provider = bus.get_object(service, '/org/freedesktop/portal/desktop', introspect=False)
    direct = provider.get_dbus_method('OpenFile', 'org.freedesktop.impl.portal.FileChooser')
    try:
        status, _ = direct(dbus.ObjectPath('/org/freedesktop/portal/desktop/request/1_1/forged'),
                           'org.example.PortalClient', '', 'Forged', dbus.Dictionary({}, signature='sv'),
                           timeout=3)
        if status != 2:
            raise RuntimeError('unauthorized caller accepted')
    except dbus.DBusException as error:
        if error.get_dbus_name() != 'org.freedesktop.DBus.Error.AccessDenied':
            raise
    print('PASS provider rejects direct sender', flush=True)
    subprocess.run(['setpriv', '--ambient-caps=-all', '--inh-caps=-all', 'flatpak', 'run', '--user',
                    'org.example.PortalClient', str(source), str(folder)], check=True, timeout=45)
    saved = [p for p in (base / 'home/response.txt', folder / 'response.txt') if p.is_file()]
    if len(saved) != 1 or saved[0].read_bytes() != b'sandbox proof':
        raise RuntimeError('SaveFile did not grant the selected host file')
    for leaf, expected in [("z #1.txt", b"first"), ("a.txt", b"second")]:
        if (saved[0].parent / leaf).read_bytes() != expected:
            raise RuntimeError("batch order or bytes")
