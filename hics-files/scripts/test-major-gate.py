"""Replay archived readings and CI decisions without running workloads."""
import json
import os
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path
from unittest.mock import patch

import chapter_ci
from ci_reports import FOLDER, MARKER, render
from major_gate import run, verify


class Admission(unittest.TestCase):
    def setUp(self):
        self.report = json.loads(chapter_ci.REPORT.read_text())
        self.sha = self.report["profile"]["sha"]

    def green(self):
        for row in self.report["samples"]:
            if row["exceeded"]:
                row.update(value=row["limit"], exceeded=False)
                for key in ("missed", "cpu_percent", "wakeups"):
                    if key in row:
                        row[key] = 0
        verify(self.report, self.sha)

    def test_readings(self):
        if any(row["exceeded"] for row in self.report["samples"]):
            with self.assertRaisesRegex(ValueError, "budget violations"):
                verify(self.report, self.sha)
        self.green()
        row = next(r for r in self.report["samples"] if r["name"] == chapter_ci.bench.NVME)
        row.update(value=row["limit"] - 1, exceeded=True)
        with self.assertRaisesRegex(ValueError, "1 budget violations"):
            verify(self.report, self.sha)
        row["exceeded"] = False
        with self.assertRaisesRegex(ValueError, "threshold verdict"):
            verify(self.report, self.sha)

    def test_binding(self):
        self.green()
        for bad in (dict(failures=["view"]), dict(listing_fs="tmpfs"),
                    dict(samples=self.report["samples"][:-1]),
                    dict(profile=dict(self.report["profile"], dirty=True)),
                    dict(profile=dict(self.report["profile"], sha="stale"))):
            with self.assertRaises(ValueError):
                verify(self.report | bad, self.sha)

    def test_sequence(self):
        self.green()
        with tempfile.TemporaryDirectory() as tmp, patch("chapter_ci.git", return_value=self.sha):
            path = Path(tmp) / "report"
            with patch("subprocess.run", side_effect=subprocess.CalledProcessError(1, "test")) as call:
                with self.assertRaises(subprocess.CalledProcessError):
                    run(path, self.sha)
                self.assertEqual(call.call_count, 1)
            def replay(command, *, cwd, check):
                self.assertTrue(check)
                if "scripts/run-chapter-ci.sh" in command:
                    path.write_text(json.dumps(self.report))
            with patch("subprocess.run", side_effect=replay) as call, patch("builtins.print"):
                run(path, self.sha)
                self.assertEqual(call.call_count, 3)
                self.assertIn("--workspace", call.call_args_list[1].args[0])
                with self.assertRaises(ValueError):
                    run(path, self.sha)

    def test_workflow(self):
        path = FOLDER / "major-updates.yml"
        text = path.read_text()
        self.assertEqual(render(path, text), (text, 3))
        self.assertIn("group: hics-pr-isolated", text)
        self.assertIn("labels: hics-chapter-pr-ephemeral", text)
        self.assertNotRegex(text, "self-hosted|pull_request_target|contents: write|continue-on-error")
        job = text.split("  dependency-admission:\n")[1].split(MARKER)[0]
        script = textwrap.dedent(job.split("run: |\n")[1])
        for require, result, ok in (("false", "skipped", True), ("true", "success", True),
                                    ("true", "skipped", False), ("true", "failure", False),
                                    ("true", "cancelled", False), ("", "success", False)):
            code = subprocess.run(["bash", "-ec", script], capture_output=True, timeout=5,
                                  env=dict(PATH=os.defpath, REQUIRED=require, BENCH=result,
                                           CHANGES="success")).returncode
            self.assertEqual(code, 0 if ok else 1)


if __name__ == "__main__":
    unittest.main()
