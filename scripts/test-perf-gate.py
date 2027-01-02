"""Small deterministic tests without building or running any benchmark."""
import datetime as dt
import json
from pathlib import Path
import subprocess
import unittest
from unittest.mock import patch
import perf_gate
from perf_gate import NAMES, compare, exceptions, summarize


def report(ns):
    meta = dict.fromkeys(("sha", "kernel", "fs", "disk", "rust", "qt", "cpu"), "fixture")
    return dict(environment=meta, results={key: summarize([ns]*20) for key in NAMES})


class Gates(unittest.TestCase):
    def setUp(self):
        self.today = dt.date(2026, 12, 16)
        self.row = dict(bench="batch/regex", owner="qa", reason="fixture", max_regression_pct=25, expires="2026-12-17")

    def test_median_and_nearest_rank_p95(self):
        stats = summarize(list(range(20, 0, -1)))
        self.assertEqual((stats["median_ns"], stats["p95_ns"]), (10.5, 19))
        for bad in ([1]*19, [True]*20, [0]*20, [-1]*20, [float("nan")]*20):
            with self.assertRaises(ValueError):
                summarize(bad)

    def test_sort_budget_all_three_keys(self):
        from view_budgets import sort_result
        rows = report(120000000)["results"]
        self.assertFalse(sort_result(rows)["exceeded"])
        rows["sort/Modified"] = summarize([120000001]*20)
        self.assertTrue(sort_result(rows)["exceeded"])
        rows["sort/Modified"]["median_ns"] = 1
        with self.assertRaises(ValueError):
            sort_result(rows)

    def test_full_t7_keeps_all_programs_and_propagates_failure(self):
        def run(binary):
            return "\n".join(json.dumps(dict(bench=name, ns=12))
                             for name in perf_gate.PROGRAMS[Path(binary).name])

        with patch("perf_gate.environment", return_value={}), patch("perf_gate.output", side_effect=run):
            full = perf_gate.collect(Path("examples"))
            self.assertEqual(set(full["results"]), NAMES)
            self.assertEqual(full["results"]["preview/1000"], summarize([12] * 20))
        error = subprocess.CalledProcessError(1, "view_budget", output="slow")
        with patch("perf_gate.environment", return_value={}), patch("perf_gate.output", side_effect=error), \
                patch("builtins.print") as log, self.assertRaises(subprocess.CalledProcessError):
            perf_gate.collect(Path("examples"))
        self.assertEqual(json.loads(log.call_args.args[0])["partial_stdout"], "slow")

    def test_thresholds_apply_per_series(self):
        baseline = report(100)
        current = report(115)
        compare(current, baseline, {})
        current["results"]["batch/regex"] = summarize([125]*20)
        with self.assertRaisesRegex(ValueError, "batch/regex"):
            compare(current, baseline, {})
        limits = exceptions({"entry": [self.row]}, self.today)
        compare(current, baseline, limits)
        current["results"]["batch/regex"] = summarize([126]*20)
        with self.assertRaisesRegex(ValueError, "batch/regex"):
            compare(current, baseline, limits)

    def test_unjustified_and_expired_exceptions_fail(self):
        for key in self.row:
            with self.assertRaises(ValueError):
                exceptions({"entry": [{k:v for k,v in self.row.items() if k != key}]}, self.today)
        for change in (dict(owner=" "), dict(owner=None), dict(reason="  "),dict(expires="2026-12-15"),dict(bench="unknown"),
                       dict(max_regression_pct=15),dict(expires="forever")):
            with self.assertRaises(ValueError):
                exceptions({"entry": [self.row | change]}, self.today)
        with self.assertRaises(ValueError):
            exceptions({"entry": [self.row, self.row]}, self.today)

    def test_partial_or_fabricated_reports_fail(self):
        for key in NAMES:
            data = report(100)
            del data["results"][key]
            with self.assertRaises(ValueError):
                compare(data, report(100), {})
        data = report(100)
        data["results"]["batch/regex"]["median_ns"] = 10
        with self.assertRaises(ValueError):
            compare(data, report(100), {})
        data = report(100)
        data["environment"]["disk"] = "other"
        with self.assertRaises(ValueError):
            compare(data, report(100), {})


if __name__ == "__main__":
    unittest.main()
