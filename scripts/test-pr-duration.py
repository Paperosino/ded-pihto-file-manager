"""Synthetic GitHub Actions responses, no network or cache assumptions."""
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

import pr_duration as duration


class DurationTest(unittest.TestCase):
    def setUp(self):
        self.sha = "b" * 40
        self.pages = {}
        runs = []
        for rid, name in enumerate(sorted(duration.REQUIRED), 1):
            common = dict(head_sha=self.sha, run_attempt=1, status="completed", conclusion="success")
            runs.append(dict(common, id=rid, event="pull_request", path=f".github/workflows/{name}.yml"))
            names = ["revisions", "workspace", "budgets", "elapsed"] if name == duration.CORE else ["check"]
            jobs = [dict(common, id=rid * 10 + i, run_id=rid, name=label,
                         started_at="2026-01-01T10:01:00Z", completed_at="2026-01-01T10:02:00Z")
                    for i, label in enumerate(names)]
            self.pages[rid] = dict(total_count=len(jobs), jobs=jobs)
            if name == duration.CORE:
                jobs[2]["completed_at"] = "2026-01-01T10:25:00Z"
                jobs[3]["conclusion"] = "skipped"
                self.perf = jobs[2]
            if name == "domain-properties":
                self.code = jobs[0]
                self.code.update(started_at="2026-01-01T10:00:00Z", completed_at="2026-01-01T10:22:00Z")
        self.runs = dict(total_count=len(runs), workflow_runs=runs)

    def cli(self, *options):
        with tempfile.TemporaryDirectory() as directory:
            for key, value in {"runs": self.runs, **self.pages}.items():
                Path(directory, f"{key}.json").write_text(json.dumps(value))
            with patch.object(sys, "argv", ["pr_duration", directory, self.sha, "--expect", "-", *options]):
                return duration.main()

    def test_parallel_limits(self):
        self.assertEqual(self.cli(), 2)
        self.assertEqual(self.cli("--warm-cache"), 0)
        self.code["completed_at"] = "2026-01-01T10:22:01Z"
        self.assertEqual(self.cli("--warm-cache"), 1)
        self.code["completed_at"] = "2026-01-01T10:22:00Z"
        self.perf["completed_at"] = "2026-01-01T10:25:01Z"
        self.assertEqual(self.cli("--warm-cache"), 1)

    def test_invalid_samples(self):
        for obj, key, value in [(self.code, "head_sha", "a" * 40), (self.code, "run_attempt", 2),
                                (self.runs, "total_count", 100), (self.pages[1], "total_count", 101),
                                (self.code, "started_at", "2026-01-01T10:00:00")]:
            with patch.dict(obj, {key: value}), self.assertRaises(ValueError):
                duration.spans(self.runs, self.pages.get, self.sha, [])
        with self.assertRaises(ValueError):
            duration.spans(self.runs, self.pages.get, self.sha, ["files-review"])


if __name__ == "__main__":
    unittest.main()
