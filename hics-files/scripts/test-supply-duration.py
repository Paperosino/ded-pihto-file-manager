"""Offline samples for the supply-aware PR timing check."""
from contextlib import redirect_stderr, redirect_stdout
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import supply_duration as duration


class Sample(unittest.TestCase):
    def setUp(self):
        self.sha = "a" * 40
        self.runs, self.pages = [], {}
        for rid, stem in enumerate(sorted(duration.pr_duration.REQUIRED), 1):
            common = dict(head_sha=self.sha, run_attempt=1, status="completed", conclusion="success")
            self.runs.append(dict(common, id=rid, event="pull_request", path=f".github/workflows/{stem}.yml",
                                  repository={"full_name": "org/repo"},
                                  pull_requests=[{"number": 7, "head": {"sha": self.sha}}]))
            names = {"major-updates": ["changes", "bench", "dependency-admission"],
                     "files-pr-core": ["workspace", "revisions", "budgets", "elapsed"],
                     "chapter-portable": ["portable (" + part + ")" for part in
                                          ("ui", "services", "files", "progress", "million")],
                     "files-supply": ["policy", "scan (audit)", "scan (deny)", "history", "geiger"]}
            jobs = [dict(common, name=name, id=rid * 10 + i, run_id=rid,
                         started_at="2026-01-01T10:00:00Z", completed_at="2026-01-01T10:01:00Z")
                    for i, name in enumerate(names.get(stem, ["check"]))]
            self.pages[rid] = jobs
            if stem == "chapter-portable":
                self.portable = jobs
            if stem == "files-pr-core":
                self.perf = jobs[2]
                self.perf["completed_at"] = "2026-01-01T10:25:00Z"
            if stem == "files-supply":
                self.gates = jobs
                for job in jobs[3:]:
                    job["conclusion"] = "skipped"
                jobs[2].update(started_at="2026-01-01T10:20:00Z", completed_at="2026-01-01T10:22:00Z")
                for job in jobs[1:3]:
                    job["steps"] = [self.step(job, "Scan the locked graph")]
            if stem == "major-updates":
                self.major = jobs
                jobs[1].update(started_at=jobs[0]["completed_at"], completed_at="2026-01-01T10:02:00Z")
                jobs[2].update(started_at=jobs[1]["completed_at"], completed_at="2026-01-01T10:03:00Z")
                jobs[1]["steps"] = [self.step(jobs[1], "Validate workspace and enforce chapter, T7 and archive budgets")]
                jobs[2]["steps"] = [self.step(jobs[2], "Reject missing or failed measurements")]

    @staticmethod
    def step(job, name):
        return dict(name=name, status="completed", conclusion="success",
                    started_at=job["started_at"], completed_at=job["completed_at"])

    def test_outside_job(self):
        for job in [*self.gates[1:3], *self.major[1:]]:
            step = job["steps"][0]
            for field, stamp in (("started_at", "2026-01-01T09:59:59Z"),
                                 ("completed_at", "2026-01-01T10:23:00Z"),
                                 ("completed_at", None)):
                with self.subTest(job=job["name"], field=field), patch.dict(step, {field: stamp}):
                    self.assertEqual(self.cli(), 2)

    def test_major_steps(self):
        changes, bench, admission = self.major
        self.assertEqual(self.cli(major=True), 0)
        workflow = (Path(__file__).resolve().parents[2] / ".github/workflows/major-updates.yml").read_text()
        for job in self.major:
            self.assertIn(f"  {job['name']}:\n", workflow)
            for step in job.get("steps", []):
                self.assertIn(f"- name: {step['name']}\n", workflow)
        for job in (changes, admission):
            with patch.dict(job, conclusion="skipped"):
                self.assertEqual(self.cli(), 2)
        for job in (bench, admission):
            with patch.dict(job, steps=[]):
                self.assertEqual(self.cli(), 2)
        with patch.dict(bench, conclusion="skipped", steps=[]):
            self.assertEqual(self.cli(), 0)
            self.assertEqual(self.cli(major=True), 2)
        with patch.dict(admission, started_at=changes["started_at"]):
            self.assertEqual(self.cli(), 2)
        self.major.remove(admission)
        self.assertEqual(self.cli(), 2)

    def cli(self, warm=True, major=False):
        with tempfile.TemporaryDirectory() as folder, redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO()):
            root = Path(folder)
            (root / "runs.json").write_text(json.dumps(dict(total_count=len(self.runs), workflow_runs=self.runs)))
            for rid, jobs in self.pages.items():
                (root / f"{rid}.json").write_text(json.dumps(dict(total_count=len(jobs), jobs=jobs)))
            return duration.main([folder, self.sha, "org/repo", "7", "--expect", "-"]
                                 + (["--require-major-bench"] if major else [])
                                 + (["--warm-cache"] if warm else []))

    def test_budgets_include_queued_scan(self):
        self.assertEqual(self.cli(False), 2)
        self.assertEqual(self.cli(), 0)
        with patch.dict(self.gates[2], completed_at="2026-01-01T10:22:01Z"):
            self.assertEqual(self.cli(), 1)
        with patch.dict(self.perf, completed_at="2026-01-01T10:25:01Z"):
            self.assertEqual(self.cli(), 1)

    def test_portable_matrix_counts_only_towards_total(self):
        job = self.portable[0]
        with patch.dict(job, completed_at="2026-01-01T10:24:59Z"):
            self.assertEqual(self.cli(), 0)
        with patch.dict(job, completed_at="2026-01-01T10:25:01Z"):
            self.assertEqual(self.cli(), 1)
        with patch.dict(job, name=self.portable[1]["name"]):
            self.assertEqual(self.cli(), 2)
        with patch.dict(job, conclusion="skipped"):
            self.assertEqual(self.cli(), 2)
        self.portable.pop()
        self.assertEqual(self.cli(), 2)

    def test_unrelated_or_ambiguous_runs(self):
        run = self.runs[0]
        for field, value in [("repository", {"full_name": "other/repo"}), ("pull_requests", []),
                             ("pull_requests", run["pull_requests"] * 2), ("id", self.runs[1]["id"]),
                             ("path", "other/chapter-portable.yml"), ("run_attempt", True)]:
            with self.subTest(field=field), patch.dict(run, {field: value}):
                self.assertEqual(self.cli(), 2)
        with patch.dict(run["pull_requests"][0], number=8):
            self.assertEqual(self.cli(), 2)

    def test_incomplete_dependency_evidence(self):
        audit, deny = self.gates[1:3]
        for obj, change in [(self.gates[0], dict(conclusion="skipped")), (audit, dict(steps=[])),
                            (audit["steps"][0], dict(conclusion="skipped")), (deny, dict(name=audit["name"])),
                            (deny, dict(started_at=deny["completed_at"])), (deny, dict(id=True))]:
            with self.subTest(change=change), patch.dict(obj, change):
                self.assertEqual(self.cli(), 2)
        self.gates.remove(deny)
        self.assertEqual(self.cli(), 2)


if __name__ == "__main__":
    unittest.main()
