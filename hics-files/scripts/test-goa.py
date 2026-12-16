"""Exercise expiry scheduling against an isolated GOA account without tokens."""
from fixture_checks import fixture_check
import os
import subprocess
import tempfile
import time
from pathlib import Path

import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib


class Account(dbus.service.Object):
    def __init__(self, bus):
        super().__init__(bus, "/org/gnome/OnlineAccounts/Accounts/private_fixture")
        self.calls = []

    @dbus.service.method("org.gnome.OnlineAccounts.Account", in_signature="", out_signature="i")
    def EnsureCredentials(self):
        self.calls.append(time.monotonic())
        return 61 if len(self.calls) == 1 else 0


def check(root):
    address = "unix:path=" + str(root / "bus")
    env = dict(os.environ, DBUS_SESSION_BUS_ADDRESS=address, HICS_GOA_FIXTURE=str(root))
    config = root / "private.conf"
    config.write_text(f"""<busconfig><type>session</type><listen>{address}</listen>
      <policy context="default"><allow user="*"/><allow own="*"/>
      <allow send_destination="*"/><allow receive_sender="*"/></policy></busconfig>""")
    DBusGMainLoop(set_as_default=True)
    with subprocess.Popen(["dbus-daemon", "--nofork", "--config-file=" + str(config),
                           "--print-address=1"], stdout=subprocess.PIPE, env=env) as daemon:
        try:
            fixture_check(daemon.stdout.readline().startswith(address.encode()))
            bus = dbus.bus.BusConnection(address)
            service = dbus.service.BusName("org.gnome.OnlineAccounts", bus=bus)
            account = Account(service)
            loop = GLib.MainLoop()
            command = ["cargo", "test", "--locked", "--offline", "-p", "hics-fm-storage",
                       "--lib", "--features", "network-acceptance", "shared_expiry_on_private_bus"]
            with subprocess.Popen(command, env=env) as job:
                def poll():
                    if job.poll() is not None:
                        loop.quit()
                        return False
                    return True

                GLib.timeout_add(50, poll)
                loop.run()
            fixture_check(job.returncode, '==', 0)
            start, refresh = account.calls
            assert 0.9 < refresh - start < 2.0, account.calls
            print(f"PASS: two tabs, one GOA recheck after {refresh-start:.3f}s for 61s validity")
        finally:
            daemon.terminate()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(dir="/var/tmp/dpfm") as folder:
        check(Path(folder))
