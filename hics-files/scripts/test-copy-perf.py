#!/usr/bin/env python3
"""Exercise F5 evidence and exact median regression boundary."""
import copy
import unittest
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch
import copy_perf
from copy_perf import CASE, compare, parse, table
from copy_profile import profile, markdown

LOG = """MEASURE copy windows=79 items=5000
MEASURE copy 5000 files wall_ms=100 snapshots=7
MEASURE snapshot_ns 1 2 3 4 5 6 99000000
PASS 5000 × 4096 bytes verified
"""


class Gate(unittest.TestCase):
    def test_incomplete_recovery(self):
        from check_copy_durability import RECOVERY, verify_recovery
        for mode, events in RECOVERY.items():
            log = "\n".join(events)
            verify_recovery(mode, log)
            for event in events:
                for replacement in ("", event + "\n" + event, event + " altered"):
                    with self.assertRaises(ValueError):
                        verify_recovery(mode, log.replace(event, replacement))
            with self.assertRaises(ValueError):
                verify_recovery(mode, "\n".join(reversed(events)))

    def setUp(self):
        env = dict(cpu="cpu", disk="disk", fs="fs", qt="qt", kernel="kernel",
                   rust="rust", sha="a"*40, dirty=False)
        self.old = dict(case=CASE, environment=env, samples=[parse(LOG) for _ in range(3)])
        self.new = copy.deepcopy(self.old)

    def test_exact_threshold_and_failed_budget(self):
        self.new["samples"][0]["wall_ms"] = 1500
        self.new["samples"][1]["wall_ms"] = 110
        self.assertFalse(compare(self.old, self.new))
        self.new["samples"][1]["wall_ms"] = 111
        self.assertTrue(compare(self.old, self.new))
        self.new["samples"][2]["wall_ms"] = 400
        self.assertIn("400 | FAIL", table([self.new]))

    def test_incomplete_or_incomparable(self):
        for log in (LOG*2, LOG.split("PASS")[0], LOG.replace("79", "0"),
                    LOG.replace("snapshots=7", "snapshots=0")):
            with self.assertRaises(ValueError):
                parse(log)
        for key, value in (("disk","other"), ("dirty",True), ("sha","")):
            report = copy.deepcopy(self.old)
            report["environment"][key] = value
            with self.assertRaises(ValueError):
                compare(self.old, report)
        self.new["samples"].pop()
        with self.assertRaises(ValueError):
            compare(self.old, self.new)

    def test_profile(self):
        full = LOG + "".join(f"SYNC {name} calls=1 ns=123 errors=0\n"
                             for name in ("directory", "journal", "other"))
        self.assertEqual(profile(full)["fsync"]["journal"]["ns"], 123)
        for log in (LOG, full.replace("errors=0", "errors=1"), full.replace("other","journal")):
            with self.assertRaises(ValueError):
                profile(log)

    def test_cli_writes_both_artifacts_before_regression_exit(self):
        def simulate(args, **kwargs):
            self.assertEqual(args[-1], "bench")
            kwargs["stdout"].write(LOG.replace("wall_ms=100", "wall_ms=111"))

        with TemporaryDirectory() as tmp:
            baseline = Path(tmp) / "base.json"
            baseline.write_text(json.dumps(self.old))
            out = Path(tmp) / "current"
            argv = ["copy_perf.py", "test-binary", str(out), "--baseline", str(baseline)]
            with (patch("sys.argv", argv),
                  patch.object(copy_perf, "environment", return_value=self.new["environment"]),
                  patch.object(copy_perf.subprocess, "run", side_effect=simulate) as run,
                  self.assertRaisesRegex(SystemExit, "regression >10%")):
                copy_perf.main()
            self.assertEqual(run.call_count, 3)
            self.assertIn("111 | PASS", (out / "f01.md").read_text())
            self.assertEqual(json.loads((out / "f01.json").read_text())["samples"][2]["wall_ms"], 111)

    def test_trace_and_batch(self):
        from view_budgets import batch_result
        self.assertEqual(copy_perf.delivery_gap(parse(LOG)), 98999994)
        for trace in ("", "1", "1 2 4 3 5 6 7", "1 2 3 4 5 6 101000000"):
            with self.assertRaises(ValueError):
                parse(LOG.replace("1 2 3 4 5 6 99000000", trace))
        def measure(ns, cp, **change):
            batch = dict(ns=ns[0] if ns else 0, windows=79, items=5000, fallback=0)
            return batch_result(dict(seed=87, files=5000, bytes=20480000,
                                mode="verify", name="many-small", vfs_batches=[batch | change],
                                vfs=dict(runs=1, samples_ns=ns), cp=dict(runs=1, samples_ns=[cp])))
        self.assertFalse(measure([120000000],80000000)["absolute_miss"])
        self.assertTrue(measure([120000001],90000000)["absolute_miss"])
        self.assertTrue(measure([120000000],79999999)["relative_miss"])
        self.assertFalse(measure([120000000],80000000)["relative_miss"])
        for change in (dict(windows=78), dict(items=4999), dict(fallback=1), dict(fallback=False)):
            with self.assertRaises(ValueError):
                measure([1], 1, **change)
        for bad in ([], [1,2], [True], [0], [-1]):
            with self.assertRaises(ValueError):
                measure(bad, 1)

    def test_dedicated_batch_requires_every_window_and_exact_medians(self):
        from check_copy_series import validate
        def series(ns):
            return dict(runs=30, samples_ns=[ns]*30, median_ns=ns, p95_ns=ns)
        sample = dict(mode="bench", unstable=False, name="many-small", seed=3841,
                      files=5000, bytes=20480000, vfs=series(120000000),
                      cp=series(80000000), rsync=series(150000000),
                      vfs_batches=[dict(ns=120000000, items=5000, windows=79, fallback=0)
                                   for _ in range(30)])
        self.assertEqual(validate(sample, "bench"), (120, 80, False, False))
        for update in (dict(fallback=1), dict(items=4999), dict(windows=78), dict(ns=1)):
            changed = copy.deepcopy(sample)
            changed["vfs_batches"][-1].update(update)
            with self.assertRaises(ValueError):
                validate(changed, "bench")
        for field in ("runs", "median_ns", "p95_ns"):
            with self.assertRaises(ValueError):
                validate(sample | dict(cp=sample["cp"] | {field: 1}), "bench")
        for i in range(15, 30):
            sample["vfs"]["samples_ns"][i] += 1
            sample["vfs_batches"][i]["ns"] += 1
        sample["vfs"]["p95_ns"] += 1
        self.assertEqual(validate(sample, "bench")[2:], (True, True))
        with self.assertRaises(ValueError):
            validate(sample, "cold")

    def test_durability_profile(self):
        from check_copy_durability import summary, verify
        def log(journal, files):
            return LOG + "".join(f"SYNC {kind} calls={calls} ns=100 errors=0\n"
                                 for kind, calls in (("journal",journal),("other",files),("directory",files)))
        for files in (0,2500,5000):
            calls = 159 if files == 0 else 5080
            verify(log(calls, files+85), files)
            for wrong in (calls-1, calls+1, 5080 if not files else 159):
                with self.assertRaises(ValueError):
                    verify(log(wrong, files+85), files)
            with self.assertRaises(ValueError):
                verify(log(calls, files+1000), files)

        rows = {"profile-normal": verify(log(159, 85), 0),
                "profile": verify(log(5080, 5085), 5000)}
        with self.assertRaises(ValueError):
            summary(rows)
        rows["profile-mixed"] = verify(log(5080, 2585), 2500)
        rows["profile-normal"]["wall_ms"] = 250
        rows["profile"]["wall_ms"] = 251
        text = summary(rows)
        self.assertIn("5 000 × 4 КиБ, полный пайплайн с прогрессом", text)
        self.assertIn("| profile-normal | 159 | within budget |", text)
        self.assertIn("| profile | 5080 | exceeded |", text)

    def test_window_fences(self):
        data = Path(__file__).resolve().parents[1] / "docs/implementation/benchmarks/f01"
        reports = {"window": profile((data / "window.log").read_text())}
        self.assertEqual(reports, json.loads((data / "window.json").read_text()))
        self.assertEqual(markdown(reports), (data / "window.md").read_text())
        self.assertEqual(reports["window"]["fsync"]["journal"]["calls"], 5000+79+1)

    def test_published_profiles(self):
        data = Path(__file__).resolve().parents[1] / "docs/implementation/benchmarks/f01"
        reports = json.loads((data / "profile.json").read_text())
        self.assertEqual(list(reports), ["before", "after"])
        for name in reports:
            self.assertEqual(reports[name], profile((data / f"{name}.log").read_text()))
        self.assertEqual(markdown(reports), (data / "profile.md").read_text())

if __name__ == "__main__":
    if not unittest.main(exit=False).result.wasSuccessful():
        raise SystemExit(1)
    print("PASS F01 median threshold and verified profiles")
