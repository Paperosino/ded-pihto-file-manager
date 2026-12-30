"""Offline samples for the supply-aware PR timing check."""
from contextlib import redirect_stderr, redirect_stdout
import hashlib
import io
import json
import re
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import pr_cache
import supply_duration as duration


class Sample(unittest.TestCase):
    def setUp(self):
        self.sha = "a" * 40
        self.runs, self.pages = [], {}
        workflows = Path(__file__).resolve().parents[2] / ".github/workflows"
        dialogs = re.findall(r"- \{locale: (\S+), width: (\d+), height: (\d+)\}",
                             (workflows / "files-acceptance-evidence.yml").read_text())
        targets = re.findall(r"- \{target: (\S+), manifest: (\S+)\}", (workflows / "files-fuzz.yml").read_text())
        required = duration.pr_duration.REQUIRED | {"files-acceptance-evidence", "files-integration",
                                                    "files-review", "files-task-gate", "files-fuzz", "pseudolocale"}
        for rid, stem in enumerate(sorted(required), 1):
            common = dict(head_sha=self.sha, run_attempt=1, status="completed", conclusion="success")
            self.runs.append(dict(common, id=rid, event="pull_request", path=f".github/workflows/{stem}.yml",
                                  repository={"full_name": "org/repo"},
                                  pull_requests=[{"number": 7, "head": {"sha": self.sha}}]))
            names = {"major-updates": ["changes", "bench", "dependency-admission"],
                     "files-acceptance-evidence": ["evidence", "visual-contracts", "visual-regression"] +
                         [f"dialog-visual ({lang}, {w}, {h})" for lang, w, h in dialogs],
                     "files-fuzz": [f"fuzz-parser ({name}, {path})" for name, path in targets],
                     "pseudolocale": ["pseudo-l10n", "status"],
                     "files-pr-core": ["workspace", "revisions", "budgets", "elapsed"],
                     "chapter-portable": ["portable (" + part + ")" for part in
                                          ("ui", "services", "files", "progress", "million")],
                     "files-supply": ["policy", "scan (audit)", "scan (deny)", "history", "geiger"]}
            jobs = [dict(common, name=name, id=rid * 100 + i, run_id=rid,
                         started_at="2026-01-01T10:00:00Z", completed_at="2026-01-01T10:01:00Z")
                    for i, name in enumerate(names.get(stem, [duration.SINGLE.get(stem, "check")]))]
            self.pages[rid] = jobs
            if stem == "pseudolocale":
                jobs[1]["conclusion"] = "skipped"
            if stem == "chapter-portable":
                self.portable = jobs
            if stem == "files-pr-core":
                self.core = jobs
                jobs[2]["completed_at"] = "2026-01-01T10:24:59Z"
                self.elapsed = jobs[3]
                self.elapsed.update(started_at=jobs[2]["completed_at"], completed_at="2026-01-01T10:25:00Z")
                for job in jobs[:3]:
                    job["steps"] = self.sequence(job, "Restore locked Cargo downloads",
                                                 "Confirm restored core crate downloads", duration.CORE_MEASUREMENTS[job["name"]])
                self.elapsed["steps"] = self.sequence(self.elapsed, "Fetch timestamps for this attempt",
                                                       "Compare core job spans to the warm-cache limits")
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
                jobs[1].update(runner_id=17, runner_group_name="hics-pr-isolated",
                               labels=["hics-chapter-pr-ephemeral"])
                jobs[1]["steps"] = self.sequence(
                    jobs[1], "Validate workspace and enforce chapter, T7, archive and VFS budgets",
                    "Check reports before upload", "Publish untrusted candidate diagnostics")
                jobs[2]["steps"] = [self.step(jobs[2], "Reject missing or failed measurements")]

    @staticmethod
    def step(job, name):
        return dict(name=name, status="completed", conclusion="success",
                    started_at=job["started_at"], completed_at=job["completed_at"])

    def sequence(self, job, *names):
        return [dict(self.step(job, name), number=i, completed_at=job["started_at"])
                for i, name in enumerate(names, 1)]

    def test_warm_core_precedes_measurement(self):
        for job in self.core[:3]:
            restore, confirmed, measure = job["steps"]
            for change in (dict(conclusion="skipped"), dict(number=measure["number"]), dict(number=1.5),
                           dict(completed_at=job["completed_at"])):
                with self.subTest(job=job["name"], change=change), patch.dict(confirmed, change):
                    self.assertEqual(self.cli(), 2)
            with patch.dict(job, steps=[restore, measure]):
                self.assertEqual(self.cli(), 2)

    def test_cache_must_match_lock(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            lock = root/"Cargo.lock"
            digest = hashlib.sha256(b"locked").hexdigest()
            lock.write_text(f"""[[package]]
name = "hics-fm-core"
dependencies = ["local", "sample 2"]
[[package]]
name = "local"
[[package]]
name = "sample"
version = "1"
[[package]]
name = "sample"
version = "2"
source = "registry+fixture"
checksum = "{digest}"
""")
            path = root/"index.crates.io-fixture/sample-2.crate"
            path.parent.mkdir()
            with self.assertRaises(ValueError):
                pr_cache.check(lock, root)
            path.write_bytes(b"locked")
            self.assertEqual(pr_cache.check(lock, root), [path.name])
            path.write_bytes(b"stale")
            with self.assertRaisesRegex(ValueError, "differs"):
                pr_cache.check(lock, root)

    def test_path_filtered_jobs(self):
        for run in self.runs.copy():
            stem = Path(run["path"]).stem
            if stem in {"files-acceptance-evidence", "files-integration", "files-review", "files-task-gate"}:
                self.runs.remove(run)
                with self.subTest(missing=stem):
                    self.assertEqual(self.cli(), 2)
                self.runs.append(run)
            if stem in {"files-acceptance-evidence", "files-fuzz", "pseudolocale"}:
                jobs = self.pages[run["id"]]
                self.assertEqual(len(jobs), {"files-acceptance-evidence":7, "files-fuzz":12, "pseudolocale":2}[stem])
                for job in jobs.copy():
                    if job["name"] == "status":
                        continue
                    with self.subTest(job=job["name"]), patch.dict(job, conclusion="skipped"):
                        self.assertEqual(self.cli(), 2)
                    jobs.remove(job)
                    self.assertEqual(self.cli(), 2)
                    jobs.append(job)

    def test_elapsed_requires_finished_core_jobs(self):
        for job in self.core[:3]:
            with patch.dict(job, completed_at=self.elapsed["completed_at"]):
                self.assertEqual(self.cli(), 2)
        for step in self.elapsed["steps"]:
            with patch.dict(step, conclusion="skipped"):
                self.assertEqual(self.cli(), 2)

    def test_outside_job(self):
        for job in [*self.gates[1:3], *self.major[1:]]:
            step = job["steps"][0]
            for field, stamp in (("started_at", "2026-01-01T09:59:59Z"),
                                 ("completed_at", "2026-01-01T10:23:00Z"),
                                 ("completed_at", None)):
                with self.subTest(job=job["name"], field=field), patch.dict(step, {field: stamp}):
                    self.assertEqual(self.cli(), 2)

    def test_major_runner_and_publication(self):
        bench = self.major[1]
        for change in (dict(runner_id=0), dict(runner_group_name="Default"), dict(labels=["linux"]),
                       dict(labels="hics-chapter-pr-ephemeral"),
                       dict(steps=bench["steps"][:1]), dict(steps=bench["steps"][:-1])):
            with self.subTest(change=change), patch.dict(bench, change):
                self.assertEqual(self.cli(major=True), 2)
        with patch.dict(bench["steps"][2], number=1):
            self.assertEqual(self.cli(major=True), 2)

    def test_major_steps(self):
        changes, bench, admission = self.major
        self.assertEqual(self.cli(major=True), 0)
        workflow = (Path(__file__).resolve().parents[2] / ".github/workflows/major-updates.yml").read_text()
        for job in self.major:
            self.assertIn(f"  {job['name']}:\n", workflow)
            for step in job.get("steps", []):
                self.assertIn(f"- name: {step['name']}\n", workflow)
        # A successful legacy job never measured the VFS budgets.
        with patch.dict(bench["steps"][0], name="Validate workspace and enforce chapter, T7 and archive budgets"):
            self.assertEqual(self.cli(major=True), 2)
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

    def test_required_jobs(self):
        for run in self.runs:
            stem = Path(run["path"]).stem
            jobs = self.pages[run["id"]]
            if stem in duration.SINGLE or stem == "files-pr-core":
                with self.subTest(stem=stem), patch.dict(jobs[-1], conclusion="skipped"):
                    self.assertEqual(self.cli(), 0 if stem == "chapter-pr" else 2)
                    self.assertEqual(self.cli(chapter=True), 2)
                with patch.dict(jobs[-1], name="replacement"):
                    self.assertEqual(self.cli(), 2)
        with patch.dict(self.portable[0], completed_at=self.portable[0]["started_at"]):
            self.assertEqual(self.cli(), 2)

    def cli(self, warm=True, major=False, chapter=False):
        with tempfile.TemporaryDirectory() as folder, redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO()):
            root = Path(folder)
            (root / "runs.json").write_text(json.dumps(dict(total_count=len(self.runs), workflow_runs=self.runs)))
            for rid, jobs in self.pages.items():
                (root / f"{rid}.json").write_text(json.dumps(dict(total_count=len(jobs), jobs=jobs)))
            return duration.main([folder, self.sha, "org/repo", "7", "--expect", "-"]
                                 + (["--require-chapter"] if chapter else [])
                                 + (["--require-major-bench"] if major else [])
                                 + (["--warm-cache"] if warm else []))

    def test_budgets_include_queued_scan(self):
        self.assertEqual(self.cli(False), 2)
        self.assertEqual(self.cli(), 0)
        with patch.dict(self.gates[2], completed_at="2026-01-01T10:22:01Z"):
            self.assertEqual(self.cli(), 1)
        with patch.dict(self.elapsed, completed_at="2026-01-01T10:25:01Z"):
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
