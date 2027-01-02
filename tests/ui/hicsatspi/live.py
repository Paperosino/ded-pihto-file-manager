"""Write observations immediately, preserving failed steps and input order."""
import hashlib
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "qa/keyboard"))
from km import IDS
from .identity import check_window, suite_for


class Recorder:
    def __init__(self, directory, binary):
        self.directory = directory
        self.events = []
        with binary.open("rb") as stream:
            self.digest = hashlib.file_digest(stream, "sha256").hexdigest()

    def bind(self, process, frame, suite):
        self.process = process
        self.frame = frame
        self.suite = suite
        self.identity = self.current_window()
        launch = dict(suite=suite, run_id=self.directory.parent.name, app_sha256=self.digest,
                      launched_pid=process.pid, window=self.identity)
        with (self.directory.parent / (suite + ".launch.json")).open("x") as stream:
            json.dump(launch, stream, indent=2)
            stream.write("\n")

    def current_window(self):
        from gi.repository import Atspi
        if self.process.poll() is not None or self.frame.get_role() != Atspi.Role.FRAME:
            raise RuntimeError("application or frame gone")
        identity = dict(pid=self.frame.get_process_id(), bus=self.frame.app.bus_name,
                        frame=self.frame.path)
        check_window(identity, self.process.pid)
        return identity

    def begin(self):
        self.events = []

    def trace(self, device):
        def send(command):
            device(command)
            self.events.append(command)
        return send

    def __call__(self, case, observed):
        if case not in IDS:
            raise ValueError(case)
        window = self.current_window()
        if suite_for(case) != self.suite or self.identity != window:
            raise RuntimeError("AT-SPI target changed")
        data = dict(window=window, case=case, run_id=self.directory.parent.name,
                    app_sha256=self.digest, backend="AT-SPI2", fixture="virtual-rows",
                    events=self.events, observed=observed)
        with (self.directory / (case + ".json")).open("x") as stream:
            json.dump(data, stream, ensure_ascii=False, indent=2)
            stream.write("\n")
        print("OBSERVED", case, observed, flush=True)
        self.events = []
