"""Contract checks for the release RSS comparison."""
from pathlib import Path
import runpy
import unittest

summarize = runpy.run_path(str(Path(__file__).with_name("compare-view-memory.py")))["summarize"]


def pair(before, after):
    def sample(base, delta):
        return [{"rows":0, "rss_kib":base},
                {"rows":100000, "rss_kib":base+delta, "recycled":True}]
    return {"before":sample(100, before), "after":sample(200, after)}


def ordered(pairs):
    for i, row in enumerate(pairs):
        row["order"] = ["after", "before"] if i % 2 else ["before", "after"]
    return pairs


class MemoryComparison(unittest.TestCase):
    def test_signed_delta_removes_startup_cost_and_preserves_regressions(self):
        measurements = ordered([pair(10, 5), pair(9, 8), pair(6, 9), pair(15, 8)])
        self.assertEqual(summarize(measurements), {"saved_kib":[5,1,-3,7], "median_saved_kib":3})

    def test_order_and_invalid_rss(self):
        for value in (True, float("inf"), -1):
            measurements = ordered([pair(10, 5) for _ in range(4)])
            measurements[0]["before"][1]["rss_kib"] = value
            with self.assertRaises(ValueError):
                summarize(measurements)
        measurements = ordered([pair(10, 5) for _ in range(4)])
        measurements[1]["order"] = ["before", "after"]
        with self.assertRaises(ValueError):
            summarize(measurements)

    def test_incomplete_listing_or_unbalanced_pairs_are_rejected(self):
        measurements = ordered([pair(10, 5) for _ in range(4)])
        with self.assertRaises(ValueError):
            summarize(measurements[:3])
        measurements[1]["after"][1]["rows"] = 99999
        with self.assertRaises(ValueError):
            summarize(measurements)


if __name__ == "__main__":
    unittest.main()
