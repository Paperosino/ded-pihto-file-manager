"""Offline checks for nightly scheduling diagnostics."""
import json
from pathlib import Path
import subprocess
import sys
import unittest

from nightly_inventory import diagnose


def runner(n):
    return dict(id=n, name=f"worker-{n}", status="online", busy=False,
                labels=[{"name": label} for label in ("self-hosted", "Linux", "files-nightly", f"agent-{n}")])


class Inventory(unittest.TestCase):
    def setUp(self):
        self.rows = [runner(i) for i in range(1, 5)]
        self.pages = [dict(total_count=4, runners=self.rows[:2]), dict(total_count=4, runners=self.rows[2:])]

    def test_partition(self):
        result = diagnose(self.pages)
        self.assertEqual(result["issues"], [])
        self.assertEqual([r["state"] for r in result["nightly"]], ["idle"] * 4)
        self.assertEqual(result["nightly"][0]["guests"], [f"files-{i:02}" for i in (1, 5, 9, 13, 17, 21)])
        self.assertEqual(sorted(g for r in result["nightly"] for g in r["guests"]),
                         [f"files-{n:02}" for n in range(1, 25)])

    def test_cli(self):
        for data, code in ((json.dumps(self.pages), 0),
                           ('[{"total_count":0,"runners":[]}]', 1),
                           ('[{"total_count":0,"total_count":0,"runners":[]}]', 2)):
            result = subprocess.run(
                [sys.executable, "-B", str(Path(__file__).with_name("nightly_inventory.py")), "/dev/stdin"],
                input=data, text=True, capture_output=True, timeout=10, check=False)
            self.assertEqual(result.returncode, code, result.stderr)
            if code == 1:
                self.assertEqual([r["state"] for r in json.loads(result.stdout)["nightly"]], ["missing"] * 4)
            if code == 2:
                self.assertFalse(result.stdout)
                self.assertIn("inventory error", result.stderr)

    def test_capacity(self):
        self.rows[0]["busy"] = True
        self.rows[1]["status"] = "offline"
        self.rows[2]["labels"].pop(1)
        self.assertEqual([r["state"] for r in diagnose(self.pages)["nightly"]],
                         ["busy", "offline", "missing", "idle"])

    def test_ambiguous(self):
        self.rows[0]["labels"].append({"name": "agent-2"})
        self.rows[1]["name"] = self.rows[2]["name"]
        report = diagnose(self.pages)
        self.assertEqual(len(report["issues"]), 2)
        self.assertEqual(report["nightly"][0]["state"], "missing")

    def test_truncation_or_stale_pages(self):
        for pages in ([], self.pages[:1], self.pages * 2,
                      [self.pages[0], dict(total_count=5, runners=self.rows[2:])]):
            with self.assertRaises(ValueError):
                diagnose(pages)

    def test_malformed(self):
        for key, value in (("name", "a\nb"), ("id", True), ("busy", 0), ("status", "unknown"), ("labels", [None])):
            with self.subTest(key=key), self.assertRaises(ValueError):
                diagnose([dict(total_count=1, runners=[dict(runner(1), **{key: value})])])


if __name__ == "__main__":
    unittest.main()
