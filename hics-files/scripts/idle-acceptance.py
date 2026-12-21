"""Check UPower pause, explicit selection and deletion using an isolated bus."""
from fixture_checks import fixture_check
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
        fixture_check((interface, key), '==', ('org.freedesktop.UPower', 'OnBattery'))
        self.samples += 1
        return dbus.Boolean(self.battery)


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
        def select_home():
            subprocess.run([app, 'select'], env=env, check=True, timeout=15)
            fixture_check(meta.is_file(), invariant="explicit selection builds catalog")

        select_home()
        (root / "home/new-on-battery").touch()
        initial_meta = meta.stat().st_ino
        with subprocess.Popen([app], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
            import select

            def committed():
                fixture_check(select.select([proc.stdout], [], [], 14)[0], invariant='commit deadline')
                fixture_check(proc.stdout.readline().strip(), '==', b'committed')

            try:
                fixture_check(not select.select([proc.stdout], [], [], 6)[0], invariant="paused on battery")
                fixture_check(power.samples >= 2 and meta.stat().st_ino == initial_meta)
                power.battery = False
                committed()
                fixture_check(meta.stat().st_ino != initial_meta, invariant="refresh after AC")
                # A background pass processes at most 200 files/s. A 1100-file
                # refresh therefore spans the 5 s checkpoint deadline.
                import json, time
                initial = meta.stat().st_ino
                start = time.monotonic()
                for i in range(1100):
                    (root/'home'/f'burst-{i}').touch()
                seen = initial
                intervals = []
                while time.monotonic()-start < 20:
                    if select.select([proc.stdout], [], [], 0.02)[0]:
                        fixture_check(proc.stdout.readline().strip(), '==', b'committed')
                        break
                    if not meta.exists() or meta.stat().st_ino == seen:
                        continue
                    seen = meta.stat().st_ino
                    payload = json.loads(meta.read_bytes()).get("payload")
                    if payload and json.loads(payload)['version'] == 0:
                        intervals.append(time.monotonic()-start)
                else:
                    raise AssertionError("no final refresh commit")
                total=time.monotonic()-start
                ages=[b-a for a,b in zip([0]+intervals,intervals+[total])]
                assert intervals and max(ages)<5, ages
                print("PASS incremental checkpoint intervals",ages)
                fixture_check(json.loads(json.loads(meta.read_bytes())['payload'])['version'], '>', 0)
                config.write_text('version=1\n[search.index]\nenabled=false\n')
                committed()
                fixture_check(not meta.exists())
                config.write_text('version=1\n[search.index]\nenabled=true\n')
                fixture_check(not select.select([proc.stdout], [], [], 3)[0], invariant="no automatic HOME after purge")
                fixture_check(not meta.exists())
                select_home()
                committed()
                fixture_check(meta.exists())
                proc.stdin.write(b'stop\n')
                proc.stdin.flush()
                fixture_check(proc.wait(timeout=3), '==', 0)
                print('PASS: UPower pause, explicit selection, disable, purge, resume and shutdown')
            finally:
                if proc.poll() is None:
                    proc.kill()
    finally:
        loop.quit()
        thread.join()


DBusGMainLoop(set_as_default=True)
with tempfile.TemporaryDirectory(dir=os.environ['TMPDIR']) as folder:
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
            fixture_check(daemon.stdout.readline().startswith(address.encode()))
            check(root, env)
        finally:
            daemon.terminate()
