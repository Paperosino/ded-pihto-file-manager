"""Independent boundary, completeness and gate sensitivity checks for §12.1."""
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] /
                       "crates/hics-fm-backend-local/examples/archive"))
import archive_budgets as bench

# Non-integral ms cp baseline catches rounding in both ratios.
BOUNDARY = dict(
    open_10k_cold=120_000_000, open_10k_warm=40_000_000, open_100k_cold=900_000_000,
    list_root=16_000_000, list_subdir=4_000_000, store=25_000_000,
    deflate=60_000_000, lzma=180_000_000, extract_small=1_200_000_000,
    cp=1_000_000_001, extract_large=3_000_000_003, create=4_000_000_004,
    delete=3_000_000_000, fuse=524_288_000,
)


class ArchiveBudgets(unittest.TestCase):
    def test_inclusive_and_one_ns_over(self):
        results = bench.evaluate(BOUNDARY)
        self.assertEqual(set(results), set(BOUNDARY) - {"cp"})
        self.assertTrue(all(row["pass"] for row in results.values()))
        for name in results:
            with self.subTest(name=name):
                failed = bench.evaluate(BOUNDARY | {name: BOUNDARY[name] + 1})
                self.assertEqual([k for k, row in failed.items() if not row["pass"]], [name])

    def test_gate_requires_full_reference_run(self):
        def passed(samples, fs="ext4", device="/dev/nvme0n1p2", errors=None):
            return bench.report(fs, device, samples, errors or {})["passed"]

        self.assertTrue(passed(BOUNDARY))
        self.assertFalse(passed(BOUNDARY, fs="btrfs"))
        self.assertFalse(passed(BOUNDARY, device="/dev/sda1"))
        self.assertFalse(passed({}, errors={"fuse": "timeout"}))
        partial = BOUNDARY.copy()
        del partial["fuse"]
        report = bench.report("ext4", "/dev/nvme0n1", partial, {"fuse": "timeout"})
        self.assertFalse(report["passed"])
        self.assertEqual(len(report["results"]), 12)
        for name, value in BOUNDARY.items():
            if name != "cp":
                self.assertFalse(passed(BOUNDARY | {name: value + 1}), name)

    def test_missing_and_invalid(self):
        for name in BOUNDARY:
            with self.subTest(name=name):
                incomplete = BOUNDARY.copy()
                del incomplete[name]
                with self.assertRaises(ValueError):
                    bench.evaluate(incomplete)
                for bad in (0, -1, True, 1.0, "1", None):
                    with self.assertRaises(ValueError):
                        bench.evaluate(BOUNDARY | {name: bad})
        with self.assertRaises(ValueError):
            bench.evaluate(BOUNDARY | {"extra": 1})


if __name__ == "__main__":
    unittest.main()
