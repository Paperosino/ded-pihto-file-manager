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
import keymap
import required


class Results(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.directory = Path(tmp.name) / "results"
        self.directory.mkdir()
        self.app = Path(tmp.name) / "hics-fm-app"
        self.app.write_bytes(b"fixture")
        self.app.chmod(0o700)
        for case, (events, state) in km.CASES.items():
            state = dict(state)
            if case in km.WIDTHS:
                state.update(width_before=90, width_after=120)
            if case == "M-13":
                state["content_width"] = 120
            if case == "M-15":
                state["width_reopened"] = 120
            self.path(case).write_text(json.dumps(dict(
                case=case, run_id="run1", app_sha256=hashlib.sha256(b"fixture").hexdigest(),
                backend="AT-SPI2", status="PASS", events=events.split(), observed=state)))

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
                    file.write_text(marker)
                    lines.append(marker)
            if suite == "keyboard-extended":
                lines.append(keymap.qt_marker(keymap.manifest()))
            log = run / ("script_" + suite + ".log")
            log.write_text("\n".join(lines))
            steps["script:" + suite] = dict(status="PASS", exit=0,
                                             log=hashlib.sha256(log.read_bytes()).hexdigest())
        diag = run / "diagnostic.json"
        data = dict(binary=hashlib.sha256(self.app.read_bytes()).hexdigest(), steps=steps)
        diag.write_text(json.dumps(data))
        required.check(run, "run1", self.app)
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
        self.assertCountEqual(rows, km.CASES)
        self.assertEqual(len(rows), 30)
        args = [sys.executable, "-B", km.__file__, self.directory, "--run-id", "run1", "--app", self.app]
        self.assertEqual(subprocess.run(args, capture_output=True).returncode, 0)
        self.path("K-01").unlink()
        result = subprocess.run(args, capture_output=True)
        self.assertEqual(result.returncode, 1)
        self.assertIn(b"K-01", result.stderr)
        self.assertNotIn(b"PASS", result.stdout)

    def test_every_case_is_required(self):
        for case in km.CASES:
            with self.subTest(case=case):
                path = self.path(case)
                original = path.read_bytes()
                path.unlink()
                with self.assertRaisesRegex(ValueError, case):
                    self.validate()
                path.write_bytes(original)
                self.reject(case, observed={})
                self.reject(case, events=[])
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
        path.write_text('{"status":"FAIL",' + original[1:])
        with self.assertRaisesRegex(ValueError, "duplicate"):
            self.validate()
        path.write_text(original.replace('"observed": {', '"observed": {"directory":false,'))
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

    def test_incomplete_or_wrong_state(self):
        for case, changes in (
            ("K-01", dict(focused=1)), ("K-08", dict(progress=[True])),
            ("K-09", dict(selection=[["b.txt"], []])), ("M-06", dict(protocol="X11")),
            ("M-09", dict(width_after=90)), ("M-10", dict(row_count=9999)),
            ("M-13", dict(content_width=119)), ("M-15", dict(width_reopened=False)),
            ("M-15", dict(width_reopened=90)),
        ):
            state = json.loads(self.path(case).read_text())["observed"]
            self.reject(case, observed={**state, **changes})


if __name__ == "__main__":
    unittest.main()
