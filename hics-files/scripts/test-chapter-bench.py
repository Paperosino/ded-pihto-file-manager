"""Lightweight contract tests only. No app, benchmark workload or Cargo invocation."""
import unittest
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
        import tempfile
        import tomllib
        from pathlib import Path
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
        import chapter_ci
        for rows in ([], [{"name": "unknown"}] * 59):
            with self.assertRaises(ValueError):
                chapter_ci.check(rows)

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
