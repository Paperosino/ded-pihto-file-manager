"""Synthetic SVG fixtures exercise attachment checks without profiling workloads."""
from pathlib import Path
import tempfile
import unittest

import chapter_ci
from chapter_flames import load_report, plan, verify


def graph(title):
    return f"""<svg xmlns="http://www.w3.org/2000/svg">
    <text id="title">{title}</text><g id="frames">
    <g><title>work (15 samples, 75.00%)</title><rect width="100.0"/></g>
    </g></svg>"""


class Attachments(unittest.TestCase):
    def setUp(self):
        self.report = load_report(chapter_ci.REPORT)
        self.entries = plan(self.report)["graphs"]
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.directory = Path(temp.name)
        for entry in self.entries:
            (self.directory / entry["file"]).write_text(graph(entry["title"]))

    def test_complete(self):
        rows = verify(self.report, self.directory)["graphs"]
        self.assertEqual(len({row["sha256"] for row in rows}), 59)
        self.assertEqual({row["name"] for row in rows},
                         {row["name"] for row in self.report["samples"]})

    def test_missing_swapped_empty_symlink(self):
        entry = self.entries[0]
        path = self.directory / entry["file"]
        path.write_text(graph(self.entries[1]["title"]))
        with self.assertRaisesRegex(ValueError, "wrong flame graph"):
            verify(self.report, self.directory)
        path.write_text(graph(entry["title"]).replace("15 samples", "0 samples"))
        with self.assertRaisesRegex(ValueError, "no sampled"):
            verify(self.report, self.directory)
        path.unlink()
        with self.assertRaisesRegex(ValueError, "regular SVG"):
            verify(self.report, self.directory)
        path.symlink_to(self.entries[1]["file"])
        with self.assertRaisesRegex(ValueError, "regular SVG"):
            verify(self.report, self.directory)

    def test_revision_and_coverage(self):
        self.report["profile"]["sha"] = "1" * 40
        with self.assertRaisesRegex(ValueError, "regular SVG"):
            verify(self.report, self.directory)
        self.report["samples"].pop()
        with self.assertRaisesRegex(ValueError, "exactly one"):
            plan(self.report)


if __name__ == "__main__":
    unittest.main()
