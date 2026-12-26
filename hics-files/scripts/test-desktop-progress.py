#!/usr/bin/env python3
"""Exercise real GUI background transfers on a private, activation-free D-Bus."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

import dbus.mainloop.glib
import dbus.service
from gi.repository import GLib
from fixture_checks import fixture_check, expect_equal

SERVICE = "org.freedesktop.Notifications"


class Recorder(dbus.service.Object):
    def __init__(self, bus, handoff=None):
        self.handoff = handoff
        self.successor = None
        self.completions = 0
        self.name = dbus.service.BusName(SERVICE, bus, do_not_queue=True)
        super().__init__(self.name, "/org/freedesktop/Notifications")
        self.sent, self.closed, self.launcher = [], [], []

    @dbus.service.method(SERVICE, in_signature="susssasa{sv}i", out_signature="u")
    def Notify(self, app, previous, icon, title, body, actions, hints, expiry):
        if actions:
            self.completions += 1
            expect_equal(previous, 0, case="completion uses a separate notification")
            expect_equal(title, "Копирование завершено", case="completion label")
            expect_equal(body, "", case="completion has no path")
            expect_equal(list(actions)[::2], ["undo","open"], case="completion actions")
            return 732
        self.sent.append((time.monotonic(), int(previous), str(title), str(body), hints))
        if self.handoff and not self.successor:
            # Release before sending the reply. Keep the old peer alive and
            # deliberately reuse the numeric ID on the replacement service.
            self.connection.release_name(SERVICE)
            self.successor = Recorder(dbus.bus.BusConnection(self.handoff))
        return 731

    @dbus.service.method(SERVICE, in_signature="u", out_signature="")
    def CloseNotification(self, identifier):
        self.closed.append(int(identifier))

    def signal(self, application, hints):
        self.launcher.append((str(application), bool(hints["progress-visible"]), float(hints["progress"])))


def run(directory, handoff):
    socket = directory / "bus"
    config = directory / "bus.conf"
    config.write_text(f"""<busconfig><type>session</type><listen>unix:path={socket}</listen>
        <auth>EXTERNAL</auth><policy context="default"><allow send_destination="*"/>
        <allow receive_sender="*"/><allow own="*"/></policy></busconfig>""")
    daemon = subprocess.Popen(["dbus-daemon", "--nofork", "--print-address", "--config-file", config],
                              stdout=subprocess.PIPE, text=True)
    try:
        address = daemon.stdout.readline().strip()
        fixture_check(address.startswith("unix:path=" + str(socket)))
        dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
        bus = dbus.bus.BusConnection(address)
        recorder = Recorder(bus, address if handoff else None)
        bus.add_signal_receiver(recorder.signal, signal_name="Update",
                                dbus_interface="com.canonical.Unity.LauncherEntry")
        env = dict(os.environ, HICS_FM_PROGRESS_TEST_BUS=str(socket), HICS_FM_UI_LANGUAGE="ru",
                   HICS_FM_SMOKE_COPY_JOB="1", HICS_FM_SMOKE_COPY_BACKGROUND="1",
                   HICS_FM_SMOKE_COPY_LONG="1", HICS_FM_LONG_COPY_FILES="1024")
        child = subprocess.Popen([sys.executable, "-B", Path(__file__).with_name("gui-smoke.py"),
                                  "--binary", sys.argv[1], "--output", directory/"window.png"], env=env)
        loop = GLib.MainLoop()

        def completed():
            if child.poll() is None:
                return True
            loop.quit()
            return False

        GLib.timeout_add(50, completed)
        loop.run()
        expect_equal(child.returncode, 0, case="GUI, source, target and journal")
        active = recorder
        if handoff:
            fixture_check(recorder.successor is not None)
            active = recorder.successor
            expect_equal(len(recorder.sent), 1, case="no further calls to old daemon")
            expect_equal(recorder.closed, [731], case="retire delayed reply at old daemon")
            expect_equal(recorder.completions, 0, case="no stale completion")
            fixture_check(len(active.sent), ">=", 2)
        events = recorder.sent + (active.sent if handoff else [])
        fixture_check(len(events), ">=", 2)
        for i, (stamp, previous, title, body, hints) in enumerate(events):
            expect_equal(previous, 0 if i == 0 or (handoff and i == 1) else 731, case="replace the same notification")
            expect_equal(title, "Файловые операции", case="localized label")
            fixture_check(0 <= hints["progress"] < 100 and hints["resident"])
            expect_equal(body, f"{hints['progress']}%", case="no file names in body")
            expect_equal(hints["progress"], hints["value"], case="compatible value")
            expect_equal(str(hints["desktop-entry"]), "org.hics.Files", case="desktop identity")
            fixture_check(bool(hints["suppress-sound"]))
            if i:
                fixture_check(stamp-events[i-1][0], ">=", 0.5)
        fixture_check(max(row[4]["progress"] for row in events), ">", 0)
        expect_equal([n for n in active.closed if n != 732], [731], case="retire progress on completion")
        fixture_check(len(recorder.launcher), ">=", 3)
        for app, visible, fraction in recorder.launcher[:-1]:
            expect_equal(app, "application://org.hics.Files.desktop", case="dock identity")
            fixture_check(visible and 0 <= fraction < 1)
        expect_equal(recorder.launcher[-1][1:], (False, 0.0), case="clear dock")
        # The long fixture includes a real conflict. It must not advertise full success.
        expect_equal(active.completions, 0, case="no success actions after partial copy")
        print("PASS desktop progress", "handoff" if handoff else "stable")
        print("PASS",len(events),"updates, minimum interval",
              round(min(b[0]-a[0] for a,b in zip(events,events[1:])),3),"seconds")
    finally:
        daemon.terminate()
        daemon.wait(timeout=5)


if __name__ == "__main__":
    subprocess.run(["bash", "qa/desktop-progress/late.sh"], check=True)
    for handoff in (False, True):
        with tempfile.TemporaryDirectory(prefix="fm-progress-") as temp:
            run(Path(temp), handoff)
