"""Synthetic SVG fixtures exercise attachment checks without profiling workloads."""
from pathlib import Path
import tempfile
import unittest

import chapter_ci
import chapter_profiles
import json
from unittest.mock import patch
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

    def test_replay_publish_and_cleanup(self):
        routes = {}
        for entry in self.entries:
            routes.setdefault(entry["route"], []).append(entry["name"])
        seen = []

        def capture(names, work):
            seen.append(names)
            path = work / "stacks"
            path.write_text("test;work 15")
            return path

        def draw(path, entry, folder):
            self.assertTrue(path.is_file())
            (folder / entry["file"]).write_text(graph(entry["title"]))

        target = self.directory / "result"
        with patch.object(chapter_ci, "environment", return_value=self.report["profile"]), \
                patch.object(chapter_profiles, "record", capture), \
                patch.object(chapter_profiles, "render", draw):
            chapter_profiles.collect(self.report, target, self.directory)
            manifest = json.loads((target / "manifest.json").read_text())
            self.assertEqual(list(routes.values()), seen)
            self.assertEqual(len(manifest["graphs"]), 59)
            self.assertEqual(set(manifest["routes"]), set(routes))
            self.assertEqual(chapter_profiles.check_bundle(self.report, target),
                             manifest["report_sha256"])
            manifest["routes"].popitem()
            (target / "manifest.json").write_text(json.dumps(manifest))
            with self.assertRaisesRegex(ValueError, "coverage"):
                chapter_profiles.check_bundle(self.report, target)
            with self.assertRaisesRegex(ValueError, "new profile"):
                chapter_profiles.collect(self.report, target, self.directory)

        failed = self.directory / "failure"
        before = set(self.directory.iterdir())
        with patch.object(chapter_ci, "environment", return_value=self.report["profile"]), \
                patch.object(chapter_profiles, "record", capture), \
                patch.object(chapter_profiles, "render", side_effect=ValueError("broken renderer")):
            with self.assertRaisesRegex(ValueError, "broken renderer"):
                chapter_profiles.collect(self.report, failed, self.directory)
        self.assertEqual(set(self.directory.iterdir()), before)

    def test_stale_machine(self):
        with patch.object(chapter_ci, "environment", return_value={}):
            with self.assertRaisesRegex(ValueError, "machine changed"):
                chapter_profiles.collect(self.report, self.directory / "out", self.directory)

    def test_revision_and_coverage(self):
        self.report["profile"]["sha"] = "1" * 40
        with self.assertRaisesRegex(ValueError, "regular SVG"):
            verify(self.report, self.directory)
        self.report["samples"].pop()
        with self.assertRaisesRegex(ValueError, "exactly one"):
            plan(self.report)


if __name__ == "__main__":
    unittest.main()
