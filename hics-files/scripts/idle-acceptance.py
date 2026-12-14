"""Check UPower pause, automatic re-enable and deletion using an isolated bus."""
import os
from pathlib import Path
import subprocess
import tempfile
import threading
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib


class Power(dbus.service.Object):
    battery = True
    samples = 0

    @dbus.service.method('org.freedesktop.DBus.Properties', in_signature='ss', out_signature='v')
    def Get(self, interface, key):
        assert (interface, key) == ('org.freedesktop.UPower', 'OnBattery')
        self.samples += 1
        if self.samples == 1:
            return dbus.Boolean(True)
        return dbus.Boolean(False)


def check(root, env):
    bus = dbus.bus.BusConnection(env['DBUS_SYSTEM_BUS_ADDRESS'])
    name = dbus.service.BusName('org.freedesktop.UPower', bus=bus)
    power = Power(name, '/org/freedesktop/UPower')
    loop = GLib.MainLoop()
    thread = threading.Thread(target=loop.run)
    thread.start()
    config = root / 'config/hics-fm/config.toml'
    config.parent.mkdir(parents=True)
    meta = root / 'cache/hics-fm/index/catalog-v3/meta.json'
    app = Path(env['CARGO_TARGET_DIR']) / 'debug/examples/idle_acceptance'
    try:
        with subprocess.Popen([app], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
            import select

            def committed():
                assert select.select([proc.stdout], [], [], 14)[0], 'commit deadline'
                assert proc.stdout.readline().strip() == b'committed'

            try:
                committed()
                assert power.samples >= 2 and meta.exists()
                config.write_text('version=1\n[search.index]\nenabled=false\n')
                committed()
                assert not meta.exists()
                config.write_text('version=1\n[search.index]\nenabled=true\n')
                committed()
                assert meta.exists()
                proc.stdin.write(b'stop\n')
                proc.stdin.flush()
                assert proc.wait(timeout=3) == 0
                print('PASS: UPower pause, startup scan, disable, purge, resume and shutdown')
            finally:
                if proc.poll() is None:
                    proc.kill()
    finally:
        loop.quit()
        thread.join()


DBusGMainLoop(set_as_default=True)
with tempfile.TemporaryDirectory(dir='/var/tmp/dpfm') as folder:
    root = Path(folder)
    (root / 'home').mkdir()
    (root / 'home/.idle-fixture').touch()
    (root / 'home/item').touch()
    address = 'unix:path=' + str(root / 'bus')
    env = dict(os.environ, HOME=str(root / 'home'), XDG_CACHE_HOME=str(root / 'cache'),
               XDG_CONFIG_HOME=str(root / 'config'), DBUS_SYSTEM_BUS_ADDRESS=address)
    config = root / 'bus.conf'
    config.write_text(f"""<busconfig><type>session</type><listen>{address}</listen>
        <policy context="default"><allow user="*"/><allow own="*"/>
        <allow send_destination="*"/><allow receive_sender="*"/></policy></busconfig>""")
    with subprocess.Popen(['dbus-daemon', '--nofork', '--config-file=' + str(config),
                           '--print-address=1'], stdout=subprocess.PIPE, env=env) as daemon:
        try:
            assert daemon.stdout.readline().startswith(address.encode())
            check(root, env)
        finally:
            daemon.terminate()
