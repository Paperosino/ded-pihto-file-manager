"""Check the PR routing contract and replay the command with a failing fixture."""
import io
import json
import os
import textwrap
from contextlib import redirect_stdout, redirect_stderr
from unittest.mock import patch
from pathlib import Path
import subprocess
import tempfile
import unittest

import chapter_ci
from chapter_fixture import chapter_fixture
import chapter_portable as hosted
from ci_reports import FOLDER, MARKER, render

WORKFLOW = FOLDER / "chapter-pr.yml"
TEXT = WORKFLOW.read_text()


class ChapterPR(unittest.TestCase):
    def contract(self, text):
        self.assertEqual(render(WORKFLOW, text), (text, 1))
        job, _ = text.split(MARKER)
        self.assertEqual(job.split("\n", 1)[1].split("    env:\n")[0], """on:
  pull_request:
permissions:
  contents: read
concurrency:
  group: chapter-pr-${{ github.event.pull_request.number }}
  cancel-in-progress: true
jobs:
  chapter:
    if: vars.HICS_CHAPTER_PR_ENABLED == 'true'
    runs-on:
      group: hics-pr-isolated
      labels: hics-chapter-pr-ephemeral
    timeout-minutes: 180
""")
        self.assertNotRegex(job.lower(), r"secrets|continue-on-error|hics-performance|actions/cache")
        self.assertIn("          persist-credentials: false\n", job)
        self.assertIn("        working-directory: hics-files\n", job)
        self.assertIn("          path: ${{ runner.temp }}/chapter-${{ github.run_id }}-${{ github.run_attempt }}.json\n", job)
        self.assertTrue(job.endswith("          if-no-files-found: error\n"))
        self.assertEqual(job.count("        run: "), 1)

    def test_isolation(self):
        self.contract(TEXT)
        for old, new in (("pull_request:", "pull_request_target:"),
                         ("contents: read", "contents: write"),
                         ("hics-pr-isolated", "default"),
                         ("hics-chapter-pr-ephemeral", "hics-performance"),
                         ("vars.HICS_CHAPTER_PR_ENABLED", "true"),
                         ("persist-credentials: false", "persist-credentials: true"),
                         ("if-no-files-found: error", "if-no-files-found: warn")):
            with self.subTest(old=old), self.assertRaises(AssertionError):
                self.contract(TEXT.replace(old, new, 1))

    def test_command(self):
        command = TEXT.split("        run: ", 1)[1].splitlines()[0]
        with tempfile.TemporaryDirectory(prefix="chapter pr ") as directory:
            root = Path(directory)
            scripts = root / "hics-files/scripts"
            scripts.mkdir(parents=True)
            (scripts / "run-chapter-ci.sh").write_text(
                'test "$#" = 1 || exit 2\nprintf partial > "$1"\nexit 17\n')
            result = subprocess.run(["bash", "-ec", command], cwd=scripts.parent,
                                    env=dict(PATH=os.defpath, RUNNER_TEMP=directory,
                                             GITHUB_RUN_ID="42", GITHUB_RUN_ATTEMPT="3"),
                                    timeout=5)
            self.assertEqual(result.returncode, 17)
            self.assertEqual((root / "chapter-42-3.json").read_text(), "partial")


class HostedChapter(unittest.TestCase):
    def setUp(self):
        self.catalog = hosted.bench.catalog(hosted.bench.SPEC.read_text())
        self.rows = chapter_fixture()["samples"]

    def test_million_requires_real_publication(self):
        row = dict(navigation=True, rows=1_000_000, tab_inserted=1_000_000, tab_removed=0,
                   batch_ms=list(range(16, 978*16, 16)), first_content_ms=40, tab_ms=16000,
                   final_kib=900*1024)
        metrics = hosted.bench.million_metrics(row)
        self.assertTrue(metrics[hosted.bench.MILLION]["exceeded"])
        self.assertFalse(metrics[hosted.bench.RSS]["exceeded"])
        for patch_row in (dict(tab_inserted=999999), dict(tab_removed=1),
                          dict(batch_ms=row["batch_ms"][:-1]), dict(first_content_ms=1),
                          dict(batch_ms=[16, 31, *row["batch_ms"][2:]]), dict(tab_ms=8000)):
            with self.assertRaises(ValueError):
                hosted.bench.million_metrics(row | patch_row)

    def test_partition(self):
        measured = set()
        for part, count in (("ui", 35), ("services", 10), ("files", 3), ("progress", 1), ("million", 2)):
            scope = hosted.plan(self.catalog, part)
            self.assertEqual(len(scope), count)
            self.assertFalse(measured.intersection(scope))
            measured.update(scope)
            rows = [r for r in self.rows if r["name"] in scope]
            chapter_ci.check_measurements(rows, scope)
            for bad in (rows[:-1], [rows[0], *rows[:max(1, count - 1)]], rows + rows,
                        [rows[0] | {"exceeded": not rows[0]["exceeded"]}, *rows[1:]]):
                with self.assertRaises(ValueError):
                    chapter_ci.check_measurements(bad, scope)
        self.assertEqual(len(measured), 51)
        with self.assertRaises(ValueError):
            chapter_ci.check([r for r in self.rows if r["name"] in measured])
        with patch.dict(hosted.PARTS, services={"reflink", *hosted.PARTS["services"]}):
            with self.assertRaises(ValueError):
                hosted.plan(self.catalog, "ui")

    def test_successful_report_is_still_nonreference(self):
        sha = "b" * 40

        def execute(catalog, names, root, **kwargs):
            return [r for r in self.rows if r["name"] in names]

        for part in hosted.PARTS:
            with (tempfile.TemporaryDirectory() as work, patch("chapter_portable.git", side_effect=[sha, ""]),
                  patch("chapter_portable.bench.execute", side_effect=execute), redirect_stdout(io.StringIO())):
                output = Path(work)/"report.json"
                hosted.collect(part, output, Path(work), sha)
                report = json.loads(output.read_text())
                self.assertEqual((report["sha"], report["part"], report["reference"]), (sha, part, False))
                self.assertEqual((report["pending"], report["failures"]), ([], []))
                self.assertCountEqual([row["name"] for row in report["samples"]], report["expected"])

    def test_progress_evidence(self):
        samples = [dict(wall_ms=n, snapshots=2, snapshot_ns=[1, 2000]) for n in (290, 200, 300)]
        with tempfile.TemporaryDirectory() as work, patch.dict(os.environ, CARGO_TARGET_DIR=work):
            with patch("copy_perf.measure_samples", return_value=samples) as run:
                row = hosted.measure_progress(Path(work))[hosted.bench.F5]
                run.assert_called_once_with(Path(work)/"debug/hics-fm-app", Path(work))
                self.assertEqual(row["value"], 290)
                self.assertTrue(row["exceeded"])
                self.assertEqual(row["samples"], samples)
            for bad in [samples[:2], [samples[0] | {"snapshots": 1}, *samples[1:]]]:
                with patch("copy_perf.measure_samples", return_value=bad), self.assertRaises(ValueError):
                    hosted.measure_progress(Path(work))

    def test_run_routes_even_after_failure(self):
        sha = "a" * 40
        for part in hosted.PARTS:
            called = []

            def execute(catalog, names, root, **kwargs):
                route, = {v["route"] for v in names.values()}
                called.append(route)
                if len(called) == 1:
                    raise TypeError("invalid first route payload")
                return [r for r in self.rows if r["name"] in names]

            with (tempfile.TemporaryDirectory() as work, patch("chapter_portable.git", side_effect=[sha, ""]),
                  patch("chapter_portable.bench.execute", side_effect=execute),
                  redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO())):
                output = Path(work)/"report.json"
                with self.assertRaises(ValueError):
                    hosted.collect(part, output, Path(work), sha)
                report = json.loads(output.read_text())
                self.assertEqual(report["failures"], [called[0]])
                self.assertFalse(report["reference"])
                self.assertEqual(len(report["dedicated"]), 8)
                self.assertCountEqual(called, hosted.PARTS[part])
                self.assertEqual({r["route"] for r in report["samples"]}, set(called[1:]))
        with patch("chapter_portable.git", return_value="b" * 40), self.assertRaises(ValueError):
            hosted.collect("ui", None, None, sha)

    def test_hosted_workflow(self):
        path = FOLDER / "chapter-portable.yml"
        text = path.read_text()
        self.assertEqual(render(path, text), (text, 1))
        job, _ = text.split(MARKER)
        self.assertIn("  pull_request:\npermissions:\n  contents: read\n", job)
        self.assertNotRegex(job.lower(), "pull_request_target|self-hosted|secrets|--privileged|--cap-add|"
                            "actions/cache|docker.sock|continue-on-error|vars[.]")
        self.assertIn("  portable:\n    runs-on: ubuntu-24.04\n    timeout-minutes: 25", job)
        self.assertIn("fail-fast: false", job)
        self.assertIn("part: [" + ", ".join(hosted.PARTS) + "]", job)
        self.assertIn("persist-credentials: false", job)
        self.assertIn("if-no-files-found: error", job)
        script = textwrap.dedent(job.split("run: |\n")[1].split("      - name: Publish")[0])
        inner = script.split("archlinux:base-devel bash -euc '",1)[1].rsplit("'",1)[0]
        self.assertIn("dst=/src,readonly", script)
        self.assertIn("runuser -u bench -- env TMPDIR=/var/tmp/dpfm/pr", inner)
        self.assertIn('bash scripts/run-chapter-portable.sh "$PART"', inner)
        runner = Path(__file__).with_name("run-chapter-portable.sh").read_text()
        for body in (script, inner, runner):
            subprocess.run(["bash", "-n"], input=body, text=True, check=True)
        for part in hosted.PARTS:
            self.assertIn("    " + part + ")", runner)
        self.assertIn('python3 -B scripts/chapter_portable.py "$1" /report.json', runner)


if __name__ == "__main__":
    unittest.main()
