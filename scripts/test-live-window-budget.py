"""Synthetic budget checks without spawning the application."""
from copy import deepcopy
from pathlib import Path
import runpy
import unittest

from perf177 import compare
from verify_perf177 import verify

probe = runpy.run_path(str(Path(__file__).with_name("test-live-window.py")))
summarize = probe["summarize"]


class WindowBudget(unittest.TestCase):
    def test_cold_passes(self):
        check = probe["check_passes"]
        check(dict(listing_edges=2, refresh_edges=2))
        for listing, refresh in ((0, 2), (4, 2), (2, 1), (2, 4), (2, 0), (2.0, 2)):
            with self.assertRaises(ValueError):
                check(dict(listing_edges=listing, refresh_edges=refresh))

    def test_ready_boundary(self):
        for entries in (0, 10000):
            for ready, exceeded in ((120, False), (120.001, True)):
                rows = [dict(first_ms=1, ready_ms=ready)] * 30
                report = summarize(entries, rows, True)
                self.assertIs(report["exceeded"], exceeded)
                self.assertIs(report["reference"], False)

    def test_reject_incomplete_or_invalid(self):
        sample = dict(first_ms=1, ready_ms=20)
        for last in ([], [dict(first_ms=3, ready_ms=2)], [dict(first_ms=1, ready_ms=float("nan"))]):
            with self.assertRaises(ValueError):
                summarize(0, [sample] * 29 + last, True)


class CombinedBudget(unittest.TestCase):
    def setUp(self):
        output = dict(width=1920, height=1080, scale=1, window_dpr=1.0, hz=60, qt="6.9.0")
        profile = dict(profile="wayland-opengl", reference=False)
        self.windows = [
            dict(**profile, entries=n, output=output, gl_renderer="fixture", exceeded=False,
                 samples=[dict(first_ms=30, ready_ms=120) for _ in range(30)],
                 medians=dict(first_ms=30, ready_ms=120)) for n in (0, 10000)]
        samples, warmups = [], []
        previous = 0
        for n, nav in ((0, False), (10000, False), (10000, True)):
            start = previous + 1
            previous = start + 3_000_000_000
            warmups.append(dict(rows=n, navigation=nav, start_ns=start, end_ns=previous))
            for _ in range(30):
                start = previous + 1
                row = dict(rss_kib=81920, final_kib=82432, rows=n, navigation=nav, graphics_api="opengl", platform="wayland",
                           gl_renderer="fixture", output=output, window_dpr=1.0, qt_version=output["qt"],
                           exec_ns=start, first_swap_ns=start + 60_000_000, swap_ms=60, ready_ms=80,
                           quit_requested_ns=start + 300_000_000, exit_observed_ns=start + 310_000_000,
                           tab_ms=200 if nav else 120, batch_ms=list(range(16, 176, 16)) if nav else [])
                if nav:
                    row["first_content_ms"] = 40
                else:
                    row.update(input_ns=start + 85_000_000, response_ns=start + 205_000_000,
                               input_ms=85, response_ms=205)
                previous = row["exit_observed_ns"]
                samples.append(row)
        self.tabs = dict(**profile, quick=False, samples=samples, exceeded=[],
                         warmups=warmups, binary_sha256="b"*64,
                         values=dict(startup_ms=60, interactive_ms=205, empty_tab_ms=120,
                                     large_tab_ms=120, navigation_first_ms=40, navigation_full_ms=200))

    def test_four_limits_and_nearest_rank(self):
        for row in self.windows[0]["samples"][-2:]:
            row["ready_ms"] = 130
        report = compare(self.windows, self.tabs)
        self.assertEqual(report["exceeded"], [])
        self.assertEqual(report["results"]["window_0"], dict(runs=30, median_ms=120, p95_ms=130))
        for row in self.windows[1]["samples"]:
            row["ready_ms"] = 121
        self.windows[1]["medians"]["ready_ms"] = 121
        self.windows[1]["exceeded"] = True
        for row in self.tabs["samples"][:30]:
            row.update(tab_ms=130, response_ms=215, response_ns=row["exec_ns"] + 215_000_000)
        self.tabs["values"].update(empty_tab_ms=130, interactive_ms=215)
        self.tabs["exceeded"] = ["empty_tab_ms"]
        self.assertEqual(compare(self.windows, self.tabs)["exceeded"], ["tab_0", "window_10000"])

    def test_warm_contract_boundaries(self):
        # The valid fixture uses exactly 3 seconds and 1 ns between successive processes.
        compare(self.windows, self.tabs)
        warm = self.tabs["warmups"]
        rows = self.tabs["samples"]
        for change in (dict(binary_sha256="b"*63), dict(binary_sha256="g"*64),
                       dict(warmups=warm[:-1]),
                       dict(warmups=[warm[0] | dict(end_ns=warm[0]["end_ns"] - 1), *warm[1:]]),
                       dict(warmups=[warm[0] | dict(end_ns=rows[0]["exec_ns"]), *warm[1:]])):
            with self.subTest(field=next(iter(change))), self.assertRaises(ValueError):
                compare(self.windows, self.tabs | change)
        for i, change in ((0, dict(window_dpr=1.25)), (89, dict(qt_version="6.9.1")),
                          (1, dict(exec_ns=rows[0]["exit_observed_ns"])),
                          (0, dict(first_swap_ns=rows[0]["first_swap_ns"] + 1)),
                          (0, dict(input_ns=rows[0]["input_ns"] - 1)),
                          (0, dict(response_ns=rows[0]["quit_requested_ns"])),
                          (29, dict(quit_requested_ns=rows[29]["exit_observed_ns"])),
                          (30, dict(response_ns=rows[30]["response_ns"] + 1))):
            altered = rows.copy()
            altered[i] = rows[i] | change
            with self.subTest(i=i, change=change), self.assertRaises(ValueError):
                compare(self.windows, self.tabs | dict(samples=altered))

    def test_offline_matrix_requires_matching_build_and_four_cases(self):
        env = dict(dirty=False, sha="a"*40, binary_sha256="b"*64, kernel="fixture",
                   rust="fixture", qt="6.9.0", cpu="fixture", disk="fixture")
        self.windows[0]["samples"][0]["ready_ms"] = 120.000001
        reports = []
        for fs in ("ext4", "btrfs"):
            for width, height in ((1920, 1080), (2560, 1440)):
                self.windows[0]["output"].update(width=width, height=height)
                reports.append(deepcopy(dict(requirement="REQ-PERF-177", reference=False,
                                             environment=env | dict(fs=fs), windows=self.windows,
                                             tabs=self.tabs, **compare(self.windows, self.tabs))))
        def audit(rows):
            return verify(rows, env["sha"], env["binary_sha256"])
        result = audit(reports)
        self.assertEqual(result["ext4-1920x1080"]["window_0"]["over_120"], 1)
        with self.assertRaisesRegex(ValueError, "DPR"):
            verify(reports, env["sha"], env["binary_sha256"], 1.25)
        fractional = deepcopy(reports)
        for report in fractional:
            report["output"]["window_dpr"] = 1.25
            for sample in report["tabs"]["samples"]:
                sample["window_dpr"] = 1.25
        self.assertEqual(verify(fractional, env["sha"], env["binary_sha256"], 1.25), result)
        with self.assertRaisesRegex(ValueError, "DPR"):
            audit(reports[:2] + fractional[2:])
        mismatch = deepcopy(reports)
        for sample in mismatch[0]["tabs"]["samples"]:
            sample["window_dpr"] = 1.25
        with self.assertRaisesRegex(ValueError, "DPR"):
            audit(mismatch)
        for incomplete in (reports[:-1], reports[:3] + reports[:1]):
            with self.assertRaises(ValueError):
                audit(incomplete)
        for key, bad in (("sha", "c"*40), ("binary_sha256", "d"*64), ("dirty", True)):
            with self.subTest(key=key), self.assertRaises(ValueError):
                altered = deepcopy(reports)
                altered[0]["environment"][key] = bad
                audit(altered)
        altered = deepcopy(reports)
        altered[0]["tabs"]["binary_sha256"] = "c"*64
        with self.assertRaises(ValueError):
            audit(altered)
        reports[0]["results"]["window_0"]["p95_ms"] = 99
        with self.assertRaises(ValueError):
            audit(reports)

    def test_reject_uniform_wrong_runtime(self):
        for row in self.tabs["samples"]:
            row["qt_version"] = "0.0.0"
        with self.assertRaisesRegex(ValueError, "Qt runtime"):
            compare(self.windows, self.tabs)

    def test_reject_mixed_or_hidden_results(self):
        for change in (dict(entries=0), dict(output={}), dict(gl_renderer="other"), dict(cold_child_cache=True),
                       dict(exceeded=True), dict(samples=self.windows[1]["samples"][:-1])):
            with self.subTest(fields=list(change)), self.assertRaises(ValueError):
                compare([self.windows[0], self.windows[1] | change], self.tabs)
        self.tabs["samples"][30]["response_ms"] += 1
        with self.assertRaises(ValueError):
            compare(self.windows, self.tabs)


if __name__ == "__main__":
    unittest.main()
