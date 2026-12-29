"""Contract tests with synthetic data. Never use these as application evidence."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "qa/keyboard"))
import km
import command_effects
import keymap
import required
from hicsatspi.keys import EXPECTED


def trace(sequence):
    events = []
    for token in sequence.split():
        if token == "wheel":
            events += ["wheel 0 800"]
            continue
        if token == "drag":
            events.insert(-1, "move 90 60")
            continue
        keys = [("button " + code[1:]) if code.startswith("b") else "key " + code
                for code in token.split("+")]
        events.extend(k + " 1" for k in keys)
        events.extend(k + " 0" for k in reversed(keys))
    return events


STATES = {
    **EXPECTED,
    "K-09": dict(**EXPECTED["K-09"], focused=["file117.txt"]),
    "K-10": dict(**EXPECTED["K-10"], focused=[["folder"], ["dir0"], ["folder"]]),
    "K-01": dict(role="table", name="Contents of folder home", focused=True),
    "K-08": dict(**EXPECTED["K-08"], phases=["Copying…"]),
    "K-11": dict(destination="Recent", returned=True),
    "K-12": dict(folder="folder", returned=True, listing="Quick view: folder", label="inside.txt", contents=["inside.txt"]),
    "M-01": dict(name="Contents of folder folder", child="inside.txt"),
    "M-02": dict(selected=[1, 3]),
    "M-03": dict(selected=[2, 3, 4, 5]),
    "M-04": dict(orders=[["file119.txt", "Sort: name, descending"], ["file000.txt", "Sort: name, ascending"]]),
    "M-05": dict(announcements=["Paste: 0 of 1", "Moved: 1 · Skipped: 0 · Errors: 0 · Warnings: 0 · Pending: 0", "Changes undone."], restored=True),
    "M-06": dict(device="wl_data_device#24", drop=True, received="AT-SPI file"),
    "M-07": dict(location="file:///home/folder/inside.txt", closed=True, returned=True),
    "M-08": dict(original=True, closed=True, returned=True),
    "M-09": dict(before=700, after=900, count=121, name_before=180, name_after=380),
    "M-10": dict(rows=10000, bands=100, last="09999.png", rendered=True),
    "M-11": dict(name="Contents of folder home", rows=121),
    "M-12": dict(count=3, active=2),
    "M-13": dict(before=96, after=128),
    "M-14": dict(selections=[[0, 2], [0]], counter="Selected: 1 of 121"),
    "M-15": dict(available=1000, width=600, persisted=60),
}


class Results(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.directory = Path(tmp.name) / "results"
        self.directory.mkdir()
        self.app = Path(tmp.name) / "hics-fm-app"
        self.app.write_bytes(b"fixture")
        self.app.chmod(0o700)
        digest = hashlib.sha256(b"fixture").hexdigest()
        windows = {}
        for pid, suite in enumerate(["keys", "controls", "grid"], 110):
            windows[suite] = dict(pid=pid, bus=":1.9", frame="/org/a11y/atspi/accessible/42")
            (self.app.parent / (suite + ".launch.json")).write_text(json.dumps(dict(
                launched_pid=pid, suite=suite, run_id="run1", app_sha256=digest, window=windows[suite])))
        for case, state in STATES.items():
            events = trace(km.GESTURES[case])
            self.path(case).write_text(json.dumps(dict(
                case=case, run_id="run1", app_sha256=hashlib.sha256(b"fixture").hexdigest(),
                backend="AT-SPI2", window=windows[km.suite_for(case)], fixture="virtual-rows", events=events, observed=state)))

    def path(self, case):
        return self.directory / f"{case}.json"

    def validate(self):
        km.validate(self.directory, "run1", self.app)

    def reject(self, case, /, **changes):
        path = self.path(case)
        original = path.read_text()
        path.write_text(json.dumps({**json.loads(original), **changes}))
        with self.assertRaisesRegex(ValueError, case):
            self.validate()
        path.write_text(original)

    def test_combined_gate(self):
        run = self.app.parent
        self.directory = self.directory.rename(run / "km")
        steps = {}
        for suite in ("keyboard-routes", "keyboard-extended"):
            lines = []
            for name, path, marker in keymap.ROUTES.values():
                if name.startswith("surfaces/") != (suite == "keyboard-routes"):
                    continue
                file = run / suite / path
                file.parent.mkdir(parents=True, exist_ok=True)
                if marker is None:
                    (file.parent.parent / "original").write_text("example")
                    file.write_text("example")
                else:
                    if name == "surfaces/12":
                        marker = "".join(f"PASS properties Tab {i} moved inside dialog\n"
                                         for i in range(1, 4)) + marker
                    existing = file.read_text().splitlines() if file.exists() else []
                    if marker.splitlines()[-1] not in existing:
                        file.write_text("\n".join([*existing, marker]) + "\n")
                    lines.append(marker)
            if suite == "keyboard-extended":
                (run / suite / "hard-link").mkdir()
                (run / suite / "hard-link/create-link.log").write_text(
                    "PASS keyboard copyTo hard link and inode\n")
                for mode in ("return", "swap", "cancel"):
                    (run / suite / "danger-confirm" / (mode + ".log")).write_text(
                        f"PASS danger-confirm {mode}\n")
                preview = run / suite
                evidence = []
                for folder, phases, effect in (
                    ("side-preview", ("reference", "keyboard"), "Ctrl+Alt+O Home Down Home focus pixels Vim zi"),
                    ("preview-context", ("region", "tree", "address", "rename"), "Ctrl+4 region Escape tree address rename"),
                ):
                    summary = preview / f"{folder}.log"
                    markers = []
                    for size in ("1100x760", "640x480"):
                        markers.append(f"PASS side-preview {size} {effect}")
                        for phase in phases:
                            probe = preview / folder / size / phase / "probe.log"
                            probe.parent.mkdir(parents=True, exist_ok=True)
                            expected = f"side-preview verified {size} {phase}\n"
                            if probe.exists():
                                self.assertEqual(probe.read_text(), expected)
                            else:
                                probe.write_text(expected)
                            evidence.append(probe)
                    summary.write_text("\n".join(markers) + "\n")
                    evidence.append(summary)
                    lines.extend(markers)
                columns = run / suite / "history-columns/preview.log"
                columns.parent.mkdir()
                columns.write_text("PASS history columns cancel seek forward back focus\n")
                lines.extend((command_effects.MARKER, keymap.qt_marker(keymap.manifest())))
            log = run / ("script_" + suite + ".log")
            log.write_text("\n".join(lines))
            steps["script:" + suite] = dict(status="PASS", exit=0,
                                             log=hashlib.sha256(log.read_bytes()).hexdigest())
        diag = run / "diagnostic.json"
        data = dict(binary=hashlib.sha256(self.app.read_bytes()).hexdigest(), steps=steps)
        diag.write_text(json.dumps(data))
        required.check(run, "run1", self.app)
        for path in evidence:
            saved = path.read_text()
            for mutation in ("", saved * 2, saved.replace("640x480", "1100x760")
                             if "640x480" in saved else saved.replace("1100x760", "640x480"),
                             saved.replace("side-preview", "preview"), saved + "FAIL stale\n"):
                with self.subTest(path=path, mutation=mutation):
                    path.write_text(mutation)
                    with self.assertRaises(ValueError):
                        required.check(run, "run1", self.app)
            path.write_text(saved)
        for folder, left, right in (("side-preview", "reference", "keyboard"),
                                    ("preview-context", "region", "tree"),
                                    ("preview-context", "address", "rename")):
            root = preview / folder / "640x480"
            target = root / left / "probe.log"
            saved = target.read_text()
            target.write_text((root / right / "probe.log").read_text())
            with self.assertRaises(ValueError):
                required.check(run, "run1", self.app)
            target.write_text(saved)
        log = run / "script_keyboard-extended.log"
        original = log.read_text()
        marker = command_effects.MARKER
        for replacement in ("", marker + "\n" + marker, marker):
            log.write_text(original.replace(marker, replacement))
            steps["script:keyboard-extended"]["log"] = hashlib.sha256(log.read_bytes()).hexdigest()
            diag.write_text(json.dumps(data))
            if replacement == marker:
                required.check(run, "run1", self.app)
            else:
                with self.assertRaisesRegex(ValueError, "command effect"):
                    required.check(run, "run1", self.app)
        history = run / "keyboard-extended/history/preview.log"
        for path in (history, columns):
            saved = path.read_text()
            for bad in (saved * 2, saved.replace("cancel seek", "cancel only")):
                path.write_text(bad)
                with self.assertRaises(ValueError):
                    required.check(run, "run1", self.app)
            path.write_text(saved)
        saved = history.read_text()
        old = saved.replace("cancel Go forward back", "navigation")
        self.assertNotEqual(old, saved)
        history.write_text(old)
        with self.assertRaisesRegex(ValueError, "87: expected one"):
            required.check(run, "run1", self.app)
        history.write_text(saved)
        surface = run / "keyboard-routes/surfaces/12.log"
        complete = surface.read_text()
        surface.write_text(complete.replace("Tab 2", "Tab 3"))
        with self.assertRaisesRegex(ValueError, "Tab movement"):
            required.check(run, "run1", self.app)
        surface.write_text(complete)
        for case in ("K-01", "M-15"):
            path = self.path(case)
            saved = path.read_bytes()
            path.unlink()
            with self.assertRaisesRegex(ValueError, case):
                required.check(run, "run1", self.app)
            path.write_bytes(saved)
        log.write_text("PASS")
        with self.assertRaisesRegex(ValueError, "changed"):
            required.check(run, "run1", self.app)
        steps["script:keyboard-extended"]["log"] = hashlib.sha256(log.read_bytes()).hexdigest()
        diag.write_text(json.dumps(data))
        with self.assertRaisesRegex(ValueError, "Qt key map"):
            required.check(run, "run1", self.app)

    def test_cli_and_exact_ids(self):
        spec = (ROOT / "docs/spec/22-testing-qa.md").read_text()
        spec = spec.split("### 9.2.", 1)[1].split("### 9.3.", 1)[0]
        rows = [line.split("|")[1].strip() for line in spec.splitlines()
                if line.startswith(("| K-", "| M-"))]
        self.assertCountEqual(rows, km.GESTURES)
        self.assertEqual(len(rows), 30)
        args = [sys.executable, "-B", km.__file__, self.directory, "--run-id", "run1", "--app", self.app]
        self.assertEqual(subprocess.run(args, capture_output=True).returncode, 0)
        self.path("K-01").unlink()
        result = subprocess.run(args, capture_output=True)
        self.assertEqual(result.returncode, 1)
        self.assertIn(b"K-01", result.stderr)
        self.assertNotIn(b"PASS", result.stdout)

    def test_every_case_is_required(self):
        for case in km.GESTURES:
            with self.subTest(case=case):
                path = self.path(case)
                original = path.read_bytes()
                path.unlink()
                with self.assertRaisesRegex(ValueError, case):
                    self.validate()
                path.write_bytes(original)
                self.reject(case, observed={})
                self.reject(case, events=["key 42 1"])
                self.reject(case, status="SKIP")

    def test_relabel_and_duplicates(self):
        path = self.path("M-01")
        original = path.read_text()
        self.path("M-16").write_text(original)
        with self.assertRaisesRegex(ValueError, "M-16"):
            self.validate()
        self.path("M-16").unlink()
        path.write_text(self.path("K-02").read_text())
        with self.assertRaisesRegex(ValueError, "M-01"):
            self.validate()
        path.write_text('{"case":"FAIL",' + original[1:])
        with self.assertRaisesRegex(ValueError, "duplicate"):
            self.validate()
        path.write_text(original.replace('"observed": {', '"observed": {"child":false,'))
        with self.assertRaisesRegex(ValueError, "duplicate"):
            self.validate()

    def test_binding_and_links(self):
        for changes in (dict(run_id="run2"), dict(backend="QTest"), dict(status="FAIL"),
                        dict(skipped=True), dict(case="M-01"), dict(events=["click:fifth"])):
            self.reject("K-02", **changes)
        path = self.path("K-02")
        source = path.rename(self.directory.parent / "other.json")
        for link in (path.symlink_to, path.hardlink_to):
            link(source)
            with self.assertRaisesRegex(ValueError, "regular file"):
                self.validate()
            path.unlink()
        source.rename(path)
        self.app.write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "app_sha256"):
            self.validate()

    def test_wrong_window_or_process(self):
        for case in ("K-01", "K-10", "M-10"):
            original = json.loads(self.path(case).read_text())["window"]
            for change in (dict(pid=original["pid"] + 1), dict(pid=True), dict(bus=":1.10"),
                           dict(frame="/org/a11y/atspi/accessible/43"), dict(frame="/")):
                self.reject(case, window={**original, **change})
        path = self.app.parent / "keys.launch.json"
        launch = json.loads(path.read_text())
        launch["launched_pid"] += 1
        path.write_text(json.dumps(launch))
        with self.assertRaisesRegex(ValueError, "PID"):
            self.validate()

    def test_recorder_refuses_foreign_frame_before_writing(self):
        import gi
        gi.require_version("Atspi", "2.0")
        from gi.repository import Atspi
        from types import SimpleNamespace
        from hicsatspi.live import Recorder
        run = self.app.parent / "private"
        directory = run / "km"
        directory.mkdir(parents=True)
        recorder = Recorder(directory, self.app)
        process = SimpleNamespace(pid=901, poll=lambda: None)
        frame = SimpleNamespace(get_role=lambda: Atspi.Role.FRAME, get_process_id=lambda: 902,
                                path="/org/a11y/atspi/accessible/99", app=SimpleNamespace(bus_name=":1.6"))
        with self.assertRaisesRegex(ValueError, "PID"):
            recorder.bind(process, frame, "controls")
        self.assertFalse((run / "controls.launch.json").exists())
        frame.get_process_id = lambda: process.pid
        recorder.bind(process, frame, "controls")
        frame.path = "/org/a11y/atspi/accessible/100"
        with self.assertRaisesRegex(RuntimeError, "changed"):
            recorder("K-01", STATES["K-01"])
        process.poll = lambda: 0
        with self.assertRaisesRegex(RuntimeError, "gone"):
            recorder("K-01", STATES["K-01"])
        self.assertEqual(list(directory.iterdir()), [])

    def test_focus_after_escape_and_tab(self):
        for case in ("K-11", "K-12", "M-07", "M-08"):
            self.reject(case, observed={**STATES[case], "returned": False})
        for case, focused in (("K-09", []), ("K-09", ["folder", "file117.txt"]),
                              ("K-10", [["folder"], ["folder"], ["folder"]]),
                              ("K-10", [["folder"], ["dir0"], []])):
            self.reject(case, observed={**STATES[case], "focused": focused})

    def test_preview_requires_exact_escape_and_scoped_list(self):
        for sequence in ("57", "57 28 1", "57 1 57"):
            self.reject("K-12", events=trace(sequence))
        for field, value in (("listing", "Quick view: another"), ("label", "else.txt")):
            self.reject("K-12", observed={**STATES["K-12"], field: value})
        self.reject("K-06", events=trace(km.GESTURES["K-06"] + " 1"))
        for i in range(3):
            missing = STATES["K-06"]["intact"].copy()
            missing.pop(i)
            self.reject("K-06", observed={**STATES["K-06"], "intact": missing})

    def test_preview_item_must_be_selected_inside_named_list(self):
        import gi
        gi.require_version("Atspi", "2.0")
        from gi.repository import Atspi
        from types import SimpleNamespace
        sys.path.insert(0, str(ROOT / "scripts"))
        self.addCleanup(sys.path.pop, 0)
        from virtual_keys import folder_preview

        frame = object()
        listing = object()
        selected = set()
        item = SimpleNamespace(get_state_set=lambda: SimpleNamespace(contains=selected.__contains__))
        tree = {(frame, Atspi.Role.LIST, "Quick view: \u2068folder\u2069"): listing,
                (frame, Atspi.Role.LIST_ITEM, "inside.txt"): item}

        def find(parent, role, name):
            return tree.get((parent, role, name))

        selected.add(Atspi.StateType.SELECTED)
        self.assertIsNone(folder_preview(frame, find))
        tree[listing, Atspi.Role.LIST_ITEM, "inside.txt"] = item
        self.assertEqual(folder_preview(frame, find), (listing, item))
        selected.clear()
        self.assertIsNone(folder_preview(frame, find))

    def test_preconfirmation_rejects_changed_files_and_early_trash(self):
        import gi
        gi.require_version("Atspi", "2.0")
        sys.path.insert(0, str(ROOT / "scripts"))
        self.addCleanup(sys.path.pop, 0)
        from virtual_keys import intact_before_trash

        source = self.app.parent / "source"
        trash = self.app.parent / "Trash"
        source.mkdir()
        (trash / "info").mkdir(parents=True)
        files = {"first": b"one", "second": b"two"}
        for name, payload in files.items():
            (source / name).write_bytes(payload)
        identities = {p.name: p.stat().st_ino for p in source.iterdir()}

        def intact():
            return intact_before_trash(source, trash, files, identities)

        self.assertTrue(intact())
        receipt = trash / "info/first.trashinfo"
        receipt.touch()
        self.assertFalse(intact())
        receipt.unlink()
        (source / "first").write_bytes(b"bad")
        self.assertFalse(intact())
        (source / "first").rename(self.app.parent / "old")
        self.assertFalse(intact())
        (source / "first").write_bytes(b"one")
        self.assertFalse(intact())

    def test_incomplete_or_wrong_state(self):
        for case, changes in (
            ("K-01", dict(focused=1)), ("K-08", dict(phases=["Copy finished"])),
            ("K-08", dict(publication="Copied 1 item to the clipboard")),
            ("K-09", dict(restored=[])), ("K-02", dict(ordinal=6)),
            ("K-06", dict(confirmed=False)), ("K-12", dict(contents=[])), ("M-06", dict(device="X11")),
            ("M-09", dict(after=90)), ("M-10", dict(rows=9999)),
            ("M-13", dict(after=119)), ("M-15", dict(persisted=False)),
            ("M-15", dict(width=500)),
        ):
            state = json.loads(self.path(case).read_text())["observed"]
            self.reject(case, observed={**state, **changes})


if __name__ == "__main__":
    unittest.main()
