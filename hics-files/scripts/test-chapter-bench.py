"""Lightweight contract tests only. No app, benchmark workload or Cargo invocation."""
import json
import os
from pathlib import Path
import tempfile
import unittest

import chapter_ci
from chapter_fixture import chapter_fixture
from unittest.mock import patch

from listing_cost import parse_calls, parse_ordered
from chapter_bench import (EXTRA, GRID, LARGE, MILLION, NVME, RSS, SCAN, SEARCH, SIZE, SPEC,
                           grid_metrics, require_nvme,
                           TINY, catalog, copy_metrics, disk_root, execute, search_metrics)


class Benchmarks(unittest.TestCase):
    def setUp(self):
        self.text = SPEC.read_text()
        self.rows = catalog(self.text)

    def test_listing_requires_checked_order_and_trace(self):
        self.assertEqual(parse_ordered("ORDERED 100000 600000000\n"), 600000000)
        for text in ("ORDERED 99999 1\n", "ORDERED 100000 0\n", "OK"):
            with self.assertRaises(ValueError):
                parse_ordered(text)
        summary = (" 1.00 0.000 0 7 getdents64\n"
                   " 99.00 0.004 1 100000 2 statx\n"
                   "100.00 0.004 1 100007 2 total\n")
        self.assertEqual(parse_calls(summary), {"getdents64": 7, "statx": 100000})
        ring = summary.replace("100000 2 statx", "99999 2 io_uring_enter\n 0 0 0 1 io_uring_setup")
        self.assertEqual(parse_calls(ring)["io_uring_enter"], 99999)
        with self.assertRaises(ValueError):
            parse_calls(ring.replace("io_uring_enter", "openat"))
        for text in ("", summary * 2, summary.replace("100007", "100006"),
                     summary.replace("statx", "openat"), summary.replace("getdents64", "openat")):
            with self.assertRaises(ValueError):
                parse_calls(text)

    def test_extended_metrics(self):
        from chapter_routes import RULES, outcome, number, audit
        self.assertEqual(len(RULES), 23)
        self.assertTrue(all(v["route"] for v in self.rows.values()))
        throughput = "Пропускная способность генерации (4 потока)"
        self.assertFalse(outcome(throughput, 15, "миниатюр/с")["exceeded"])
        self.assertTrue(outcome(throughput, 14.999, "миниатюр/с")["exceeded"])
        self.assertTrue(outcome("Первичная индексация 100 000 файлов", 1, "с",
                                cpu_percent=25.1)["exceeded"])
        self.assertTrue(outcome("Простой в покое (нет фоновых задач)", 0, "% CPU",
                                wakeups=1)["exceeded"])
        for bad in (False, float("inf"), float("nan"), -1, 0):
            with self.assertRaises(ValueError):
                outcome(throughput, bad, "миниатюр/с")
        with self.assertRaises(ValueError):
            number("cancel 1\ncancel 2", r"cancel (\d+)")
        with self.assertRaises(ValueError):
            audit("PASS 59 named routes, 23 new diagnostics")

    def test_fresh_profile_is_exclusive(self):
        import tomllib
        from view_profile import prepare_config
        with tempfile.TemporaryDirectory(dir=disk_root(reserve=0)) as tmp:
            root = Path(tmp) / "config"
            prepare_config(root)
            path = root / "hics-fm/config.toml"
            self.assertIs(tomllib.loads(path.read_text())["telemetry"]["enabled"], False)
            path.write_text("existing")
            with self.assertRaises(FileExistsError):
                prepare_config(root)
            self.assertEqual(path.read_text(), "existing")

    def test_incomplete_chapter_report(self):
        for rows in ([], [{"name": "unknown"}] * 59):
            with self.assertRaises(ValueError):
                chapter_ci.check(rows)

    def test_collection_keeps_valid_routes_and_rejects_wrong_storage(self):
        report = chapter_fixture()
        rows = report["samples"]
        scroll = next(row for row in rows if row["name"] == chapter_ci.bench.SCROLL)
        for missed in (False, -1, 0.1):
            scroll["missed"] = missed
            with self.assertRaisesRegex(ValueError, "missed frame"):
                chapter_ci.check(rows)

        def replay(catalog, names, root):
            return (row for row in rows if row["name"] in names)

        with tempfile.TemporaryDirectory() as tmp, \
                patch.dict(os.environ, HICS_CHAPTER_EXT4=tmp), \
                patch("chapter_bench.disk_root", return_value=Path(tmp)), \
                patch("chapter_ci.environment", return_value=report["profile"]), \
                patch("chapter_ci.subprocess.check_output", return_value="btrfs") as mount, \
                patch("chapter_bench.execute", side_effect=replay), \
                patch("chapter_ci.traceback.print_exc"), patch("builtins.print"):
            output = Path(tmp) / "report.json"
            with self.assertRaisesRegex(ValueError, "ext4"):
                chapter_ci.collect(output)
            self.assertFalse(output.exists())
            mount.return_value = "ext4"
            with self.assertRaisesRegex(ValueError, "failed routes"):
                chapter_ci.collect(output)
            saved = json.loads(output.read_text())
            self.assertEqual(saved["failures"], [scroll["route"]])
            self.assertEqual({r["name"] for r in saved["samples"]},
                             {r["name"] for r in rows if r["route"] != scroll["route"]})
            scroll.update(missed=0, exceeded=scroll["value"] > scroll["limit"])
            chapter_ci.collect(output)
            chapter_ci.check(json.loads(output.read_text())["samples"])
            with patch("chapter_ci.environment", side_effect=[report["profile"], {}]):
                with self.assertRaisesRegex(ValueError, "changed environment"):
                    chapter_ci.collect(output)
            self.assertEqual(json.loads(output.read_text())["failures"], ["environment"])
            with patch("chapter_ci.environment", side_effect=[report["profile"], OSError("probe")]):
                with self.assertRaisesRegex(OSError, "probe"):
                    chapter_ci.collect(output)
            self.assertEqual(json.loads(output.read_text())["pending"], ["environment"])

    def test_sort_isolated_from_t7_and_retains_overruns(self):
        bench = chapter_ci.bench
        keys = ("sort/Name", "sort/Size", "sort/Modified")
        def lines(ns):
            return "\n".join(json.dumps(dict(bench=key, ns=ns if key == keys[1] else 10))
                             for key in keys)

        with patch.dict(os.environ, CARGO_TARGET_DIR=os.environ["TMPDIR"]), \
                patch("perf_gate.output", side_effect=[lines(1)] + [lines(120000001)] * 20) as call:
            row = bench.run_route("sort", None)[bench.SORT]
            self.assertEqual(call.call_count, 21)
            binary = Path(os.environ["TMPDIR"]).resolve() / "release/examples/view_budget"
            self.assertTrue(all(c.args == (str(binary), "--chapter-sort") for c in call.call_args_list))
            self.assertTrue(row["exceeded"])
            self.assertEqual(row["series"][keys[1]]["samples_ns"], [120000001] * 20)
            sample = dict(name=bench.SORT, **self.rows[bench.SORT], **row)
            scope = {bench.SORT: self.rows[bench.SORT]}
            chapter_ci.check_measurements([sample], scope)
            sample.update(value=120, exceeded=False)
            with self.assertRaisesRegex(ValueError, "sorting median"):
                chapter_ci.check_measurements([sample], scope)

    def test_sort_requires_three_complete_series(self):
        row = next(r for r in chapter_fixture()["samples"] if r["route"] == "sort")
        scope = {row["name"]: self.rows[row["name"]]}
        series = row.pop("series")
        for bad in ({}, {"series": None}, {"series": {}},
                    {"series": series | {"preview/1000": series["sort/Name"]}},
                    {"series": {k: v for k, v in series.items() if k != "sort/Size"}},
                    {"series": series | {"sort/Name": {}}},
                    {"series": series | {"sort/Name": {"samples_ns": [120000000] * 19}}}):
            with self.subTest(keys=list(bad)), self.assertRaises(ValueError):
                chapter_ci.check_measurements([row | bad], scope)

    def test_view_carries_startup_and_three_distinct_tabs(self):
        from view_budgets import chapter_four
        bench = chapter_ci.bench
        empty = dict(rows=0, navigation=False, swap_ms=300, ready_ms=350, input_ms=360,
                     response_ms=400, tab_ms=40, rss_kib=10000, final_kib=10000,
                     quit_requested_ns=1, exit_observed_ns=100000001)
        large = dict(empty, rows=10000, tab_ms=120)
        nav = dict(large, navigation=True, first_content_ms=60, tab_ms=210)
        scroll = dict(empty, rows=100000, recycled=True, frames=300, low=0, high=1300,
                      scroll_ms=5010, scroll_cpu_ns=501000000, p99_ms=14,
                      p99_saturated=False, longest_gap_ns=15000000)
        rows = [empty, large, nav, scroll]
        small = [dict(empty, rows=1000, startup_content_ms=330, tab_ms=70), dict(nav, rows=1000)]
        huge = [dict(nav, rows=100000)]
        report = dict(profile="offscreen-software", quick=True, samples=rows, thousand=small,
                      large_nav=huge, chapter_four=chapter_four(rows, small, huge, quick=True),
                      values=dict(navigation_ms=60, startup_ms=300, interactive_ms=400,
                                  empty_tab_ms=40, large_tab_ms=120, rss_delta_kib=0, scroll_p99_ms=14),
                      limits=dict(navigation_ms=100, startup_ms=400, interactive_ms=400,
                                  empty_tab_ms=120, large_tab_ms=120, rss_delta_kib=61440,
                                  scroll_p99_ms=16.7), exceeded=[])
        with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ, CARGO_TARGET_DIR=tmp), \
                patch("chapter_bench.subprocess.check_output", return_value=json.dumps(report)) as app:
            result = bench.run_route("view", Path(tmp))
            self.assertEqual(result[bench.TAB]["tab_ms"], {"0": 40, "1000": 70, "10000": 120})
            self.assertEqual(result[bench.START]["startup"]["response_ms"], 400)
            scope = {name: self.rows[name] for name in result}
            chapter_ci.check_measurements([dict(name=k, **scope[k], **v) for k, v in result.items()], scope)
            report["values"]["interactive_ms"] = 399
            app.return_value = json.dumps(report)
            with self.assertRaisesRegex(ValueError, "inconsistent Qt"):
                bench.run_route("view", Path(tmp))

    def test_window_uses_two_isolated_profiles_and_slower_readiness(self):
        from chapter_routes import measure
        with tempfile.TemporaryDirectory() as tmp, patch("chapter_ui.measure") as probe:
            root = Path(tmp)
            probe.side_effect = [{"ns": 120000001}, {"ns": 90000000}]
            row = measure("window", root, root)["Новое окно"]
            self.assertEqual([call.kwargs["entries"] for call in probe.call_args_list], [0, 10000])
            self.assertEqual(len({call.args[2] for call in probe.call_args_list}), 2)
            self.assertEqual(row["ready_ns"], {"0": 120000001, "10000": 90000000})
            self.assertTrue(row["exceeded"])

    def test_dedicated_f5_keeps_delivery_trace(self):
        bench = chapter_ci.bench
        report = chapter_fixture()
        row = next(r for r in report["samples"] if r["name"] == bench.F5)
        with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ, CARGO_TARGET_DIR=tmp):
            work = Path(tmp)
            (work / "f5").mkdir()
            (work / "f5/f01.json").write_text(json.dumps(dict(
                case=row["case"], environment=report["profile"], samples=row["samples"])))
            with patch("chapter_bench.subprocess.check_output", return_value=""):
                result = bench.run_route("f5", work)[bench.F5]
            self.assertEqual(result["samples"], row["samples"])
            self.assertEqual(result["value"], 250)
            chapter_ci.check_evidence(bench.F5, result)
            result["samples"][0]["snapshot_ns"].reverse()
            with self.assertRaisesRegex(ValueError, "delivery trace"):
                chapter_ci.check_evidence(bench.F5, result)

    def test_exact_names(self):
        self.assertEqual(len(self.rows), 59)
        for name, (route, budget) in EXTRA.items():
            self.assertEqual(self.rows[name], dict(route=route, budget=budget))
            with self.subTest(name=name), self.assertRaises(ValueError):
                catalog(self.text.replace(f"| {name} | {budget} |", f"| {name} | changed |"))
        with self.assertRaises(ValueError):
            catalog(self.text.replace(f"| {RSS} |", f"| {MILLION} |"))

    def test_grouped_once_and_missing_sibling_rejected(self):
        calls = []

        def fake(route, path):
            calls.append((route, path))
            return {MILLION: {"value": 1}, RSS: {"value": 2}}

        root = disk_root(reserve=0)
        report = list(execute(self.rows, [RSS, MILLION], root, fake))
        self.assertEqual([r["name"] for r in report], [RSS, MILLION])
        self.assertEqual(len(calls), 1)
        self.assertEqual(calls[0][0], "million-view")
        self.assertFalse(calls[0][1].exists())
        with self.assertRaises(ValueError):
            list(execute(self.rows, [RSS], root, lambda *_: {RSS: {}}))
        with self.assertRaisesRegex(ValueError, "no benchmark"):
            list(execute({"missing": {"route": None}}, ["missing"], root, fake))
        self.assertEqual(len(calls), 1)

    def test_grid_size_and_percentile(self):
        row = dict(rows=1000, low=0, high=999, loadedPages=100, p99_saturated=False, p99_ms=16.7)
        self.assertFalse(grid_metrics(row)[GRID]["exceeded"])
        self.assertTrue(grid_metrics(row | dict(p99_ms=16.71))[GRID]["exceeded"])
        for wrong in [dict(rows=5000), dict(high=998), dict(p99_saturated=True), dict(loadedPages=0)]:
            with self.assertRaises(ValueError):
                grid_metrics(row | wrong)

    def test_search_boundaries(self):
        log = ("walk visited=1001001 indexed=false elapsed=8.000\ncache_bytes 209715200\n"
               "warm_n=50 p50_ms=80.000 p95_ms=100.000 max_ms=120.000\n")
        for name, source, bigger in ((SCAN, "8.000", "8.001"), (SEARCH, "80.000", "80.001"),
                                     (SIZE, "209715200", "209715201")):
            self.assertFalse(search_metrics(log)[name]["exceeded"])
            self.assertTrue(search_metrics(log.replace(source, bigger))[name]["exceeded"])
        for bad in [log * 2, log.replace("walk visited=1001001 indexed=false", "visited=1001001 resumed=true"), log.replace("1001001", "1001000"), log.replace("n=50", "n=5"),
                    log.replace("209715200", "0")]:
            with self.assertRaises(ValueError):
                search_metrics(bad)

    @patch("chapter_bench.shutil.disk_usage")
    @patch("chapter_bench.subprocess.check_output")
    def test_nvme_device_space_and_throughput(self, mount, usage):
        mount.return_value = "/dev/nvme0n1p2[/@tmp]\n"
        usage.return_value.free = 30 << 30
        require_nvme(SPEC.parent)
        usage.return_value.free -= 1
        with self.assertRaisesRegex(ValueError, "30 GiB"):
            require_nvme(SPEC.parent)
        for source in ("/dev/sda1", "/dev/mapper/nvme0n1", "tmpfs", ""):
            mount.return_value = source
            with self.assertRaisesRegex(ValueError, "directly mounted"):
                require_nvme(SPEC.parent)
        sample = dict(name="single-nvme", files=1, bytes=10 << 30, seed=87, mode="verify",
                      vfs=dict(samples_ns=[100], runs=1), cp=dict(samples_ns=[85], runs=1))
        self.assertFalse(copy_metrics("single-nvme", sample)[NVME]["exceeded"])
        sample["cp"]["samples_ns"] = [84]
        self.assertTrue(copy_metrics("single-nvme", sample)[NVME]["exceeded"])

    def test_copy_ratio_and_fixture(self):
        for name, route, files, size, ns in [(LARGE, "many-large", 1000, 5 << 20, 150),
                                             (TINY, "many-tiny", 100000, 1024, 200)]:
            sample = dict(name=route, files=files, bytes=files * size, seed=87, mode="verify",
                          vfs=dict(samples_ns=[ns], runs=1), cp=dict(samples_ns=[100], runs=1))
            self.assertFalse(copy_metrics(route, sample)[name]["exceeded"])
            sample["vfs"]["samples_ns"] = [ns + 1]
            self.assertTrue(copy_metrics(route, sample)[name]["exceeded"])
            for wrong in [dict(files=1), dict(bytes=1), dict(seed=0), dict(mode="bench"),
                          dict(cp=dict(samples_ns=[0], runs=1)), dict(vfs=dict(samples_ns=[True], runs=1))]:
                with self.assertRaises(ValueError):
                    copy_metrics(route, sample | wrong)


if __name__ == "__main__":
    unittest.main()
