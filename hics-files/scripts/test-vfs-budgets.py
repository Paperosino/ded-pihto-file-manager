"""Negative controls use no storage fixtures or benchmark results."""
import unittest
from pathlib import Path
from unittest.mock import patch

from vfs_budgets import BUDGET, disk, trace_calls, verify


class Budgets(unittest.TestCase):
    def test_exact_limit_and_next_unit(self):
        # Independently calculated inclusive limits, down to one byte/ns/call.
        values = {
            "ext4-10000": 69_000_000, "ext4-100000": 517_500_000,
            "xfs-100000": 460_000_000, "tmpfs-10000": 28_750_000,
            "ring": 402_500_000, "fallback": 805_000_000, "stat": 4600,
            "first": 28_750_000, "memory": 14_470_348, "cache": 77_175_193,
            "watch": 138, "read": 23000, "mount": 5_750_000,
        }
        self.assertEqual(BUDGET.keys(), values.keys())
        verify(values)
        for key in values:
            with self.subTest(key=key):
                for invalid in (values[key]+1, 0, -1, float("nan"), True, "1"):
                    with self.assertRaises(ValueError):
                        verify({**values, key: invalid})
                with self.assertRaises(ValueError):
                    verify({k: v for k, v in values.items() if k != key})
        with self.assertRaises(ValueError):
            verify({**values, "unknown": 1})

    def test_no_filesystem_substitution(self):
        for fs in ("xfs", "ramfs", "tmpfs", "btrfs"):
            with patch("vfs_budgets.filesystem", return_value=fs), self.assertRaises(ValueError):
                disk(Path("/unused"), "ext4")

    def test_measurement_contract(self):
        from vfs_budgets import run
        root = Path("/unused")
        for bad in ("list 8 7", "list 0 1", "list 1", "list 1 2 3", "other 1 2"):
            with patch("vfs_budgets.sp.check_output", return_value=bad), self.assertRaises(ValueError):
                run("unused", "list", root, "10000")
        with patch("vfs_budgets.sp.check_output", return_value="fallback 8"), self.assertRaises(ValueError):
            run("unused", "ring", root)

    def test_trace(self):
        lines = ['1 read()', '1 write(1, "WATCH_BEGIN', '1 poll( <unfinished ...>',
                 '2 write()', '1 <... poll resumed>', '1 write(1, "WATCH_END', '1 close()']
        self.assertEqual(trace_calls(lines), 2)
        for bad in (lines[2:], lines[:-2], lines+lines, lines[::-1], lines[:2]+["?"]+lines[2:]):
            with self.assertRaises(ValueError):
                trace_calls(bad)


if __name__ == "__main__":
    unittest.main()
